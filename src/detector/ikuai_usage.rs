//! 爱快 App 流量增量采集：替代 ROS-DPI 的 MySQL 数据源，给 `get_daily_active_minutes` 用。
//!
//! 爱快只给「当天各 App 累计字节」，没有连接级时间戳，所以做法是采样求增量：
//! - 每 60 秒对每台孩子设备拉一次 app-protocols 累计值
//! - 与上一轮快照比较，单 App 增量 ≥ `MIN_DELTA_BYTES` 认为这段时间在用它
//! - 把「上一轮所在分钟 → 本轮所在分钟」之间的分钟都标记成该 App 的类别，
//!   最多回填 `MAX_BACKFILL_MIN` 分钟（爱快统计有 1~2 分钟延迟，不回填会漏掉近段）
//! - 当天分钟集合去重后分别统计 active / video / game
//!
//! App 归属按中文名关键词映射到 rosdpi 的 app id，再受 web 端监控开关
//! （`MONITOR_VIDEO_APPS` 等）约束，保持与 ROS 时代的统计口径一致。

use std::collections::HashMap;
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use chrono::{Local, NaiveDate, TimeZone};
use once_cell::sync::Lazy;
use tracing::{debug, info, warn};

use crate::db::Database;
use crate::router::RouterClient;

/// 采样间隔（秒）。爱快统计刷新慢，60 秒采样配 3 分钟回填足够覆盖。
const SAMPLE_SEC: u64 = 60;
/// 单 App 一轮增量低于这个值视为后台心跳，不计入使用
const MIN_DELTA_BYTES: i64 = 30_000;
/// 增量回填的最大分钟数，防止长时间停摆后一次性补记一大段
const MAX_BACKFILL_MIN: i64 = 3;
/// 单轮增量超过这个值视为计数器重置（次日归零 / 路由器重启），只记当前分钟
const RESET_DELTA_BYTES: i64 = 5 * 1024 * 1024 * 1024;
/// 缓存超过这个秒数没更新，视为不可用，回退 video_windows
const STALE_SEC: i64 = 300;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Video,
    Game,
    Other,
}

struct Snapshot {
    day: NaiveDate,
    /// 上一轮采样所在分钟（epoch / 60）
    last_minute: i64,
    /// 上一轮采样时刻（epoch 秒），用于新鲜度判断
    last_sample_ts: i64,
    /// 跨天后到这个分钟之前不判定：爱快统计滞后 1~2 分钟，跨天那几轮报的仍是昨天尾巴
    skip_until_minute: i64,
    /// mac(大写) -> app 名 -> 当天累计字节
    totals: HashMap<String, HashMap<String, i64>>,
    /// mac(大写) -> 分钟 -> 类别
    minutes: HashMap<String, HashMap<i64, Kind>>,
}

impl Snapshot {
    fn new() -> Self {
        Self {
            day: Local::now().date_naive(),
            last_minute: 0,
            last_sample_ts: 0,
            skip_until_minute: 0,
            totals: HashMap::new(),
            minutes: HashMap::new(),
        }
    }

    fn ensure_day(&mut self, today: NaiveDate) {
        if self.day != today {
            info!("爱快用量采集：跨天重置（{} → {}）", self.day, today);
            self.day = today;
            self.totals.clear();
            self.minutes.clear();
            self.last_minute = 0;
            // 爱快统计滞后 1~2 分钟，跨天后头几轮报的仍是昨天的尾巴，
            // 不跳过就会把昨天的流量记到新一天开头（2026-12-21 00:01 实测）
            self.skip_until_minute = Local::now().timestamp() / 60 + 2;
        }
    }
}

static SNAP: Lazy<RwLock<Snapshot>> = Lazy::new(|| RwLock::new(Snapshot::new()));
static READY: AtomicBool = AtomicBool::new(false);
/// 上一轮是否取到过数据，用于把「突然拿不到」的告警只打一次，避免每分钟刷屏
static HAD_DATA: AtomicBool = AtomicBool::new(false);

/// 中文 App 名关键词 → (类别, rosdpi app id)，顺序即优先级（游戏先于视频）
///
/// 注意爱快对游戏流量的分类是「厂商通用协议 + 具体 App 并存」：
/// 超自然行动组的 375MB 主力流量挂在「巨人网络通用协议」下，只有几十 KB 落到
/// 「超自然行动组」这个具体名字上。所以厂商名也必须映射，否则整局游戏统计不到。
const APP_RULES: &[(&str, Kind, &str)] = &[
    ("蛋仔", Kind::Game, "game_egg"),
    ("超自然", Kind::Game, "game_preternatural"),
    ("巨人网络", Kind::Game, "game_preternatural"),
    ("米加", Kind::Game, "game_miga"),
    ("王者", Kind::Game, "game_wzry"),
    ("和平精英", Kind::Game, "game_pubg"),
    ("原神", Kind::Game, "game_genshin"),
    ("迷你世界", Kind::Game, "game_mini"),
    ("小红书", Kind::Video, "xiaohongshu"),
    ("腾讯视频", Kind::Video, "tencent_video"),
    ("红果", Kind::Video, "hongguo"),
    ("抖音", Kind::Video, "douyin"),
    ("快手", Kind::Video, "kuaishou"),
    ("哔哩哔哩", Kind::Video, "bilibili"),
    ("哔哩", Kind::Video, "bilibili"),
    ("爱奇艺", Kind::Video, "iqiyi"),
    ("优酷", Kind::Video, "youku"),
    ("芒果", Kind::Video, "mango_tv"),
];

/// 按名字关键词归类，未命中返回 None（背景协议不参与统计）
fn classify(appname: &str) -> Option<(Kind, &'static str)> {
    APP_RULES
        .iter()
        .find(|(kw, _, _)| appname.contains(kw))
        .map(|(_, kind, id)| (*kind, *id))
}

/// 当天已标记的「分钟（epoch/60）→ 类别」，供 db.rs 与 DNS 分钟判定做并集。
///
/// 爱快 App 统计只看得见 IPv4 且能识别的流量，设备走 IPv6 时整段缺失；
/// DNS 判定看不到游戏但能看到域名。两者并集才不会漏计。
pub fn minute_map(mac: &str) -> Option<HashMap<i64, Kind>> {
    if !READY.load(Ordering::Relaxed) {
        return None;
    }
    let snap = SNAP.read().ok()?;
    if snap.day != Local::now().date_naive() {
        return None;
    }
    if snap.last_sample_ts == 0 || Local::now().timestamp() - snap.last_sample_ts > STALE_SEC {
        return None;
    }
    snap.minutes.get(&mac.to_uppercase()).cloned()
}

/// 后台采样循环。只在爱快后端启动。
pub async fn run_loop(db: std::sync::Arc<Database>, router: std::sync::Arc<RouterClient>) {
    if router.name() != "ikuai" {
        info!("爱快用量采集：当前后端是 {}，不启动", router.name());
        return;
    }
    info!("爱快用量采集：启动，采样间隔 {} 秒", SAMPLE_SEC);

    let mut ticker = tokio::time::interval(Duration::from_secs(SAMPLE_SEC));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        ticker.tick().await;
        sample_once(&db, &router).await;
    }
}

async fn sample_once(db: &std::sync::Arc<Database>, router: &RouterClient) {
    let tablets = crate::config::ConfigManager::new(db.clone()).get_tablets();
    if tablets.is_empty() {
        debug!("爱快用量采集：没有配置设备，跳过");
        return;
    }
    let monitor = crate::detector::monitor_sets::monitor_sets(db.as_ref());
    let now = Local::now();
    let minute = now.timestamp() / 60;
    let today = now.date_naive();

    // 设备 IP 为空时补一次映射
    let need_map = tablets.values().any(|t| t.ip.is_empty());
    let mac_ip = if need_map { router.mac_ip_map().await } else { HashMap::new() };

    let mut touched = false;
    for (mac, tablet) in &tablets {
        let mac_upper = mac.to_uppercase();
        let ip = if tablet.ip.is_empty() {
            mac_ip.get(&mac_upper).cloned().unwrap_or_default()
        } else {
            tablet.ip.clone()
        };
        if ip.is_empty() {
            continue;
        }
        let apps = router.app_traffic(&ip, &mac_upper).await;
        if apps.is_empty() {
            continue;
        }
        touched = true;

        let mut snap = match SNAP.write() {
            Ok(g) => g,
            Err(e) => {
                warn!("爱快用量采集：锁中毒，本轮跳过 ({})", e);
                return;
            }
        };
        snap.ensure_day(today);

        let backfill_to = minute;
        let backfill_from = if snap.last_minute == 0 {
            minute
        } else {
            snap.last_minute + 1
        };
        let backfill_from = backfill_from.max(minute - MAX_BACKFILL_MIN);

        let prev_totals = snap.totals.get(&mac_upper).cloned().unwrap_or_default();
        let mut next_totals: HashMap<String, i64> = HashMap::with_capacity(apps.len());
        // (类别, app id, 本轮该 App 字节增量) —— 增量只用于观测落库，判定仍只看 ≥ MIN_DELTA_BYTES
        let mut hits: Vec<(Kind, &'static str, i64)> = Vec::new();
        for (appname, total) in &apps {
            next_totals.insert(appname.clone(), *total);
            let prev = prev_totals.get(appname).copied().unwrap_or(0);
            let delta = *total - prev;
            if delta < MIN_DELTA_BYTES || delta > RESET_DELTA_BYTES {
                continue;
            }
            let Some((kind, app_id)) = classify(appname) else {
                continue;
            };
            let monitored = match kind {
                Kind::Video => monitor.video.contains(app_id),
                Kind::Game => monitor.game.contains(app_id),
                Kind::Other => monitor.other.contains(app_id),
            };
            if !monitored {
                continue;
            }
            hits.push((kind, app_id, delta));
        }

        {
            let entry = snap.totals.entry(mac_upper.clone()).or_default();
            for (appname, total) in next_totals {
                entry.insert(appname, total);
            }
        }

        // 首轮只建快照：此时 prev 全为 0，delta 等于当天全部历史流量，
        // 若照常判定会把白天的用量误记到启动那一刻
        let first_round = snap.last_minute == 0;

        // 本轮有目标 App 增量 → 把上一轮到本轮之间的分钟都标成该类别
        let mut newly_marked: Vec<i64> = Vec::new();
        let mut marked_app: &'static str = "";
        let mut marked_bytes: i64 = 0;
        if !first_round && !hits.is_empty() && minute >= snap.skip_until_minute {
            // 同一分钟多种类别时游戏优先，避免「边看视频边玩」被算成两类
            let kind = if hits.iter().any(|(k, _, _)| *k == Kind::Game) {
                Kind::Game
            } else {
                hits[0].0
            };
            marked_app = hits
                .iter()
                .find(|(k, _, _)| *k == kind)
                .map(|(_, id, _)| *id)
                .unwrap_or(hits[0].1);
            // 同一 app id 可能挂在多个协议名下（如 超自然 + 巨人网络通用协议），字节要合并
            marked_bytes = hits
                .iter()
                .filter(|(_, id, _)| *id == marked_app)
                .map(|(_, _, b)| *b)
                .sum();
            let slot = snap.minutes.entry(mac_upper.clone()).or_default();
            for m in backfill_from..=backfill_to {
                if let std::collections::hash_map::Entry::Vacant(e) = slot.entry(m) {
                    e.insert(kind);
                    newly_marked.push(m);
                }
            }
            debug!(
                "爱快用量采集：{} 记 {:?}，回填 {}~{} 分钟",
                tablet.name, kind, backfill_from, backfill_to
            );
        }
        snap.last_minute = minute;
        drop(snap);

        // 落库：内存快照重启即失效，写进 video_windows 才能跨重启累加，
        // 也让日志页能显示爱快识别到的 App。
        // 字节增量按回填分钟数均摊写进 download_bytes（只观测，不回改判定）。
        if !newly_marked.is_empty() && !marked_app.is_empty() {
            let today_str = today.format("%Y-%m-%d").to_string();
            let per_min = marked_bytes / newly_marked.len() as i64;
            for m in newly_marked {
                let Some(ts) = chrono::Local
                    .timestamp_opt(m * 60, 0)
                    .single()
                    .map(|dt| dt.format("%Y-%m-%dT%H:%M:00").to_string())
                else {
                    continue;
                };
                if let Err(e) =
                    db.upsert_activity_minute(&mac_upper, &today_str, &ts, marked_app, per_min)
                {
                    warn!("爱快用量采集：写入 {} {} 失败: {}", mac_upper, ts, e);
                }
            }
        }
    }

    if touched {
        if !HAD_DATA.swap(true, Ordering::Relaxed) {
            info!("爱快用量采集：已取到设备 App 流量数据");
        }
        if let Ok(mut snap) = SNAP.write() {
            snap.last_sample_ts = Local::now().timestamp();
            snap.ensure_day(today);
        }
        READY.store(true, Ordering::Relaxed);
    } else if HAD_DATA.swap(false, Ordering::Relaxed) {
        warn!("爱快用量采集：本轮没有取到任何设备的 App 流量数据（设备可能离线）");
    } else {
        debug!("爱快用量采集：本轮仍无数据");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_maps_games_before_video() {
        assert_eq!(classify("蛋仔派对"), Some((Kind::Game, "game_egg")));
        assert_eq!(classify("超自然行动组"), Some((Kind::Game, "game_preternatural")));
        assert_eq!(classify("小红书"), Some((Kind::Video, "xiaohongshu")));
        assert_eq!(classify("腾讯视频"), Some((Kind::Video, "tencent_video")));
    }

    #[test]
    fn classify_maps_publisher_protocol_to_game() {
        // 超自然行动组的主力流量在「巨人网络通用协议」下，不能漏
        assert_eq!(classify("巨人网络通用协议"), Some((Kind::Game, "game_preternatural")));
    }

    #[test]
    fn classify_ignores_background_protocols() {
        assert_eq!(classify("SSL"), None);
        assert_eq!(classify("未知协议"), None);
        assert_eq!(classify("Microsoft通用协议"), None);
        assert_eq!(classify("ICMP"), None);
    }

    #[test]
    fn minute_map_is_none_before_start() {
        // 未启动时 READY=false，必须返回 None，让 db.rs 只用 video_windows 的分钟
        assert!(minute_map("A0:DE:0F:45:2D:39").is_none());
    }
}
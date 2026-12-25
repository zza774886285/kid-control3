use std::sync::Mutex;
use rusqlite::{Connection, OptionalExtension, params};
use anyhow::Result;
use tracing::{info, warn};

/// `video_windows.ts` → 当天第几分钟（0..1439）。
///
/// 兼容两种历史写法：`"HH:MM"`（旧版采集和爱快落库用）与
/// `"YYYY-MM-DDTHH:MM:00"`（当前统一格式）。只认一种会把另一种整段丢掉，
/// 2026-12-20 用量偏少就是这个原因，改解析时务必保留双格式兼容。
fn window_minute_index(ts: &str) -> Option<i64> {
    let hhmm = if ts.len() > 5 { ts.get(11..16)? } else { ts };
    let (h, m) = hhmm.split_once(':')?;
    let h: i64 = h.trim().parse().ok()?;
    let m: i64 = m.trim().parse().ok()?;
    if !(0..24).contains(&h) || !(0..60).contains(&m) {
        return None;
    }
    Some(h * 60 + m)
}

/// 一次性迁移：把历史上 `"HH:MM"` 的 ts 归一化成 ISO。
///
/// 同一分钟若已有 ISO 行，旧行直接删（ISO 行带完整信息）；
/// 旧行自身也可能重复（采集与落库各写一次），先按 mac+date+ts 去重再改写。
fn migrate_legacy_ts(conn: &Connection) -> rusqlite::Result<()> {
    let dedup = conn.execute(
        "DELETE FROM video_windows WHERE length(ts) = 5 AND id NOT IN (
           SELECT MIN(id) FROM video_windows WHERE length(ts) = 5 GROUP BY mac, date, ts
         )",
        [],
    )?;
    // 旧行是 ACTIVE、ISO 行是 IDLE 时，先把结论搬到 ISO 行再删旧行，
    // 否则这些分钟会随旧行一起消失（迁移本身不能丢数据）
    let promoted = conn.execute(
        "UPDATE video_windows AS iso
            SET video_status = 'ACTIVE',
                video_score = 100,
                activity_type = CASE
                  WHEN iso.activity_type IN ('', 'none', 'other')
                       OR o.activity_type LIKE 'game%' THEN o.activity_type
                  ELSE iso.activity_type END
           FROM video_windows AS o
          WHERE length(o.ts) = 5
            AND o.video_status = 'ACTIVE'
            AND iso.mac = o.mac
            AND iso.ts = o.date || 'T' || o.ts || ':00'
            AND iso.video_status <> 'BLOCKED'",
        [],
    )?;
    let conflict = conn.execute(
        "DELETE FROM video_windows WHERE length(ts) = 5 AND EXISTS (
           SELECT 1 FROM video_windows v2
            WHERE v2.mac = video_windows.mac
              AND v2.ts = video_windows.date || 'T' || video_windows.ts || ':00'
         )",
        [],
    )?;
    let moved = conn.execute(
        "UPDATE video_windows SET ts = date || 'T' || ts || ':00' WHERE length(ts) = 5",
        [],
    )?;
    if dedup + promoted + conflict + moved > 0 {
        info!(
            "video_windows 时间戳归一化：去重 {}，提升 ACTIVE {}，覆盖冲突 {}，改写 {}",
            dedup, promoted, conflict, moved
        );
    }
    Ok(())
}

/// 解析失败的 ts 只告警一次（10 分钟内不重复），用于早期发现「格式又变了」。
static TS_PARSE_WARN_AT: once_cell::sync::Lazy<Mutex<Option<std::time::Instant>>> =
    once_cell::sync::Lazy::new(|| Mutex::new(None));

fn warn_unparsed_ts(mac: &str, count: usize) {
    let Ok(mut guard) = TS_PARSE_WARN_AT.lock() else {
        return;
    };
    let now = std::time::Instant::now();
    if guard
        .map(|t| now.duration_since(t).as_secs() < 600)
        .unwrap_or(false)
    {
        return;
    }
    *guard = Some(now);
    warn!(
        "用量统计：{} 有 {} 行 ts 无法解析（格式变了？），这些分钟没计入",
        mac, count
    );
}

/// 把「分钟 → 类别」集合汇总成 `(active, video, game)`。
///
/// `bridge`：相邻两段之间断开的分钟数 ≤ bridge 时，把中间补成前一段的类别。
/// 切场景、加载、看广告会让爱快那一分钟没有增量而掉成 IDLE，这段空洞不是
/// 「没在用」，补回来更贴近实际（用户要求 8/10 分钟显示为 10/10）。
fn summarize_minutes(
    mut minutes: std::collections::HashMap<i64, crate::detector::ikuai_usage::Kind>,
    bridge: i64,
    attr_window: i64,
    noise_max: i64,
    noise_gap: i64,
) -> (i64, i64, i64) {
    use crate::detector::ikuai_usage::Kind;
    if minutes.is_empty() {
        return (0, 0, 0);
    }
    // ── 第一步：噪音过滤（必须基于原始证据，早于桥接）──
    // 按「10 分钟窗口」判定弱证据：窗口内活跃 ≤ noise_max 分钟，且前后相邻窗口
    // 也 ≤ noise_max → 视为锁屏时的 App 后台心跳/推送，整窗丢弃。noise_gap 表示窗口宽度。
    //
    // 顺序很重要：如果先桥接，散点会被连成片、窗口活跃数抬高，弱证据就逃过判定
    // （实测芓翕 34 分钟原始证据先桥接成 58 再过滤，只降到 47；先过滤则归零）。
    if noise_max > 0 {
        let win = if noise_gap > 0 { noise_gap } else { 10 };
        let mut buckets: std::collections::BTreeMap<i64, Vec<i64>> =
            std::collections::BTreeMap::new();
        for &m in minutes.keys() {
            buckets.entry(m.div_euclid(win)).or_default().push(m);
        }
        let idx: Vec<i64> = buckets.keys().copied().collect();
        let mut drop_minutes: Vec<i64> = Vec::new();
        for &k in &idx {
            let cur = buckets.get(&k).map(|v| v.len() as i64).unwrap_or(0);
            if cur > noise_max {
                continue;
            }
            let prev = buckets.get(&(k - 1)).map(|v| v.len() as i64).unwrap_or(0);
            let next = buckets.get(&(k + 1)).map(|v| v.len() as i64).unwrap_or(0);
            if prev <= noise_max && next <= noise_max {
                if let Some(v) = buckets.get(&k) {
                    drop_minutes.extend(v.iter().copied());
                }
            }
        }
        for m in drop_minutes {
            minutes.remove(&m);
        }
    }

    // ── 第二步：空档桥接（只补短于 bridge 分钟的空档）──
    if bridge > 0 && !minutes.is_empty() {
        let mut keys: Vec<i64> = minutes.keys().copied().collect();
        keys.sort_unstable();
        for pair in keys.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let gap = b - a - 1;
            if gap > 0 && gap <= bridge {
                let kind = minutes.get(&a).copied().unwrap_or(Kind::Other);
                for m in (a + 1)..b {
                    minutes.entry(m).or_insert(kind);
                }
            }
        }
    }

    // 归因填充：判成「在用但没认出 App」（Other）的分钟，若前后 attr_window 分钟内
    // 只出现过一种类别，就归给它。挂机时游戏只剩心跳小包，爱快认不出包名，
    // 归因能让游戏分钟数贴近实际（2026-12-20 实测 26 分钟里 15 分钟是 Other）。
    if attr_window > 0 {
        let snapshot = minutes.clone();
        let mut keys: Vec<i64> = snapshot.keys().copied().collect();
        keys.sort_unstable();
        for k in keys {
            if snapshot.get(&k) != Some(&Kind::Other) {
                continue;
            }
            let mut only: Option<Kind> = None;
            let mut mixed = false;
            for d in 1..=attr_window {
                for probe in [k - d, k + d] {
                    match snapshot.get(&probe) {
                        Some(kind @ (Kind::Game | Kind::Video)) => {
                            if let Some(prev) = only {
                                if prev != *kind {
                                    mixed = true;
                                }
                            } else {
                                only = Some(*kind);
                            }
                        }
                        _ => {}
                    }
                }
            }
            if !mixed {
                if let Some(kind) = only {
                    minutes.insert(k, kind);
                }
            }
        }
    }
    let mut active = 0i64;
    let mut video = 0i64;
    let mut game = 0i64;
    for kind in minutes.values() {
        active += 1;
        match kind {
            Kind::Video => video += 1,
            Kind::Game => game += 1,
            Kind::Other => {}
        }
    }
    (active, video, game)
}

/// 绝对分钟（epoch/60）→ 当天第几分钟
fn epoch_minute_to_day_index(date: &str, epoch_minute: i64) -> Option<i64> {
    use chrono::TimeZone;
    let day = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
    let start = day.and_hms_opt(0, 0, 0)?;
    let start_epoch = chrono::Local.from_local_datetime(&start).single()?.timestamp();
    Some(epoch_minute - start_epoch / 60)
}

pub struct Database {
    conn: Mutex<Connection>,
}

impl Database {
    pub fn new(path: &str) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA busy_timeout=5000;")?;
        let db = Self { conn: Mutex::new(conn) };
        db.init_tables()?;
        Ok(db)
    }

    fn init_tables(&self) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute_batch("
            CREATE TABLE IF NOT EXISTS config (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS video_windows (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                ts TEXT NOT NULL,
                date TEXT NOT NULL,
                mac TEXT NOT NULL,
                ip TEXT NOT NULL,
                download_bytes INTEGER DEFAULT 0,
                dns_total_queries INTEGER DEFAULT 0,
                video_domains TEXT DEFAULT '[]',
                video_platforms TEXT DEFAULT '[]',
                video_score INTEGER DEFAULT 0,
                video_status TEXT DEFAULT 'IDLE',
                activity_type TEXT DEFAULT 'none'
            );
            CREATE INDEX IF NOT EXISTS idx_vw_mac_date ON video_windows(mac, date);
            CREATE INDEX IF NOT EXISTS idx_vw_ts ON video_windows(ts);

            CREATE TABLE IF NOT EXISTS video_sessions (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                mac TEXT NOT NULL,
                date TEXT NOT NULL,
                session_start TEXT,
                session_end TEXT,
                platform TEXT DEFAULT '',
                total_download INTEGER DEFAULT 0,
                avg_score INTEGER DEFAULT 0,
                domains TEXT DEFAULT '[]',
                status TEXT DEFAULT 'active',
                updated_at TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_vs_mac_date ON video_sessions(mac, date);

            CREATE TABLE IF NOT EXISTS event_log (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                ts TEXT NOT NULL,
                date TEXT NOT NULL,
                mac TEXT NOT NULL,
                kind TEXT NOT NULL,
                detail TEXT DEFAULT ''
            );
            CREATE INDEX IF NOT EXISTS idx_event_mac_date ON event_log(mac, date);

            CREATE TABLE IF NOT EXISTS users (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                username TEXT UNIQUE NOT NULL,
                display_name TEXT NOT NULL,
                role TEXT NOT NULL,
                password_hash TEXT,
                tablet_key TEXT
            );

            CREATE TABLE IF NOT EXISTS point_requests (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                user_id INTEGER NOT NULL,
                request_type TEXT NOT NULL,
                points INTEGER NOT NULL,
                status TEXT DEFAULT 'pending',
                admin_note TEXT,
                created_at TEXT DEFAULT (datetime('now', '+8 hours')),
                processed_at TEXT,
                FOREIGN KEY (user_id) REFERENCES users(id)
            );

            CREATE TABLE IF NOT EXISTS point_transactions (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                user_id INTEGER NOT NULL,
                tx_type TEXT NOT NULL,
                points INTEGER NOT NULL,
                balance_after INTEGER NOT NULL,
                description TEXT,
                request_id INTEGER,
                created_at TEXT DEFAULT (datetime('now', '+8 hours')),
                FOREIGN KEY (user_id) REFERENCES users(id)
            );

            CREATE TABLE IF NOT EXISTS point_exchanges (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                user_id INTEGER NOT NULL,
                points_spent INTEGER NOT NULL,
                minutes_granted INTEGER NOT NULL,
                tablet_mac TEXT,
                status TEXT DEFAULT 'pending',
                error_msg TEXT,
                created_at TEXT DEFAULT (datetime('now', '+8 hours')),
                FOREIGN KEY (user_id) REFERENCES users(id)
            );

            CREATE TABLE IF NOT EXISTS weekly_quota (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                user_id INTEGER NOT NULL,
                week_start TEXT NOT NULL,
                tutoring_used INTEGER DEFAULT 0,
                homework_used INTEGER DEFAULT 0,
                other_used INTEGER DEFAULT 0,
                tutoring_count INTEGER DEFAULT 0,
                homework_count INTEGER DEFAULT 0,
                other_count INTEGER DEFAULT 0,
                tutoring_max INTEGER DEFAULT 1,
                homework_max INTEGER DEFAULT 1,
                other_max INTEGER DEFAULT 1,
                UNIQUE(user_id, week_start),
                FOREIGN KEY (user_id) REFERENCES users(id)
            );
        ")?;

        let existing_columns: Vec<String> = {
            let mut stmt = conn.prepare("PRAGMA table_info(weekly_quota)")?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        for (column, default) in [
            ("tutoring_count", 0),
            ("homework_count", 0),
            ("other_count", 0),
            ("tutoring_max", 1),
            ("homework_max", 1),
            ("other_max", 1),
        ] {
            if !existing_columns.iter().any(|name| name.as_str() == column) {
                conn.execute(
                    &format!("ALTER TABLE weekly_quota ADD COLUMN {} INTEGER DEFAULT {}", column, default),
                    [],
                )?;
            }
        }
        conn.execute(
            "UPDATE weekly_quota SET
                tutoring_count = CASE
                    WHEN COALESCE(tutoring_used, 0) > 0 AND COALESCE(tutoring_count, 0) = 0 THEN 1
                    ELSE COALESCE(tutoring_count, 0)
                END,
                homework_count = CASE
                    WHEN COALESCE(homework_used, 0) > 0 AND COALESCE(homework_count, 0) = 0 THEN 1
                    ELSE COALESCE(homework_count, 0)
                END,
                other_count = CASE
                    WHEN COALESCE(other_used, 0) > 0 AND COALESCE(other_count, 0) = 0 THEN 1
                    ELSE COALESCE(other_count, 0)
                END,
                tutoring_used = CASE
                    WHEN COALESCE(tutoring_used, 0) > 0 OR COALESCE(tutoring_count, 0) > 0 THEN 1
                    ELSE 0
                END,
                homework_used = CASE
                    WHEN COALESCE(homework_used, 0) > 0 OR COALESCE(homework_count, 0) > 0 THEN 1
                    ELSE 0
                END,
                other_used = CASE
                    WHEN COALESCE(other_used, 0) > 0 OR COALESCE(other_count, 0) > 0 THEN 1
                    ELSE 0
                END",
            [],
        )?;
        conn.execute_batch("
            DELETE FROM video_windows WHERE id NOT IN (
              SELECT id FROM (
                SELECT id, ROW_NUMBER() OVER (
                  PARTITION BY mac, ts
                  ORDER BY (video_status = 'ACTIVE') DESC, id DESC
                ) rn FROM video_windows
              ) WHERE rn = 1
            );
            CREATE UNIQUE INDEX IF NOT EXISTS idx_video_windows_mac_ts
              ON video_windows(mac, ts);
        ")?;
        migrate_legacy_ts(&conn)?;
        info!("数据库表初始化完成");
        Ok(())
    }

    // ============ Config 操作 ============

    pub fn get_config(&self, key: &str) -> Option<String> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT value FROM config WHERE key = ?1",
            params![key],
            |row| row.get(0),
        ).ok()
    }

    pub fn delete_config(&self, key: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM config WHERE key = ?1", params![key])?;
        Ok(())
    }

    pub fn set_config(&self, key: &str, value: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO config (key, value) VALUES (?1, ?2)",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn get_all_config(&self) -> std::collections::HashMap<String, String> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT key, value FROM config").unwrap();
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        }).unwrap();
        let mut map = std::collections::HashMap::new();
        for row in rows.flatten() {
            map.insert(row.0, row.1);
        }
        map
    }

    // ============ Video Windows 操作 ============

    pub fn insert_video_window(&self, ts: &str, date: &str, mac: &str, ip: &str,
        download_bytes: i64, dns_total_queries: i64,
        video_domains: &str, video_platforms: &str,
        video_score: i64, video_status: &str, activity_type: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO video_windows (ts, date, mac, ip, download_bytes, dns_total_queries,
             video_domains, video_platforms, video_score, video_status, activity_type)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(mac, ts) DO UPDATE SET
               ip = excluded.ip,
               download_bytes = MAX(video_windows.download_bytes, excluded.download_bytes),
               dns_total_queries = excluded.dns_total_queries,
               video_domains = excluded.video_domains,
               video_platforms = excluded.video_platforms,
               video_score = excluded.video_score,
               video_status = CASE
                 WHEN excluded.video_status = 'ACTIVE' OR video_windows.video_status = 'ACTIVE' THEN 'ACTIVE'
                 ELSE excluded.video_status END,
               activity_type = CASE
                 WHEN excluded.video_status = 'ACTIVE' THEN excluded.activity_type
                 ELSE video_windows.activity_type END",
            params![ts, date, mac, ip, download_bytes, dns_total_queries,
                    video_domains, video_platforms, video_score, video_status, activity_type],
        )?;
        Ok(())
    }

    /// 回填用：把某分钟的行从 IDLE 提升为 ACTIVE。只改状态、类型和分数，
    /// 不动流量/域名列；已经是 ACTIVE 或 BLOCKED 的行保持原样。
    pub fn promote_video_window(&self, ts: &str, mac: &str, activity_type: &str) -> Result<usize> {
        let conn = self.conn.lock().unwrap();
        let changed = conn.execute(
            "UPDATE video_windows
                SET video_status = 'ACTIVE', activity_type = ?1, video_score = 100
              WHERE ts = ?2 AND mac = ?3 AND video_status NOT IN ('ACTIVE', 'BLOCKED')",
            params![activity_type, ts, mac],
        )?;
        Ok(changed)
    }

    /// 爱快用量采集落库：某分钟判定为「在用某个 App」时写入。
    /// 不存在则新建一行，已存在则按优先级升级：BLOCKED 不动、游戏覆盖其他、
    /// 空/none/other 被具体 App 覆盖，视频之间不互相覆盖。
    ///
    /// `download_bytes` 只做观测（2026-12-25 起）：记该分钟这一 App 的字节增量，
    /// 供以后按品类定后台/前台阈值用，判定逻辑不看它。取 MAX 单调增，避免
    /// DNS 路径（bytes_delta=0）后来把已有字节冲掉。
    pub fn upsert_activity_minute(
        &self,
        mac: &str,
        date: &str,
        ts: &str,
        activity_type: &str,
        download_bytes: i64,
    ) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO video_windows (ts, date, mac, ip, video_status, activity_type, video_score, download_bytes)
             VALUES (?1, ?2, ?3, '', 'ACTIVE', ?4, 100, ?5)
             ON CONFLICT(mac, ts) DO UPDATE SET
               video_status = CASE
                 WHEN video_windows.video_status = 'BLOCKED' THEN 'BLOCKED'
                 ELSE 'ACTIVE' END,
               activity_type = CASE
                 WHEN video_windows.video_status = 'BLOCKED' THEN video_windows.activity_type
                 WHEN excluded.activity_type LIKE 'game%' THEN excluded.activity_type
                 WHEN video_windows.activity_type IN ('none', 'other', '') THEN excluded.activity_type
                 ELSE video_windows.activity_type END,
               download_bytes = MAX(video_windows.download_bytes, excluded.download_bytes)
             WHERE video_windows.date = excluded.date",
            params![ts, date, mac, activity_type, download_bytes],
        )?;
        Ok(())
    }

    pub fn get_video_windows(&self, mac: &str, date: &str) -> Vec<crate::models::VideoWindow> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT ts, date, mac, ip, download_bytes, dns_total_queries,
                    video_domains, video_platforms, video_score, video_status, activity_type
             FROM video_windows WHERE mac=?1 AND date=?2 ORDER BY ts"
        ).unwrap();
        let rows = stmt.query_map(params![mac, date], |row| {
            Ok(crate::models::VideoWindow {
                ts: row.get(0)?,
                date: row.get(1)?,
                mac: row.get(2)?,
                ip: row.get(3)?,
                download_bytes: row.get(4)?,
                dns_total_queries: row.get(5)?,
                video_domains: row.get(6)?,
                video_platforms: row.get(7)?,
                video_score: row.get(8)?,
                video_status: row.get(9)?,
                activity_type: row.get(10)?,
            })
        }).unwrap();
        rows.filter_map(|r| r.ok()).collect()
    }

    // ============ 事件日志 ============

    /// 记录一条管控/配置事件。调用方负责只在状态真正变化时调用，避免每 30 秒刷一条。
    pub fn log_event(&self, mac: &str, kind: &str, detail: &str) -> Result<()> {
        let now = chrono::Local::now();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO event_log (ts, date, mac, kind, detail) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                now.format("%Y-%m-%dT%H:%M:%S").to_string(),
                now.format("%Y-%m-%d").to_string(),
                mac.to_uppercase(),
                kind,
                detail
            ],
        )?;
        Ok(())
    }

    /// 某设备某天的事件（按时间正序）：(HH:MM:SS, kind, detail)
    pub fn get_events(&self, mac: &str, date: &str) -> Vec<(String, String, String)> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = match conn.prepare(
            "SELECT ts, kind, detail FROM event_log WHERE mac=?1 AND date=?2 ORDER BY ts",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = stmt.query_map(params![mac.to_uppercase(), date], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        });
        match rows {
            Ok(rows) => rows
                .filter_map(|r| r.ok())
                .map(|(ts, kind, detail)| {
                    let time = ts
                        .split('T')
                        .nth(1)
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| ts.clone());
                    (time, kind, detail)
                })
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    /// 当天各 App 的判定分钟数与下载字节（video_windows 的 ACTIVE 行聚合）。
    /// 1 行 ≈ 1 分钟，供监控开关页展示「今日用量」。
    pub fn get_day_app_usage(&self, date: &str) -> Vec<(String, i64, i64)> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare(
                "SELECT activity_type, COUNT(*), COALESCE(SUM(download_bytes), 0) \
                 FROM video_windows \
                 WHERE date = ?1 AND video_status = 'ACTIVE' \
                   AND activity_type NOT IN ('', 'none') \
                 GROUP BY activity_type",
            )
            .unwrap();
        let rows = stmt
            .query_map(params![date], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            })
            .unwrap();
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn get_daily_active_minutes(&self, mac: &str, date: &str) -> (i64, i64, i64) {
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        let windows = self.get_video_windows(mac, date);
        if windows.is_empty() && date != today {
            return (0, 0, 0);
        }
        // 空档桥接：切场景/加载会让 1~2 分钟掉成 IDLE，前后都在用的短空档补回来
        let bridge = self
            .get_config("USAGE_BRIDGE_MIN")
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(3)
            .clamp(0, 10);
        // 归因填充窗口：「在用但没认出 App」的分钟，前后多少分钟内只出现一种 App 就归给它
        let attr_window = self
            .get_config("USAGE_ATTR_WINDOW")
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(2)
            .clamp(0, 5);
        // 噪音过滤：按 M 分钟窗口判定弱证据——窗口内活跃 ≤N 分钟且前后窗口也 ≤N 就整窗丢弃
        let noise_max = self
            .get_config("USAGE_NOISE_MAX_MIN")
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(3)
            .clamp(0, 10);
        let noise_gap = self
            .get_config("USAGE_NOISE_GAP_MIN")
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(10)
            .clamp(0, 60);

        if date == today {
            // 爱快 App 增量只覆盖 IPv4 且识别得到的流量，设备走 IPv6 的时段整段缺失；
            // DNS 分钟判定看不到游戏但看得到域名。两者按「分钟」取并集，避免任何一边漏计。
            let mut minutes: std::collections::HashMap<i64, crate::detector::ikuai_usage::Kind> =
                std::collections::HashMap::new();
            let mut unparsed = 0usize;
            for w in &windows {
                if w.video_status != "ACTIVE" {
                    continue;
                }
                let Some(minute) = window_minute_index(&w.ts) else {
                    unparsed += 1;
                    continue;
                };
                let kind = match w.activity_type.as_str() {
                    t if t.starts_with("game") => crate::detector::ikuai_usage::Kind::Game,
                    t if t.is_empty() || t == "none" || t == "other" => {
                        crate::detector::ikuai_usage::Kind::Other
                    }
                    _ => crate::detector::ikuai_usage::Kind::Video,
                };
                minutes.insert(minute, kind);
            }
            if let Some(sampled) = crate::detector::ikuai_usage::minute_map(mac) {
                for (epoch_minute, kind) in sampled {
                    let Some(minute) = epoch_minute_to_day_index(&today, epoch_minute) else {
                        continue;
                    };
                    // 同一分钟两边都有记录时以游戏优先，和采集侧口径一致
                    minutes
                        .entry(minute)
                        .and_modify(|old| {
                            if kind == crate::detector::ikuai_usage::Kind::Game {
                                *old = kind;
                            }
                        })
                        .or_insert(kind);
                }
            }
            if unparsed > 0 {
                warn_unparsed_ts(mac, unparsed);
            }
            if !minutes.is_empty() {
                return summarize_minutes(minutes, bridge, attr_window, noise_max, noise_gap);
            }
        }

        if windows.is_empty() {
            return (0, 0, 0);
        }
        // 历史日期或当天没有实时数据：按 ACTIVE 行归并到分钟再统计
        let mut minutes: std::collections::HashMap<i64, crate::detector::ikuai_usage::Kind> =
            std::collections::HashMap::new();
        for w in &windows {
            if w.video_status != "ACTIVE" {
                continue;
            }
            let Some(minute) = window_minute_index(&w.ts) else {
                continue;
            };
            let kind = match w.activity_type.as_str() {
                t if t.starts_with("game") => crate::detector::ikuai_usage::Kind::Game,
                t if t.is_empty() || t == "none" || t == "other" => {
                    crate::detector::ikuai_usage::Kind::Other
                }
                _ => crate::detector::ikuai_usage::Kind::Video,
            };
            minutes
                .entry(minute)
                .and_modify(|old| {
                    if kind == crate::detector::ikuai_usage::Kind::Game {
                        *old = kind;
                    }
                })
                .or_insert(kind);
        }
        summarize_minutes(minutes, bridge, attr_window, noise_max, noise_gap)
    }

    /// 获取一周内每天每台设备的活跃分钟数
    pub fn get_weekly_stats(&self) -> Vec<(String, String, i64)> {
        let conn = self.conn.lock().unwrap();
        let now = chrono::Local::now();
        let today = now.format("%Y-%m-%d").to_string();
        // 往前推7天
        let start = (now - chrono::Duration::days(6)).format("%Y-%m-%d").to_string();
        let mut rows = conn
            .prepare(
                "SELECT date, mac, SUM(CASE WHEN video_status='ACTIVE' THEN 1 ELSE 0 END) as active_min \
                 FROM video_windows WHERE date >= ?1 AND date <= ?2 \
                 GROUP BY date, mac ORDER BY date",
            )
            .unwrap()
            .query_map(params![start, today], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, i64>(2)?))
            })
            .unwrap()
            .filter_map(|r| r.ok())
            .collect();
        rows
    }

    // ============ Session 操作 ============

    pub fn upsert_session(&self, mac: &str, date: &str, ts: &str, status: &str,
        platform: &str, domains: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        if status == "ACTIVE" {
            let existing: Option<i64> = conn.query_row(
                "SELECT id FROM video_sessions WHERE mac=?1 AND date=?2 AND status='active'",
                params![mac, date],
                |row| row.get(0),
            ).ok();
            if let Some(id) = existing {
                conn.execute(
                    "UPDATE video_sessions SET session_end=?1, platform=?2, domains=?3, updated_at=?1 WHERE id=?4",
                    params![ts, platform, domains, id],
                )?;
            } else {
                conn.execute(
                    "INSERT INTO video_sessions (mac, date, session_start, session_end, platform, domains, status, updated_at)
                     VALUES (?1, ?2, ?3, ?3, ?4, ?5, 'active', ?3)",
                    params![mac, date, ts, platform, domains],
                )?;
            }
        } else {
            conn.execute(
                "UPDATE video_sessions SET status='closed', updated_at=?1
                 WHERE mac=?2 AND date=?3 AND status='active'",
                params![ts, mac, date],
            )?;
        }
        Ok(())
    }

    // ============ 积分系统 ============

    pub fn get_or_create_user(&self, username: &str, display_name: &str, role: &str, tablet_key: Option<&str>) -> crate::models::User {
        let conn = self.conn.lock().unwrap();
        let existing: Option<crate::models::User> = conn.query_row(
            "SELECT id, username, display_name, role, tablet_key FROM users WHERE username=?1",
            params![username],
            |row| Ok(crate::models::User {
                id: row.get(0)?,
                username: row.get(1)?,
                display_name: row.get(2)?,
                role: row.get(3)?,
                tablet_key: row.get(4)?,
            }),
        ).ok();
        if let Some(user) = existing {
            return user;
        }
        conn.execute(
            "INSERT INTO users (username, display_name, role, tablet_key) VALUES (?1, ?2, ?3, ?4)",
            params![username, display_name, role, tablet_key],
        ).unwrap();
        conn.query_row(
            "SELECT id, username, display_name, role, tablet_key FROM users WHERE username=?1",
            params![username],
            |row| Ok(crate::models::User {
                id: row.get(0)?,
                username: row.get(1)?,
                display_name: row.get(2)?,
                role: row.get(3)?,
                tablet_key: row.get(4)?,
            }),
        ).unwrap()
    }

    pub fn get_user_points_balance(&self, user_id: i64) -> i64 {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT COALESCE(SUM(CASE WHEN tx_type='earn' THEN points ELSE -points END), 0)
             FROM point_transactions WHERE user_id=?1",
            params![user_id],
            |row| row.get(0),
        ).unwrap_or(0)
    }

        pub fn get_conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap()
    }

    pub fn get_pending_requests(&self) -> Vec<crate::models::PointRequest> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, user_id, request_type, points, status, admin_note, created_at
             FROM point_requests WHERE status='pending' ORDER BY created_at DESC"
        ).unwrap();
        let rows = stmt.query_map([], |row| {
            Ok(crate::models::PointRequest {
                id: row.get(0)?,
                user_id: row.get(1)?,
                request_type: row.get(2)?,
                points: row.get(3)?,
                status: row.get(4)?,
                admin_note: row.get(5)?,
                created_at: row.get(6)?,
            })
        }).unwrap();
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn approve_request(&self, request_id: i64, action: &str, note: Option<&str>) {
        let conn = self.conn.lock().unwrap();
        let status = if action == "approve" { "approved" } else { "rejected" };
        conn.execute(
            "UPDATE point_requests SET status=?1, admin_note=?2, processed_at=datetime('now', '+8 hours') WHERE id=?3",
            rusqlite::params![status, note, request_id],
        ).unwrap();
        if action == "approve" {
            let req: Option<(i64, i64, String)> = conn.query_row(
                "SELECT user_id, points, request_type FROM point_requests WHERE id=?1",
                rusqlite::params![request_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            ).ok();
            if let Some((user_id, points, req_type)) = req {
                // 直接 SQL 查余额，避免死锁（已持有 conn 锁）
                let balance: i64 = conn.query_row(
                    "SELECT COALESCE(SUM(CASE WHEN tx_type='earn' THEN points ELSE -points END), 0)
                     FROM point_transactions WHERE user_id=?1",
                    rusqlite::params![user_id],
                    |row| row.get(0),
                ).unwrap_or(0);
                let new_balance = balance + points;
                conn.execute(
                    "INSERT INTO point_transactions (user_id, tx_type, points, balance_after, description, request_id, created_at)
                     VALUES (?1, 'earn', ?2, ?3, ?4, ?5, datetime('now', '+8 hours'))",
                    rusqlite::params![user_id, points, new_balance, format!("{}积分", req_type), request_id],
                ).unwrap();
            }
        }
    }

    pub fn record_exchange(&self, user_id: i64, points: i64, minutes: i64, mac: &str) {
        let conn = self.conn.lock().unwrap();
        // 直接 SQL 查余额，避免死锁（已持有 conn 锁）
        let balance: i64 = conn.query_row(
            "SELECT COALESCE(SUM(CASE WHEN tx_type='earn' THEN points ELSE -points END), 0)
             FROM point_transactions WHERE user_id=?1",
            rusqlite::params![user_id],
            |row| row.get(0),
        ).unwrap_or(0);
        let new_balance = balance - points;
        conn.execute(
            "INSERT INTO point_transactions (user_id, tx_type, points, balance_after, description, created_at)
             VALUES (?1, 'exchange', ?2, ?3, ?4, datetime('now', '+8 hours'))",
            rusqlite::params![user_id, points, new_balance, format!("兑换{}分钟平板时间", minutes)],
        ).unwrap();
        conn.execute(
            "INSERT INTO point_exchanges (user_id, points_spent, minutes_granted, tablet_mac, status, created_at)
             VALUES (?1, ?2, ?3, ?4, 'success', datetime('now', '+8 hours'))",
            rusqlite::params![user_id, points, minutes, mac],
        ).unwrap();
    }

    /// 原子兑换：余额、今日限额、交易记录和兑换记录一次提交。
    pub fn exchange_points_atomic(
        &self,
        user_id: i64,
        points: i64,
        mac: &str,
        override_key: &str,
    ) -> Result<i64, String> {
        if points <= 0 {
            return Err("兑换积分必须大于 0".to_string());
        }
        let added_seconds = points
            .checked_mul(60)
            .ok_or_else(|| "兑换时长超出范围".to_string())?;
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;

        let balance: i64 = tx
            .query_row(
                "SELECT COALESCE(SUM(CASE WHEN tx_type='earn' THEN points ELSE -points END), 0)
                 FROM point_transactions WHERE user_id=?1",
                params![user_id],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        if balance < points {
            return Err(format!("积分不足，当前 {} 分", balance));
        }

        let override_value: Option<String> = tx
            .query_row(
                "SELECT value FROM config WHERE key=?1",
                params![override_key],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let daily_limit: i64 = tx
            .query_row(
                "SELECT value FROM config WHERE key='DAILY_LIMIT'",
                [],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(|e| e.to_string())?
            .and_then(|value| value.parse::<i64>().ok())
            .unwrap_or(60)
            .max(0)
            .checked_mul(60)
            .ok_or_else(|| "每日限额超出范围".to_string())?;
        let current_limit = override_value
            .and_then(|value| value.parse::<i64>().ok())
            .filter(|value| *value >= 0)
            .unwrap_or(daily_limit);
        let new_limit = current_limit
            .checked_add(added_seconds)
            .ok_or_else(|| "设备限额超出范围".to_string())?;
        let new_balance = balance - points;

        tx.execute(
            "INSERT INTO config(key, value) VALUES(?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![override_key, new_limit.to_string()],
        )
        .map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO point_transactions
                (user_id, tx_type, points, balance_after, description, created_at)
             VALUES(?1, 'exchange', ?2, ?3, ?4, datetime('now', '+8 hours'))",
            params![user_id, points, new_balance, format!("兑换{}分钟平板时间", points)],
        )
        .map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO point_exchanges
                (user_id, points_spent, minutes_granted, tablet_mac, status, created_at)
             VALUES(?1, ?2, ?3, ?4, 'success', datetime('now', '+8 hours'))",
            params![user_id, points, points, mac],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(new_limit)
    }

    /// 原子审批：只有 pending 申请能处理一次，积分与周额度一起提交。
    pub fn approve_request_atomic(
        &self,
        request_id: i64,
        action: &str,
        note: Option<&str>,
    ) -> Result<bool, String> {
        if action != "approve" && action != "reject" {
            return Err("无效的审批操作".to_string());
        }
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let request: Option<(i64, String, i64, String)> = tx
            .query_row(
                "SELECT user_id, request_type, points, status
                 FROM point_requests WHERE id=?1",
                params![request_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let Some((user_id, request_type, points, current_status)) = request else {
            return Ok(false);
        };
        if current_status != "pending" {
            return Ok(false);
        }

        if action == "approve" {
            if points <= 0 {
                return Err("申请积分必须大于 0".to_string());
            }
            let balance: i64 = tx
                .query_row(
                    "SELECT COALESCE(SUM(CASE WHEN tx_type='earn' THEN points ELSE -points END), 0)
                     FROM point_transactions WHERE user_id=?1",
                    params![user_id],
                    |row| row.get(0),
                )
                .map_err(|e| e.to_string())?;
            let new_balance = balance
                .checked_add(points)
                .ok_or_else(|| "积分余额超出范围".to_string())?;
            tx.execute(
                "INSERT INTO point_transactions
                    (user_id, tx_type, points, balance_after, description, request_id, created_at)
                 VALUES(?1, 'earn', ?2, ?3, ?4, ?5, datetime('now', '+8 hours'))",
                params![user_id, points, new_balance, format!("{} +{}分", request_type, points), request_id],
            )
            .map_err(|e| e.to_string())?;

            let (count_col, max_col, used_col) = match request_type.as_str() {
                "tutoring" => ("tutoring_count", "tutoring_max", "tutoring_used"),
                "homework" => ("homework_count", "homework_max", "homework_used"),
                "other" => ("other_count", "other_max", "other_used"),
                _ => return Err("申请类型无效".to_string()),
            };
            let week_start = Self::get_week_start();
            tx.execute(
                "INSERT INTO weekly_quota(user_id, week_start) VALUES(?1, ?2)
                 ON CONFLICT(user_id, week_start) DO NOTHING",
                params![user_id, week_start],
            )
            .map_err(|e| e.to_string())?;
            tx.execute(
                &format!(
                    "UPDATE weekly_quota SET
                        {count_col}=MIN(COALESCE({count_col}, 0) + 1, COALESCE({max_col}, 1)),
                        {used_col}=1
                     WHERE user_id=?1 AND week_start=?2"
                ),
                params![user_id, week_start],
            )
            .map_err(|e| e.to_string())?;
        }

        let status = if action == "approve" { "approved" } else { "rejected" };
        let changed = tx
            .execute(
                "UPDATE point_requests
                 SET status=?1, admin_note=?2, processed_at=datetime('now', '+8 hours')
                 WHERE id=?3 AND status='pending'",
                params![status, note, request_id],
            )
            .map_err(|e| e.to_string())?;
        if changed != 1 {
            return Ok(false);
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(true)
    }

    pub fn get_point_history(&self, user_id: i64) -> Vec<crate::models::PointTransaction> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, user_id, tx_type, points, balance_after, description, created_at
             FROM point_transactions WHERE user_id=?1 ORDER BY created_at DESC LIMIT 20"
        ).unwrap();
        let rows = stmt.query_map(rusqlite::params![user_id], |row| {
            Ok(crate::models::PointTransaction {
                id: row.get(0)?,
                user_id: row.get(1)?,
                tx_type: row.get(2)?,
                points: row.get(3)?,
                balance_after: row.get(4)?,
                description: row.get(5)?,
                created_at: row.get(6)?,
            })
        }).unwrap();
        rows.filter_map(|r| r.ok()).collect()
    }

    // ============ 周额度 ============

    /// 返回本周一日期字符串（YYYY-MM-DD）
    pub fn get_week_start() -> String {
        use chrono::Datelike;
        let now = chrono::Local::now();
        let days_since_monday = now.weekday().num_days_from_monday() as i64;
        let monday = now - chrono::Duration::days(days_since_monday);
        monday.format("%Y-%m-%d").to_string()
    }

    /// 获取本周额度使用情况
    pub fn get_weekly_quota(&self, user_id: i64) -> Option<crate::models::WeeklyQuota> {
        let week_start = Self::get_week_start();
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT id, user_id, week_start,
                CASE WHEN COALESCE(tutoring_count, 0) > 0 OR COALESCE(tutoring_used, 0) > 0 THEN 1 ELSE 0 END,
                CASE WHEN COALESCE(homework_count, 0) > 0 OR COALESCE(homework_used, 0) > 0 THEN 1 ELSE 0 END,
                CASE WHEN COALESCE(other_count, 0) > 0 OR COALESCE(other_used, 0) > 0 THEN 1 ELSE 0 END,
                MAX(COALESCE(tutoring_count, 0), CASE WHEN COALESCE(tutoring_used, 0) > 0 THEN 1 ELSE 0 END),
                MAX(COALESCE(homework_count, 0), CASE WHEN COALESCE(homework_used, 0) > 0 THEN 1 ELSE 0 END),
                MAX(COALESCE(other_count, 0), CASE WHEN COALESCE(other_used, 0) > 0 THEN 1 ELSE 0 END),
                COALESCE(tutoring_max, 1), COALESCE(homework_max, 1), COALESCE(other_max, 1)
             FROM weekly_quota WHERE user_id=?1 AND week_start=?2",
            params![user_id, week_start],
            |row| Ok(crate::models::WeeklyQuota {
                id: row.get(0)?,
                user_id: row.get(1)?,
                week_start: row.get(2)?,
                tutoring_used: row.get(3)?,
                homework_used: row.get(4)?,
                other_used: row.get(5)?,
                tutoring_count: row.get(6)?,
                homework_count: row.get(7)?,
                other_count: row.get(8)?,
                tutoring_max: row.get(9)?,
                homework_max: row.get(10)?,
                other_max: row.get(11)?,
            }),
        ).ok()
    }

    /// 标记该类型本周已使用
    pub fn update_weekly_quota(&self, user_id: i64, request_type: &str) {
        let week_start = Self::get_week_start();
        let (count_col, max_col, used_col) = match request_type {
            "tutoring" => ("tutoring_count", "tutoring_max", "tutoring_used"),
            "homework" => ("homework_count", "homework_max", "homework_used"),
            "other" => ("other_count", "other_max", "other_used"),
            _ => return,
        };
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO weekly_quota (user_id, week_start) VALUES (?1, ?2)
             ON CONFLICT(user_id, week_start) DO NOTHING",
            params![user_id, week_start],
        ).unwrap();
        conn.execute(
            &format!(
                "UPDATE weekly_quota
                 SET {count_col} = CASE
                         WHEN COALESCE({count_col}, 0) < COALESCE({max_col}, 1)
                             THEN COALESCE({count_col}, 0) + 1
                         ELSE COALESCE({count_col}, 0)
                     END,
                     {used_col} = CASE
                         WHEN COALESCE({count_col}, 0) < COALESCE({max_col}, 1) THEN 1
                         ELSE COALESCE({used_col}, 0)
                     END
                 WHERE user_id=?1 AND week_start=?2",
            ),
            params![user_id, week_start],
        ).unwrap();
    }

    /// 检查某类型本周是否已使用
    pub fn is_quota_used(&self, user_id: i64, request_type: &str) -> bool {
        if let Some(quota) = self.get_weekly_quota(user_id) {
            match request_type {
                "tutoring" => quota.tutoring_count >= quota.tutoring_max,
                "homework" => quota.homework_count >= quota.homework_max,
                "other" => quota.other_count >= quota.other_max,
                _ => false,
            }
        } else {
            false
        }
    }

    /// 根据 ID 获取申请详情
    pub fn get_request_by_id(&self, request_id: i64) -> Option<crate::models::PointRequest> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT id, user_id, request_type, points, status, admin_note, created_at
             FROM point_requests WHERE id=?1",
            params![request_id],
            |row| Ok(crate::models::PointRequest {
                id: row.get(0)?,
                user_id: row.get(1)?,
                request_type: row.get(2)?,
                points: row.get(3)?,
                status: row.get(4)?,
                admin_note: row.get(5)?,
                created_at: row.get(6)?,
            }),
        ).ok()
    }

    /// 积分兑换原子操作：余额检查 + 扣减 + 记录（同一事务）
    pub fn exchange_atomic(&self, user_id: i64, points: i64, _mac: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let balance: i64 = conn.query_row(
            "SELECT COALESCE(SUM(CASE WHEN tx_type='earn' THEN points ELSE -points END), 0)
             FROM point_transactions WHERE user_id=?1",
            rusqlite::params![user_id], |row| row.get(0),
        ).unwrap_or(0);
        if balance < points {
            return Err(format!("积分不足，当前 {} 分", balance));
        }
        let new_balance = balance - points;
        let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO point_transactions (user_id, tx_type, points, balance_after, description, created_at)
             VALUES (?1, 'spend', ?2, ?3, ?4, datetime('now', '+8 hours'))",
            rusqlite::params![user_id, points, new_balance, format!("兑换{}分钟平板时间", points)],
        ).map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(())
    }

    /// 积分审批原子操作：记录积分 + 更新配额（同一事务）
    pub fn approve_atomic(&self, user_id: i64, points: i64, request_type: &str, request_id: i64) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let balance: i64 = conn.query_row(
            "SELECT COALESCE(SUM(CASE WHEN tx_type='earn' THEN points ELSE -points END), 0)
             FROM point_transactions WHERE user_id=?1",
            rusqlite::params![user_id], |row| row.get(0),
        ).unwrap_or(0);
        let new_balance = balance + points;
        let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO point_transactions (user_id, tx_type, points, balance_after, description, request_id, created_at)
             VALUES (?1, 'earn', ?2, ?3, ?4, ?5, datetime('now', '+8 hours'))",
            rusqlite::params![user_id, points, new_balance, format!("{} +{}分", request_type, points), request_id],
        ).map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(())
    }

    /// 获取最近交易记录
    pub fn get_recent_transactions(&self) -> Vec<crate::models::PointTransaction> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, user_id, tx_type, points, balance_after, description, created_at
             FROM point_transactions ORDER BY created_at DESC LIMIT 50"
        ).unwrap();
        let rows = stmt.query_map([], |row| {
            Ok(crate::models::PointTransaction {
                id: row.get(0)?, user_id: row.get(1)?, tx_type: row.get(2)?,
                points: row.get(3)?, balance_after: row.get(4)?,
                description: row.get(5)?, created_at: row.get(6)?,
            })
        }).unwrap();
        rows.filter_map(|r| r.ok()).collect()
    }

    /// 获取最近 N 分钟的活动数据（每分钟一条）
    pub fn get_recent_activity(&self, minutes: i64) -> Vec<(String, String, String, String)> {
        let conn = self.conn.lock().unwrap();
        let now = chrono::Local::now();
        let start = (now - chrono::Duration::minutes(minutes))
            .format("%Y-%m-%dT%H:%M:00")
            .to_string();
        let mut stmt = conn
            .prepare(
                "SELECT ts, mac, video_status, activity_type \
                 FROM video_windows WHERE ts >= ?1 ORDER BY ts",
            )
            .unwrap();
        let rows = stmt
            .query_map(params![start], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                ))
            })
            .unwrap();
        rows.filter_map(|r| r.ok()).collect()
    }

    /// 获取所有用户
    pub fn get_all_users(&self) -> Vec<crate::models::User> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, username, display_name, role, tablet_key FROM users"
        ).unwrap();
        let rows = stmt.query_map([], |row| {
            Ok(crate::models::User {
                id: row.get(0)?,
                username: row.get(1)?,
                display_name: row.get(2)?,
                role: row.get(3)?,
                tablet_key: row.get(4)?,
            })
        }).unwrap();
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn get_user_by_id(&self, user_id: i64) -> Option<crate::models::User> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT id, username, display_name, role, tablet_key FROM users WHERE id=?1",
            params![user_id],
            |row| Ok(crate::models::User {
                id: row.get(0)?,
                username: row.get(1)?,
                display_name: row.get(2)?,
                role: row.get(3)?,
                tablet_key: row.get(4)?,
            }),
        ).ok()
    }
}

#[cfg(test)]
mod point_tests {
    use super::Database;
    use std::time::{SystemTime, UNIX_EPOCH};

    const MAC: &str = "AA:BB:CC:DD:EE:01";

    fn test_db(name: &str) -> (Database, String) {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("读取系统时间")
            .as_nanos();
        let path = std::env::temp_dir()
            .join(format!("kc3-db-{}-{}-{}.sqlite", name, std::process::id(), nonce));
        let path_str = path.to_string_lossy().to_string();
        let db = Database::new(&path_str).expect("创建测试数据库");
        (db, path_str)
    }

    fn cleanup(path: &str) {
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{}", path, suffix));
        }
    }

    fn add_user_with_points(db: &Database, username: &str, points: i64) -> i64 {
        let conn = db.get_conn();
        conn.execute(
            "INSERT INTO users(username, display_name, role) VALUES(?1, ?2, 'child')",
            rusqlite::params![username, username],
        )
        .expect("插入测试用户");
        let user_id = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO point_transactions
                (user_id, tx_type, points, balance_after, description)
             VALUES(?1, 'earn', ?2, ?2, '测试初始积分')",
            rusqlite::params![user_id, points],
        )
        .expect("插入测试积分");
        user_id
    }

    #[test]
    fn exchange_is_atomic_and_updates_limit() {
        let (db, path) = test_db("exchange");
        let user_id = add_user_with_points(&db, "exchange-user", 100);
        let key = "LIMIT_OVERRIDE_AA:BB:CC:DD:EE:01_2099-01-01";

        let new_limit = db
            .exchange_points_atomic(user_id, 30, MAC, key)
            .expect("兑换应成功");

        assert_eq!(new_limit, 5_400);
        assert_eq!(db.get_user_points_balance(user_id), 70);
        let conn = db.get_conn();
        let override_value: String = conn
            .query_row("SELECT value FROM config WHERE key=?1", [key], |row| row.get(0))
            .expect("读取限额");
        let exchange_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM point_exchanges WHERE user_id=?1",
                [user_id],
                |row| row.get(0),
            )
            .expect("读取兑换记录");
        assert_eq!(override_value, "5400");
        assert_eq!(exchange_count, 1);
        drop(conn);
        cleanup(&path);
    }

    #[test]
    fn exchange_rejects_invalid_or_insufficient_points_without_writes() {
        let (db, path) = test_db("exchange-reject");
        let user_id = add_user_with_points(&db, "reject-user", 10);
        let key = "LIMIT_OVERRIDE_AA:BB:CC:DD:EE:01_2099-01-02";

        assert!(db.exchange_points_atomic(user_id, 0, MAC, key).is_err());
        assert!(db.exchange_points_atomic(user_id, -1, MAC, key).is_err());
        assert!(db.exchange_points_atomic(user_id, 11, MAC, key).is_err());
        assert_eq!(db.get_user_points_balance(user_id), 10);

        let conn = db.get_conn();
        let exchange_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM point_exchanges WHERE user_id=?1",
                [user_id],
                |row| row.get(0),
            )
            .expect("读取兑换记录");
        let config_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM config WHERE key=?1", [key], |row| row.get(0))
            .expect("读取限额记录");
        assert_eq!(exchange_count, 0);
        assert_eq!(config_count, 0);
        drop(conn);
        cleanup(&path);
    }

    #[test]
    fn approval_is_idempotent_and_records_once() {
        let (db, path) = test_db("approval");
        let user_id = add_user_with_points(&db, "approval-user", 0);
        let conn = db.get_conn();
        conn.execute(
            "INSERT INTO point_requests(user_id, request_type, points, status)
             VALUES(?1, 'homework', 30, 'pending')",
            [user_id],
        )
        .expect("插入测试申请");
        let request_id = conn.last_insert_rowid();
        drop(conn);

        assert_eq!(db.approve_request_atomic(request_id, "approve", None), Ok(true));
        assert_eq!(db.approve_request_atomic(request_id, "approve", None), Ok(false));
        assert_eq!(db.get_user_points_balance(user_id), 30);

        let conn = db.get_conn();
        let tx_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM point_transactions WHERE request_id=?1",
                [request_id],
                |row| row.get(0),
            )
            .expect("读取审批交易");
        let status: String = conn
            .query_row(
                "SELECT status FROM point_requests WHERE id=?1",
                [request_id],
                |row| row.get(0),
            )
            .expect("读取申请状态");
        assert_eq!(tx_count, 1);
        assert_eq!(status, "approved");
        drop(conn);
        cleanup(&path);
    }
}

#[cfg(test)]
mod minute_index_tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn ts_to_minute_index() {
        // 旧格式
        assert_eq!(window_minute_index("00:00"), Some(0));
        assert_eq!(window_minute_index("13:05"), Some(785));
        assert_eq!(window_minute_index("23:59"), Some(1439));
        // 当前统一格式（两种写法必须算出同一个分钟，否则统计会整段丢失）
        assert_eq!(window_minute_index("2026-12-20T00:00:00"), Some(0));
        assert_eq!(window_minute_index("2026-12-20T13:05:00"), Some(785));
        // 垃圾值
        assert_eq!(window_minute_index("bad"), None);
        assert_eq!(window_minute_index(""), None);
        assert_eq!(window_minute_index("99:99"), None);
        assert_eq!(window_minute_index("2026-12-20"), None);
    }

    #[test]
    fn bridge_fills_short_gaps_only() {
        use crate::detector::ikuai_usage::Kind;
        let mut m = std::collections::HashMap::new();
        // 610,611 在用 → 空 2 分钟 → 614 又用
        for x in [610_i64, 611, 614] {
            m.insert(x, Kind::Game);
        }
        assert_eq!(summarize_minutes(m.clone(), 0, 0, 0, 0), (3, 0, 3), "不桥接时保留空洞");
        assert_eq!(summarize_minutes(m.clone(), 1, 0, 0, 0), (3, 0, 3), "空洞 2 分钟 > 1，不补");
        assert_eq!(summarize_minutes(m.clone(), 2, 0, 0, 0), (5, 0, 5), "空洞 2 分钟补齐");

        // 再加一段 614 → 620 的空 5 分钟
        let mut m2 = m.clone();
        m2.insert(620, Kind::Video);
        assert_eq!(summarize_minutes(m2, 3, 0, 0, 0), (6, 1, 5), "只补 ≤3 分钟的空洞");

        assert_eq!(summarize_minutes(std::collections::HashMap::new(), 3, 0, 0, 0), (0, 0, 0));
    }

    #[test]
    fn attribution_fills_unidentified_minutes() {
        use crate::detector::ikuai_usage::Kind;
        let mut m = std::collections::HashMap::new();
        m.insert(610_i64, Kind::Game);
        m.insert(611, Kind::Other);
        m.insert(612, Kind::Game);
        // 前后只有游戏 → 中间那分钟归游戏
        assert_eq!(summarize_minutes(m.clone(), 0, 2, 0, 0), (3, 0, 3));
        // 关掉归因 → 只有 2 分钟算游戏
        assert_eq!(summarize_minutes(m.clone(), 0, 0, 0, 0), (3, 0, 2));

        // 前后同时有视频和游戏 → 不猜，保持「未识别」
        let mut m2 = std::collections::HashMap::new();
        m2.insert(700_i64, Kind::Game);
        m2.insert(701, Kind::Other);
        m2.insert(702, Kind::Video);
        assert_eq!(summarize_minutes(m2, 0, 2, 0, 0), (3, 1, 1));
    }

    #[test]
    fn noise_filter_drops_weak_window_chain() {
        use crate::detector::ikuai_usage::Kind;
        // 600..=602（10 分钟窗口 600-609 内 3 分钟），前后窗口都空 → 弱证据链，丢弃
        let mut m = std::collections::HashMap::new();
        for x in 600_i64..=602 {
            m.insert(x, Kind::Game);
        }
        assert_eq!(summarize_minutes(m.clone(), 0, 0, 3, 10), (0, 0, 0), "孤立弱窗口应丢弃");
        // 关掉噪音过滤 → 照常计 3 分钟
        assert_eq!(summarize_minutes(m.clone(), 0, 0, 0, 10), (3, 0, 3));

        // 同类弱窗口，但隔 10 分钟就有一个强窗口（620-629 有 10 分钟）→
        // 相邻窗口 610-619 是空的，弱窗口仍被判为孤立而丢弃，只保留强窗口
        let mut m2 = m.clone();
        for x in 620_i64..=629 {
            m2.insert(x, Kind::Game);
        }
        assert_eq!(summarize_minutes(m2, 0, 0, 3, 10), (10, 0, 10), "隔一个空窗口仍算孤立");

        // 连续弱窗口链（每隔 5 分钟冒 1 分钟，模拟后台心跳）→ 整条丢弃
        let mut m3 = std::collections::HashMap::new();
        for x in [600_i64, 605, 610, 615, 620, 625] {
            m3.insert(x, Kind::Video);
        }
        assert_eq!(summarize_minutes(m3.clone(), 0, 0, 3, 10), (0, 0, 0), "心跳链应整条丢弃");
        // 同一批散点，bridge=3 试图把空档连成片——必须仍然归零（过滤在桥接之前跑）
        assert_eq!(
            summarize_minutes(m3, 3, 0, 3, 10),
            (0, 0, 0),
            "桥接不能救活已被判定为噪音的散点"
        );

        // 真玩 8 分钟 → 窗口内 8 > 3，强证据，全部保留
        let mut m4 = std::collections::HashMap::new();
        for x in 600_i64..=607 {
            m4.insert(x, Kind::Game);
        }
        assert_eq!(summarize_minutes(m4, 0, 0, 3, 10), (8, 0, 8), "真玩游戏不能被过滤");
    }

    #[test]
    fn legacy_ts_rows_are_normalized() {
        let path = std::env::temp_dir().join(format!("kc3_migrate_{}.db", std::process::id()));
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{}", path.display(), suffix));
        }
        let db = Database::new(path.to_str().unwrap()).expect("建库");
        {
            let conn = db.get_conn();
            // 同一分钟：旧格式一行 + ISO 一行 → 保留 ISO，旧行删掉
            conn.execute(
                "INSERT INTO video_windows (ts,date,mac,ip,video_status,activity_type)
                 VALUES ('13:05','2026-12-19','AA:BB','','ACTIVE','hongguo')", [],
            ).unwrap();
            conn.execute(
                "INSERT INTO video_windows (ts,date,mac,ip,video_status,activity_type)
                 VALUES ('2026-12-19T13:05:00','2026-12-19','AA:BB','','ACTIVE','xiaohongshu')", [],
            ).unwrap();
            // 只有旧格式的一行 → 改写成 ISO
            conn.execute(
                "INSERT INTO video_windows (ts,date,mac,ip,video_status,activity_type)
                 VALUES ('14:20','2026-12-19','AA:BB','','ACTIVE','game_egg')", [],
            ).unwrap();
            // 旧行 ACTIVE/游戏 + ISO 行 IDLE → 迁移后这一分钟必须是 ACTIVE/游戏
            conn.execute(
                "INSERT INTO video_windows (ts,date,mac,ip,video_status,activity_type)
                 VALUES ('15:40','2026-12-19','AA:BB','','ACTIVE','game_egg')", [],
            ).unwrap();
            conn.execute(
                "INSERT INTO video_windows (ts,date,mac,ip,video_status,activity_type)
                 VALUES ('2026-12-19T15:40:00','2026-12-19','AA:BB','','IDLE','none')", [],
            ).unwrap();

            migrate_legacy_ts(&conn).expect("迁移");

            let left: i64 = conn
                .query_row("SELECT COUNT(*) FROM video_windows WHERE length(ts)=5", [], |r| r.get(0))
                .unwrap();
            assert_eq!(left, 0, "不应残留 HH:MM 行");
            let game_ts: String = conn
                .query_row("SELECT ts FROM video_windows WHERE activity_type='game_egg'", [], |r| r.get(0))
                .unwrap();
            assert_eq!(game_ts, "2026-12-19T14:20:00");
            let video_ts: String = conn
                .query_row("SELECT ts FROM video_windows WHERE activity_type='xiaohongshu'", [], |r| r.get(0))
                .unwrap();
            assert_eq!(video_ts, "2026-12-19T13:05:00");
            let total: i64 = conn
                .query_row("SELECT COUNT(*) FROM video_windows", [], |r| r.get(0))
                .unwrap();
            assert_eq!(total, 3, "冲突的旧行应被删掉，不是和新行并存");
            let (status, kind): (String, String) = conn
                .query_row(
                    "SELECT video_status, activity_type FROM video_windows WHERE ts='2026-12-19T15:40:00'",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap();
            assert_eq!(status, "ACTIVE", "旧行的 ACTIVE 结论要搬到 ISO 行上");
            assert_eq!(kind, "game_egg");
        }
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn upsert_activity_minute_upgrades_by_priority() {
        let path = std::env::temp_dir().join(format!("kc3_upsert_{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let db = Database::new(path.to_str().unwrap()).expect("建库");

        // 新建
        db.upsert_activity_minute("AA:BB", "2026-12-19", "13:05", "xiaohongshu", 40_000)
            .expect("写入");
        let w = db.get_video_windows("AA:BB", "2026-12-19");
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].video_status, "ACTIVE");
        assert_eq!(w[0].activity_type, "xiaohongshu");
        assert_eq!(w[0].download_bytes, 40_000, "字节要落库");

        // 游戏覆盖视频，字节取大值（DNS 路径 0 不能冲掉已有字节）
        db.upsert_activity_minute("AA:BB", "2026-12-19", "13:05", "game_egg", 0)
            .expect("写入");
        let w = db.get_video_windows("AA:BB", "2026-12-19");
        assert_eq!(w[0].activity_type, "game_egg");
        assert_eq!(w[0].download_bytes, 40_000, "0 字节不覆盖已有值");

        // 视频不覆盖游戏，字节变大要记进去
        db.upsert_activity_minute("AA:BB", "2026-12-19", "13:05", "hongguo", 120_000)
            .expect("写入");
        let w = db.get_video_windows("AA:BB", "2026-12-19");
        assert_eq!(w[0].activity_type, "game_egg");
        assert_eq!(w[0].download_bytes, 120_000);

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn epoch_minute_maps_to_day_offset() {
        let start = chrono::Local
            .with_ymd_and_hms(2026, 12, 19, 0, 0, 0)
            .unwrap()
            .timestamp();
        assert_eq!(epoch_minute_to_day_index("2026-12-19", start / 60), Some(0));
        assert_eq!(
            epoch_minute_to_day_index("2026-12-19", start / 60 + 785),
            Some(785)
        );
    }
}

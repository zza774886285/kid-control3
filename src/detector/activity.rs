use std::collections::HashMap;
use std::sync::Mutex;
use serde_json;
use super::domain_rules::classify_domains;

/// 衰减窗口默认值：命中一次目标域名后，后续多少分钟仍算 ACTIVE。
///
/// 原来是 10 分钟，锁屏时 App 后台刷新一次头像/推荐接口就能把之后 10 分钟全记成
/// 「在用」（2026-12-21 实测：07:34 一次 xhscdn 头像请求 → 07:34–07:44 全 ACTIVE，
/// 8:07 又一次 → 再 11 分钟）。真人在用时每分钟都有新请求，2 分钟足够接上；
/// 游戏长连接由爱快 App 增量单独兜底，不依赖衰减。
const DECAY_WINDOWS_DEFAULT: i32 = 2;

fn decay_windows(db: &crate::db::Database) -> i32 {
    db.get_config("USAGE_DECAY_MIN")
        .and_then(|v| v.parse().ok())
        .unwrap_or(DECAY_WINDOWS_DEFAULT)
        .clamp(0, 10)
}
const BW_THRESHOLD: i64 = 50_000;

struct DeviceState {
    idle_count: i32,
    last_active_ts: Option<f64>,
}

pub struct ActivityDetector {
    states: Mutex<HashMap<String, DeviceState>>,
    prev_bytes: Mutex<HashMap<String, i64>>,
    dns_cache: Mutex<HashMap<String, Vec<(f64, Vec<String>)>>>,
}

impl ActivityDetector {
    pub fn new() -> Self {
        Self {
            states: Mutex::new(HashMap::new()),
            prev_bytes: Mutex::new(HashMap::new()),
            dns_cache: Mutex::new(HashMap::new()),
        }
    }

    pub fn calc_bytes_delta(&self, mac: &str, current: i64) -> i64 {
        let mut prev = self.prev_bytes.lock().unwrap();
        let prev_val = prev.get(mac).copied().unwrap_or(0);
        prev.insert(mac.to_string(), current);
        (current - prev_val).max(0)
    }

    pub fn add_dns(&self, mac: &str, ts: f64, domains: Vec<String>) {
        let mut cache = self.dns_cache.lock().unwrap();
        let entry = cache.entry(mac.to_string()).or_insert_with(Vec::new);
        entry.push((ts, domains));
        entry.retain(|(t, _)| *t >= ts - 60.0);
    }

    pub fn get_cached_domains(&self, mac: &str) -> Vec<String> {
        let cache = self.dns_cache.lock().unwrap();
        let mut result = Vec::new();
        if let Some(entries) = cache.get(mac) {
            for (_, domains) in entries {
                result.extend(domains.iter().cloned());
            }
        }
        result.sort();
        result.dedup();
        result
    }

    pub fn detect_and_record(&self, mac: &str, ip: &str, ts: f64,
        dns_domains: Vec<String>, conn_count: i32, bytes_delta: i64,
        dst_ips: &[String],
        force_idle: bool,
        ip_registry: &crate::detector::ip_registry::GameIpRegistry,
        db: &crate::db::Database) -> crate::models::ActivityResult
    {
        let minute_ts = format_time(ts);
        let date_str = format_date(ts);

        self.add_dns(mac, ts, dns_domains.clone());

        let cls = classify_domains(&dns_domains);
        let has_dns = !force_idle && cls.category != "NONE";

        let has_traffic = !force_idle && bytes_delta > BW_THRESHOLD;
        let has_conns = !force_idle && conn_count >= 2;
        // 连接表信号：目标 IP 匹配游戏 IP 注册表
        let has_game_conn = !force_idle && dst_ips.iter().any(|ip| ip_registry.is_game_ip(ip));
        // 双信号：DNS 命中 或 连接表命中游戏 IP
        let signal = has_dns || has_game_conn;

        let mut states = self.states.lock().unwrap();
        let state = states.entry(mac.to_string()).or_insert_with(|| DeviceState {
            idle_count: 0,
            last_active_ts: None,
        });

        let decay = decay_windows(db);
        let status = if force_idle {
            state.idle_count = decay;
            state.last_active_ts = None;
            "IDLE".to_string()
        } else if signal {
            state.idle_count = 0;
            state.last_active_ts = Some(ts);
            "ACTIVE".to_string()
        } else if state.last_active_ts.is_some() && state.idle_count < decay {
            // 衰减路径：之前活跃过，衰减计数器还没满 → 继续算 ACTIVE
            state.idle_count += 1;
            "ACTIVE".to_string()
        } else {
            // 超过衰减窗口，或从未活跃过 → IDLE
            state.idle_count = decay;
            "IDLE".to_string()
        };

        let activity_type = if status == "ACTIVE" {
            cls.category.to_lowercase()
        } else {
            "none".to_string()
        };

        let _ = db.insert_video_window(
            &minute_ts, &date_str, mac, ip,
            bytes_delta, self.get_cached_domains(mac).len() as i64,
            &serde_json::to_string(&dns_domains.iter().take(10).collect::<Vec<_>>()).unwrap_or_else(|_| "[]".to_string()),
            &serde_json::to_string(&cls.domains).unwrap_or_else(|_| "[]".to_string()),
            if status == "ACTIVE" { 100 } else { 0 },
            &status, &activity_type,
        );

        let _ = db.upsert_session(mac, &date_str, &minute_ts, &status, &cls.name,
            &serde_json::to_string(&cls.domains).unwrap_or_else(|_| "[]".to_string()));

        crate::models::ActivityResult {
            mac: mac.to_string(),
            ip: ip.to_string(),
            status,
            category: cls.category,
            name: cls.name,
            bytes_delta,
            conn_count,
            has_dns,
            has_traffic,
            has_conns,
            signal,
            is_silent: false,
        }
    }
}

fn format_time(ts: f64) -> String {
    let dt = chrono::DateTime::from_timestamp(ts as i64, 0)
        .unwrap_or_default()
        .with_timezone(&chrono::Local);
    dt.format("%Y-%m-%dT%H:%M:00").to_string()
}

fn format_date(ts: f64) -> String {
    let dt = chrono::DateTime::from_timestamp(ts as i64, 0)
        .unwrap_or_default()
        .with_timezone(&chrono::Local);
    dt.format("%Y-%m-%d").to_string()
}

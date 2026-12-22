use serde_json::Value;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tracing::{debug, info, warn};

/// 同一次采集周期里多台设备复用同一份 DNS 快照的时间
const SNAPSHOT_TTL: Duration = Duration::from_secs(15);

/// 每次抓取的记录条数。atomdns 的审计条数是全客户端共享的，实测 200 条只覆盖
/// 约 55 秒（比下面 1 分钟的时间窗还短，会系统性漏条），500 条覆盖约 170 秒。
const FETCH_LIMIT: usize = 500;

pub struct DnsCollector {
    /// 多个 DNS 采集源（atom/mosdns 的 API 地址）。设备一次查询只发往其中一台，
    /// 所以各源的审计日志互不重叠，合并后按记录去重即可。
    pub mosdns_urls: Vec<String>,
    last_answers: Mutex<Vec<String>>,
    /// 共用快照（各源合并去重后的结果）：采集循环每轮会给每台设备各调一次，
    /// 复用同一份响应避免重复拉取
    snapshot: Mutex<Option<(Instant, Arc<Vec<Value>>)>>,
    /// 各源上一轮是否拉取失败。只在状态翻转时打 warn/info，避免一台离线后每分钟刷屏
    source_down: Mutex<Vec<bool>>,
}

impl DnsCollector {
    pub fn new(mosdns_urls: Vec<String>) -> Self {
        let n = mosdns_urls.len();
        Self {
            mosdns_urls,
            last_answers: Mutex::new(Vec::new()),
            snapshot: Mutex::new(None),
            source_down: Mutex::new(vec![false; n]),
        }
    }

    /// 获取上次 DNS 查询的应答 IP 列表
    pub fn get_last_answers(&self) -> Vec<String> {
        self.last_answers.lock().unwrap().clone()
    }

    /// 从 DNS 程序（atomdns）获取最近的审计日志，按 IP 过滤，返回域名列表
    pub async fn fetch_recent_domains(&self, client: &reqwest::Client, mac: &str, ip: &str) -> Vec<String> {
        let logs = self.recent_logs(client, mac).await;

        // 1. 过滤：只保留最近 1 分钟 + 匹配设备 IP
        let now = chrono::Local::now();
        let cutoff = now - chrono::Duration::minutes(1);
        let mut domains = Vec::new();
        let mut answers = Vec::new();

        for entry in logs.iter() {
            // 时间过滤
            if let Some(query_time) = entry.get("query_time").and_then(|v| v.as_str()) {
                if let Ok(ts) = chrono::DateTime::parse_from_rfc3339(query_time) {
                    if ts < cutoff { continue; }
                }
            }

            // IP 过滤：Go 版 mosdns 返回 ::ffff:192.0.2.10 这种形式，atomdns 返回纯 IPv4
            let client_ip = entry.get("client_ip").and_then(|v| v.as_str()).unwrap_or("");
            let pure_ip = client_ip.strip_prefix("::ffff:").unwrap_or(client_ip);
            if pure_ip != ip { continue; }

            // 提取域名，过滤反向DNS查询噪音
            if let Some(domain) = entry.get("query_name").and_then(|v| v.as_str()) {
                let d = domain.to_lowercase();
                if d.is_empty() || domains.contains(&d) { continue; }
                if d.ends_with(".ip6.arpa") || d.ends_with(".in-addr.arpa") { continue; }
                domains.push(d);
            }

            // 提取 DNS 应答中的 IP 地址
            if let Some(ans_arr) = entry.get("answers").and_then(|v| v.as_array()) {
                for ans in ans_arr {
                    // atomdns 的 answers 是 [{"type":"A","ttl":2,"data":"1.2.3.4"}]，旧版是字符串数组
                    let ip_str = match ans.as_str() {
                        Some(s) => Some(s),
                        None => ans.get("data").and_then(|v| v.as_str()),
                    };
                    if let Some(ip_str) = ip_str {
                        let clean_ip = ip_str.strip_prefix("::ffff:").unwrap_or(ip_str).to_string();
                        if !clean_ip.is_empty() && !answers.contains(&clean_ip) {
                            answers.push(clean_ip);
                        }
                    }
                }
            }
        }

        // 缓存应答 IP 供自动发现使用
        *self.last_answers.lock().unwrap() = answers;

        domains
    }

    /// 取一份审计日志快照：`SNAPSHOT_TTL` 内复用，过期才重新拉。
    async fn recent_logs(&self, client: &reqwest::Client, mac: &str) -> Arc<Vec<Value>> {
        // 先看缓存快照（这里不能跨 await 持锁）
        if let Some(logs) = self.cached_snapshot() {
            return logs;
        }
        let logs = Arc::new(self.fetch_all(client, mac).await);
        // 一个源都没拿到数据时不写快照，让下一台设备立刻重试
        if !logs.is_empty() {
            *self.snapshot.lock().unwrap() = Some((Instant::now(), Arc::clone(&logs)));
        }
        logs
    }

    fn cached_snapshot(&self) -> Option<Arc<Vec<Value>>> {
        let guard = self.snapshot.lock().unwrap();
        match guard.as_ref() {
            Some((at, logs)) if at.elapsed() < SNAPSHOT_TTL => Some(Arc::clone(logs)),
            _ => None,
        }
    }

    /// 并发拉取所有源的审计日志，合并后按记录去重。
    /// 一台离线只影响它自己那份数据，另一台照常返回。
    async fn fetch_all(&self, client: &reqwest::Client, mac: &str) -> Vec<Value> {
        let mut set = tokio::task::JoinSet::new();
        for (i, base) in self.mosdns_urls.iter().enumerate() {
            let client = client.clone();
            let base = base.clone();
            let mac = mac.to_string();
            set.spawn(async move { (i, query_logs(&client, &base, &mac).await) });
        }

        let mut results: Vec<(usize, Option<Vec<Value>>)> = Vec::new();
        while let Some(res) = set.join_next().await {
            match res {
                Ok(r) => results.push(r),
                Err(e) => warn!("DNS 采集任务异常: {}", e),
            }
        }
        results.sort_by_key(|(i, _)| *i);

        let mut merged: Vec<Value> = Vec::new();
        let mut down = vec![false; self.mosdns_urls.len()];
        for (i, opt) in results {
            if i >= down.len() { continue; }
            match opt {
                Some(logs) => merged.extend(logs),
                None => down[i] = true,
            }
        }

        // 只在「正常→失败」「失败→正常」时出声
        {
            let mut prev = self.source_down.lock().unwrap();
            if prev.len() != down.len() {
                prev.resize(down.len(), false);
            }
            for (i, &is_down) in down.iter().enumerate() {
                if is_down != prev[i] {
                    if is_down {
                        warn!("DNS 采集源不可用: {}", self.mosdns_urls[i]);
                    } else {
                        info!("DNS 采集源已恢复: {}", self.mosdns_urls[i]);
                    }
                }
                prev[i] = is_down;
            }
        }

        dedupe_logs(merged)
    }
}

/// 拉取单个源的审计日志。失败只 debug，状态告警由 `fetch_all` 统一做。
async fn query_logs(client: &reqwest::Client, base: &str, mac: &str) -> Option<Vec<Value>> {
    let url = format!("{}/api/v2/audit/logs?limit={}", base.trim_end_matches('/'), FETCH_LIMIT);
    let resp = match client.get(&url).timeout(Duration::from_secs(10)).send().await {
        Ok(r) => r,
        Err(e) => {
            debug!("DNS 采集失败 ({}): {}", mac, e);
            return None;
        }
    };
    let data: Value = match resp.json().await {
        Ok(v) => v,
        Err(e) => {
            debug!("DNS JSON 解析失败 ({}): {}", mac, e);
            return None;
        }
    };
    // atomdns 返回 {"pagination":…,"logs":[…]}；旧版 Go mosdns 返回裸数组，两种都认
    if let Some(arr) = data.as_array() {
        return Some(arr.clone());
    }
    match data.get("logs").and_then(|v| v.as_array()) {
        Some(arr) => Some(arr.clone()),
        None => {
            debug!("DNS 响应里没有 logs 数组 ({})", mac);
            None
        }
    }
}

/// 多源合并去重：同一台设备的同一条查询不会出现在两个源里，重复只会来自
/// 设备重试或并发查询，按 (时间, 客户端, 域名, 类型) 判重。
fn dedupe_logs(logs: Vec<Value>) -> Vec<Value> {
    let key_of = |v: &Value| -> (String, String, String, String) {
        let get = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
        (get("query_time"), get("client_ip"), get("query_name"), get("query_type"))
    };
    let mut seen: HashSet<(String, String, String, String)> = HashSet::with_capacity(logs.len());
    let mut out = Vec::with_capacity(logs.len());
    for v in logs {
        let k = key_of(&v);
        if seen.insert(k) {
            out.push(v);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn entry(ts: &str, ip: &str, name: &str) -> Value {
        json!({"query_time": ts, "client_ip": ip, "query_name": name, "query_type": "A"})
    }

    #[test]
    fn dedupe_keeps_union_of_sources() {
        let a = entry("2026-12-22T13:00:00Z", "10.1.1.97", "a.com");
        let b = entry("2026-12-22T13:00:01Z", "10.1.1.97", "b.com");
        let b_dup = entry("2026-12-22T13:00:01Z", "10.1.1.97", "b.com");
        let out = dedupe_logs(vec![a.clone(), b.clone(), b_dup]);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0], a);
        assert_eq!(out[1], b);
    }

    #[test]
    fn collector_accepts_multiple_sources() {
        let c = DnsCollector::new(vec!["http://127.0.0.1:9099".into(), "http://10.1.1.149:80".into()]);
        assert_eq!(c.mosdns_urls.len(), 2);
        assert!(c.get_last_answers().is_empty());
    }
}

//! 爱快 MAC 访问控制（黑名单模式）：断网 / 解封。
//!
//! 实测行为（2026-12-18，小米音箱 + 华为平板）：
//! - 黑名单模式 `acl_mac=0` 下，规则 `enabled=yes` 即禁止该 MAC 出网
//! - 一条规则同时覆盖 IPv4 和 IPv6，内网通信保留（LAN 内仍可访问）
//! - 生效与撤销都在 1~2 秒内，已建立的连接会立即断开

use serde_json::{json, Value};
use tracing::info;

use super::client::IkuaiClient;

const RULES_PATH: &str = "/security/mac-rules";

/// 爱快内部 MAC 用小写带冒号
fn norm(mac: &str) -> String {
    mac.trim().to_lowercase()
}

/// 规则名：`kc3-` 前缀 + MAC 后 8 位，便于在爱快面板里一眼认出是本系统建的
fn rule_name(mac: &str) -> String {
    let hex: String = mac.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    let tail = if hex.len() > 8 { &hex[hex.len() - 8..] } else { &hex[..] };
    format!("kc3-{}", tail.to_uppercase())
}

/// 全天生效的时间条件（爱快规则必须带 time，本系统的时间管控自己做，不靠它）
fn full_day_time() -> Value {
    json!({
        "custom": [{
            "type": "weekly",
            "weekdays": "1234567",
            "start_time": "00:00",
            "end_time": "23:59",
            "comment": ""
        }],
        "object": {}
    })
}

async fn list(client: &IkuaiClient) -> Vec<Value> {
    match client.get(RULES_PATH).await {
        Some(v) => v.get("data").and_then(|d| d.as_array()).cloned().unwrap_or_default(),
        None => vec![],
    }
}

fn find_mac<'a>(rules: &'a [Value], mac: &str) -> Option<&'a Value> {
    let target = norm(mac);
    rules.iter().find(|rule| {
        rule.get("mac")
            .and_then(|v| v.as_str())
            .map(|m| m.eq_ignore_ascii_case(&target))
            .unwrap_or(false)
    })
}

/// 设置封禁状态。
///
/// - 封禁：规则不存在则新建，存在则改 `enabled=yes`
/// - 解封：规则存在则改 `enabled=no`；不存在视为已解封（返回 true）
pub async fn set_blocked(client: &IkuaiClient, mac: &str, blocked: bool) -> bool {
    let rules = list(client).await;
    let enabled = if blocked { "yes" } else { "no" };

    match find_mac(&rules, mac) {
        Some(rule) => {
            let mut body = rule.clone();
            let Some(obj) = body.as_object_mut() else {
                return false;
            };
            obj.insert("enabled".to_string(), json!(enabled));
            let ok = client.put(RULES_PATH, &body).await.is_some();
            if ok {
                info!("MAC 规则 {} → enabled={}", norm(mac), enabled);
            }
            ok
        }
        None if blocked => {
            let body = json!({
                "tagname": rule_name(mac),
                "mac": norm(mac),
                "comment": "kid-control3",
                "enabled": "yes",
                "expires": 0,
                "time": full_day_time(),
            });
            let ok = client.post(RULES_PATH, &body).await.is_some();
            if ok {
                info!("MAC 规则 {} 已新建并封禁", norm(mac));
            }
            ok
        }
        None => true,
    }
}

/// 该 MAC 当前是否处于封禁状态。
pub async fn is_blocked(client: &IkuaiClient, mac: &str) -> bool {
    let rules = list(client).await;
    find_mac(&rules, mac)
        .and_then(|rule| rule.get("enabled").and_then(|v| v.as_str()))
        .map(|enabled| enabled == "yes")
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_name_uses_mac_tail() {
        assert_eq!(rule_name("A0:DE:0F:45:2D:39"), "kc3-0F452D39");
        assert_eq!(rule_name("80:5f:c5:31:4d:5e"), "kc3-C5314D5E");
    }

    #[test]
    fn norm_lowercases_and_trims() {
        assert_eq!(norm(" A0:DE:0F:45:2D:39 "), "a0:de:0f:45:2d:39");
    }

    #[test]
    fn find_mac_is_case_insensitive() {
        let rules = vec![json!({"id": 1, "mac": "a0:de:0f:45:2d:39", "enabled": "yes"})];
        assert!(find_mac(&rules, "A0:DE:0F:45:2D:39").is_some());
        assert!(find_mac(&rules, "80:5F:C5:31:4D:5E").is_none());
    }
}
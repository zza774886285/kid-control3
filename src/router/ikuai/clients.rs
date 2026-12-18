//! 爱快终端信息：MAC → IPv4 映射。
//!
//! 两个来源合并：
//! - `/network/dhcp/static`：静态绑定（孩子平板都做了静态 IP，最稳）
//! - `/network/dhcp/clients`：当前 DHCP 租约（覆盖没做静态的设备）
//!
//! 静态绑定优先，避免租约表里出现异常 IP 时抖动。

use std::collections::HashMap;

use serde_json::Value;
use tracing::error;

use super::client::IkuaiClient;

/// 单次拉取条数上限，爱快分页返回。
const PAGE_SIZE: usize = 500;

fn collect(map: &mut HashMap<String, String>, entry: &Value, overwrite: bool) {
    let Some(mac) = entry.get("mac").and_then(|v| v.as_str()) else {
        return;
    };
    let Some(ip) = entry.get("ip_addr").and_then(|v| v.as_str()) else {
        return;
    };
    if mac.is_empty() || ip.is_empty() {
        return;
    }
    let key = mac.to_uppercase();
    if overwrite {
        map.insert(key, ip.to_string());
    } else {
        map.entry(key).or_insert_with(|| ip.to_string());
    }
}

pub async fn mac_ip_map(client: &IkuaiClient) -> HashMap<String, String> {
    let mut map: HashMap<String, String> = HashMap::new();

    // 静态绑定先入，优先级最高
    match client
        .get(&format!("/network/dhcp/static?page=1&page_size={}", PAGE_SIZE))
        .await
    {
        Some(v) => {
            let entries = v
                .get("static_data")
                .and_then(|d| d.as_array())
                .or_else(|| v.get("data").and_then(|d| d.as_array()))
                .cloned()
                .unwrap_or_default();
            for entry in &entries {
                collect(&mut map, entry, true);
            }
        }
        None => error!("爱快 DHCP 静态绑定查询失败"),
    }

    // 当前租约补漏
    match client
        .get(&format!("/network/dhcp/clients?page=1&page_size={}", PAGE_SIZE))
        .await
    {
        Some(v) => {
            let entries = v.get("data").and_then(|d| d.as_array()).cloned().unwrap_or_default();
            for entry in &entries {
                collect(&mut map, entry, false);
            }
        }
        None => error!("爱快 DHCP 租约查询失败"),
    }

    map
}
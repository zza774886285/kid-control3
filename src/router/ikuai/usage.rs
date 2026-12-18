//! 爱快 App 流量接口：按终端取当天各 App 的累计字节。
//!
//! 端点 `/api/v4.0/monitoring/clients/app-protocols/load?ip=&mac=&page_size=`
//! 返回每行 `{appid, appname, total, download, upload, conn_cnt}`，其中 `total`
//! 是**当天累计**字节（次日本机归零），没有时间戳，所以时长要靠外部采样求增量。

use serde_json::Value;

use super::client::IkuaiClient;

/// 单次拉取条数，够覆盖一台平板一天见过的所有协议
const PAGE_SIZE: usize = 200;

/// 返回 (app 名, 当天累计字节)。接口失败返回空 vec。
pub async fn app_traffic(client: &IkuaiClient, ip: &str, mac: &str) -> Vec<(String, i64)> {
    if ip.is_empty() || mac.is_empty() {
        return vec![];
    }
    // 爱快的 MAC 参数区分大小写：大写 MAC 会返回 code=0 但 data 为空，必须小写
    let path = format!(
        "/monitoring/clients/app-protocols/load?ip={}&mac={}&page_size={}",
        ip,
        mac.trim().to_lowercase(),
        PAGE_SIZE
    );
    let Some(value) = client.get(&path).await else {
        return vec![];
    };
    let rows = value
        .get("data")
        .and_then(|d| d.as_array())
        .cloned()
        .unwrap_or_default();

    rows.iter()
        .filter_map(|row: &Value| {
            let name = row.get("appname").and_then(|v| v.as_str())?.trim().to_string();
            if name.is_empty() {
                return None;
            }
            let total = row
                .get("total")
                .and_then(|v| v.as_i64())
                .or_else(|| {
                    let down = row.get("total_down").and_then(|v| v.as_i64()).unwrap_or(0);
                    let up = row.get("total_up").and_then(|v| v.as_i64()).unwrap_or(0);
                    Some(down + up)
                })
                .unwrap_or(0);
            Some((name, total))
        })
        .collect()
}
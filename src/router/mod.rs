//! 路由后端：只支持爱快（iKuai）REST v4.0。
//!
//! 历史背景：早期版本同时支持 RouterOS 和爱快，靠 `ROUTER_BACKEND` 切换。
//! ROS CHR 已下线，ROS 实现（`crate::ros`）与 DPI MySQL 数据源一并移除，
//! 需要回到双后端版本的镜像见 `kirin1989/kid-control3:ros-final`。
//!
//! 爱快只用 MAC 级封禁：实测一条 MAC 访问控制规则同时覆盖 IPv4/IPv6，
//! 所以 block/unblock 的 `ip`、`ipv6_comment`、`block_list` 参数保留但忽略。

pub mod ikuai;

use std::collections::HashMap;

use tracing::{info, warn};

use ikuai::IkuaiClient;

/// 设备当前连接明细。爱快没有等价接口，字段恒为空（活动判定回退 DNS 信号）。
pub struct ConnectionDetail {
    pub total_bytes: i64,
    pub conn_count: i32,
    pub dst_ips: Vec<String>,
}

pub struct RouterClient {
    client: IkuaiClient,
}

impl RouterClient {
    /// 从环境变量构造爱快后端。
    ///
    /// 必填 `IKUA_BASE_URL`、`IKUA_TOKEN`。`ROUTER_BACKEND` 已无意义，
    /// 若仍被设为非 ikuai 的值只打一条警告，避免旧 compose 文件直接启动失败。
    pub fn from_env() -> anyhow::Result<Self> {
        if let Ok(v) = std::env::var("ROUTER_BACKEND") {
            if !v.eq_ignore_ascii_case("ikuai") {
                warn!("ROUTER_BACKEND={} 已废弃：当前版本只支持 ikuai，忽略该变量", v);
            }
        }
        let base_url = std::env::var("IKUA_BASE_URL")
            .unwrap_or_else(|_| "https://10.1.1.250".to_string());
        let token = std::env::var("IKUA_TOKEN").unwrap_or_default();
        if token.trim().is_empty() {
            anyhow::bail!("必须设置 IKUA_TOKEN（爱快 API 令牌）");
        }
        info!("路由后端: ikuai ({})", base_url);
        Ok(Self {
            client: IkuaiClient::new(&base_url, token.trim()),
        })
    }

    pub fn name(&self) -> &'static str {
        "ikuai"
    }

    /// 断网（按 MAC）。
    pub async fn block(&self, mac: &str, _ip: &str, _ipv6_comment: &str, _block_list: &str) -> bool {
        ikuai::mac::set_blocked(&self.client, mac, true).await
    }

    /// 解封（按 MAC）。
    pub async fn unblock(&self, mac: &str, _ip: &str, _ipv6_comment: &str, _block_list: &str) -> bool {
        ikuai::mac::set_blocked(&self.client, mac, false).await
    }

    /// 当前是否处于封禁状态（查询设备实际状态，不是缓存）。
    pub async fn is_blocked(&self, mac: &str, _ip: &str, _block_list: &str) -> bool {
        ikuai::mac::is_blocked(&self.client, mac).await
    }

    /// MAC（大写）→ IPv4。
    pub async fn mac_ip_map(&self) -> HashMap<String, String> {
        ikuai::clients::mac_ip_map(&self.client).await
    }

    /// 设备当前连接明细：爱快没有等价接口，恒返回空（判定回退 DNS 信号）。
    pub async fn device_connections(&self, _ip: &str) -> ConnectionDetail {
        ConnectionDetail {
            total_bytes: 0,
            conn_count: 0,
            dst_ips: vec![],
        }
    }

    /// 按终端取当天各 App 的累计字节（爱快 L7 统计）。
    pub async fn app_traffic(&self, ip: &str, mac: &str) -> Vec<(String, i64)> {
        ikuai::usage::app_traffic(&self.client, ip, mac).await
    }
}
//! 路由后端抽象：ROS(RouterOS) 与 ikuai(爱快) 二选一，靠 `ROUTER_BACKEND` 环境变量切换。
//!
//! 设计要点：
//! - 用 enum dispatch 而不是 `dyn Trait`：不需要额外依赖，调用点只改类型名
//! - ROS 后端的实现原样留在 `crate::ros`，切回 ROS 只改环境变量
//! - ikuai 后端只用到 MAC 级封禁（实测一条规则同时覆盖 IPv4/IPv6）

pub mod ikuai;

use std::collections::HashMap;

use tracing::{info, warn};

use crate::ros::connections::ConnectionDetail;
use crate::ros::{RosClient, arp, connections, firewall as fw, ipv6};

use ikuai::IkuaiClient;

pub enum RouterClient {
    Ros(RosClient),
    Ikuai(IkuaiClient),
}

impl RouterClient {
    /// 按 `ROUTER_BACKEND`（默认 ros）构造后端。
    ///
    /// ROS 模式要求 ROS_HOST/ROS_USER/ROS_PASS；ikuai 模式要求 IKUA_BASE_URL/IKUA_TOKEN。
    pub fn from_env() -> anyhow::Result<Self> {
        let backend = std::env::var("ROUTER_BACKEND")
            .unwrap_or_else(|_| "ros".to_string())
            .to_lowercase();

        match backend.as_str() {
            "ikuai" => {
                let base_url = std::env::var("IKUA_BASE_URL")
                    .unwrap_or_else(|_| "https://10.1.1.250".to_string());
                let token = std::env::var("IKUA_TOKEN").unwrap_or_default();
                if token.trim().is_empty() {
                    anyhow::bail!("ROUTER_BACKEND=ikuai 时必须设置 IKUA_TOKEN");
                }
                info!("路由后端: ikuai ({})", base_url);
                Ok(Self::Ikuai(IkuaiClient::new(&base_url, token.trim())))
            }
            other => {
                if other != "ros" {
                    warn!("未知 ROUTER_BACKEND={}，回退 ros", other);
                }
                let host = std::env::var("ROS_HOST").unwrap_or_default();
                let port: u16 = std::env::var("ROS_PORT")
                    .unwrap_or_else(|_| "80".to_string())
                    .parse()
                    .unwrap_or(80);
                let user = std::env::var("ROS_USER").unwrap_or_default();
                let pass = std::env::var("ROS_PASS").unwrap_or_default();
                if host.trim().is_empty() {
                    anyhow::bail!("ROUTER_BACKEND=ros 时必须设置 ROS_HOST");
                }
                info!("路由后端: ros ({}:{})", host, port);
                Ok(Self::Ros(RosClient::new(&host, port, &user, &pass)))
            }
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::Ros(_) => "ros",
            Self::Ikuai(_) => "ikuai",
        }
    }

    /// 断网。ikuai 只认 MAC（一条规则覆盖双栈，`ip`/`ipv6_comment` 忽略）。
    pub async fn block(&self, mac: &str, ip: &str, ipv6_comment: &str, block_list: &str) -> bool {
        match self {
            Self::Ros(client) => {
                let ipv4_ok = fw::block_ip(client, ip, block_list).await;
                let ipv6_ok = if ipv6_comment.is_empty() {
                    true
                } else {
                    ipv6::block_ipv6(client, ipv6_comment).await
                };
                ipv4_ok && ipv6_ok
            }
            Self::Ikuai(client) => ikuai::mac::set_blocked(client, mac, true).await,
        }
    }

    /// 解封。
    pub async fn unblock(&self, mac: &str, ip: &str, ipv6_comment: &str, block_list: &str) -> bool {
        match self {
            Self::Ros(client) => {
                let ipv4_ok = fw::unblock_ip(client, ip, block_list).await;
                let ipv6_ok = if ipv6_comment.is_empty() {
                    true
                } else {
                    ipv6::unblock_ipv6(client, ipv6_comment).await
                };
                ipv4_ok && ipv6_ok
            }
            Self::Ikuai(client) => ikuai::mac::set_blocked(client, mac, false).await,
        }
    }

    /// 当前是否处于封禁状态（查询设备实际状态，不是缓存）。
    pub async fn is_blocked(&self, mac: &str, ip: &str, block_list: &str) -> bool {
        match self {
            Self::Ros(client) => fw::get_address_list_count(client, block_list, ip).await > 0,
            Self::Ikuai(client) => ikuai::mac::is_blocked(client, mac).await,
        }
    }

    /// MAC（大写）→ IPv4。
    pub async fn mac_ip_map(&self) -> HashMap<String, String> {
        match self {
            Self::Ros(client) => arp::get_mac_ip_map(client).await,
            Self::Ikuai(client) => ikuai::clients::mac_ip_map(client).await,
        }
    }

    /// 设备当前连接明细。ikuai 暂时没有等价接口，返回空（判定回退 DNS 信号）。
    pub async fn device_connections(&self, ip: &str) -> ConnectionDetail {
        match self {
            Self::Ros(client) => connections::get_device_connections(client, ip).await,
            Self::Ikuai(_) => ConnectionDetail {
                total_bytes: 0,
                conn_count: 0,
                dst_ips: vec![],
            },
        }
    }

    /// 按终端取当天各 App 的累计字节（爱快 L7 统计）。
    /// ROS 后端没有等价来源，返回空 vec，用量由 DPI MySQL 那条路负责。
    pub async fn app_traffic(&self, ip: &str, mac: &str) -> Vec<(String, i64)> {
        match self {
            Self::Ros(_) => vec![],
            Self::Ikuai(client) => ikuai::usage::app_traffic(client, ip, mac).await,
        }
    }
}
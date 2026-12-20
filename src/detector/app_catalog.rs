//! 监控 App 目录：web 端「监控开关」与时间线/日志的中文标签共用。
//!
//! 分类只有三种语义：
//! - video  计入「视频分钟」，也计入总时长
//! - game   计入「游戏分钟」，也计入总时长
//! - other  只计入总时长（不分类），适合微信、微博这类非娱乐项
//!
//! 目录外的 app id 由 `category_for` 兜底：`game_*` 视为游戏，其余视为 other。

use std::collections::HashMap;
use once_cell::sync::Lazy;

pub struct AppInfo {
    pub id: &'static str,
    pub label: &'static str,
    pub category: &'static str,
}

const CATALOG: &[AppInfo] = &[
    // ── 视频 / 短剧 ──
    AppInfo { id: "xiaohongshu", label: "小红书", category: "video" },
    AppInfo { id: "douyin", label: "抖音", category: "video" },
    AppInfo { id: "kuaishou", label: "快手", category: "video" },
    AppInfo { id: "tencent_video", label: "腾讯视频", category: "video" },
    AppInfo { id: "iqiyi", label: "爱奇艺", category: "video" },
    AppInfo { id: "youku", label: "优酷", category: "video" },
    AppInfo { id: "bilibili", label: "哔哩哔哩", category: "video" },
    AppInfo { id: "hongguo", label: "红果短剧", category: "video" },
    AppInfo { id: "mgtv", label: "芒果TV", category: "video" },
    AppInfo { id: "xigua", label: "西瓜视频", category: "video" },
    AppInfo { id: "weishi", label: "微视", category: "video" },
    AppInfo { id: "youtube", label: "YouTube", category: "video" },
    // ── 游戏 ──
    AppInfo { id: "game_egg", label: "蛋仔派对", category: "game" },
    AppInfo { id: "game_preternatural", label: "超自然行动组", category: "game" },
    AppInfo { id: "game_miga", label: "米加小镇", category: "game" },
    // ── 其他（默认不监控，用于区分「不该计时」的流量） ──
    AppInfo { id: "xhs_shop", label: "小红书商城", category: "other" },
    AppInfo { id: "xhs_ads", label: "小红书广告", category: "other" },
    AppInfo { id: "wechat", label: "微信", category: "other" },
    AppInfo { id: "qq", label: "QQ", category: "other" },
    AppInfo { id: "weibo", label: "微博", category: "other" },
    AppInfo { id: "zhihu", label: "知乎", category: "other" },
    AppInfo { id: "telegram", label: "Telegram", category: "other" },
    AppInfo { id: "bm7_iptv", label: "电视直播", category: "other" },
];

static BY_ID: Lazy<HashMap<&'static str, &'static AppInfo>> =
    Lazy::new(|| CATALOG.iter().map(|a| (a.id, a)).collect());

pub fn all() -> &'static [AppInfo] {
    CATALOG
}

pub fn lookup(id: &str) -> Option<&'static AppInfo> {
    BY_ID.get(id).copied()
}

/// 中文标签；目录外返回原 id
pub fn label_for(id: &str) -> String {
    lookup(id)
        .map(|a| a.label.to_string())
        .unwrap_or_else(|| id.to_string())
}

/// video / game / other；目录外按前缀猜
pub fn category_for(id: &str) -> &'static str {
    match lookup(id) {
        Some(a) => a.category,
        None => {
            if id.starts_with("game_") || id == "game" {
                "game"
            } else {
                "other"
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_apps_have_labels_and_categories() {
        assert_eq!(label_for("xiaohongshu"), "小红书");
        assert_eq!(category_for("xiaohongshu"), "video");
        assert_eq!(label_for("game_egg"), "蛋仔派对");
        assert_eq!(category_for("game_egg"), "game");
    }

    #[test]
    fn unknown_apps_fall_back_by_prefix() {
        assert_eq!(label_for("some_new_app"), "some_new_app");
        assert_eq!(category_for("some_new_app"), "other");
        assert_eq!(category_for("game_unknown"), "game");
    }
}
/// 基础设施/规则桶类的「不是内容」流量，出现在列表里只会干扰判断
#[allow(dead_code)]
const INFRA_PREFIXES: &[&str] = &[
    "v2_", "v2", "idc_", "pcdn", "cn_net", "apple", "android_", "windows", "ios_",
    "dns", "connectivity", "http", "tcp", "udp", "icmp", "quic", "ssl", "tls",
    "other", "unknown", "tencent_cloud", "ali_", "huawei_", "volcengine", "docker",
    "dev_mirrors", "wangsu", "ai_proxy", "vpn", "proxy", "ipv6", "ntp", "stun",
    "mqtt", "bittorrent", "app_store", "chrome_", "ads", "doh", "cloudflare",
    "fastly", "baishan", "aliyun", "google", "github", "microsoft", "icloud",
    "tplink", "homeassistant", "moviepilot", "copilot", "tencent_map", "akamai",
    "gstatic",
];

#[allow(dead_code)]
pub fn is_infra(app: &str) -> bool {
    let a = app.to_lowercase();
    INFRA_PREFIXES
        .iter()
        .any(|p| a == *p || a.starts_with(p))
}

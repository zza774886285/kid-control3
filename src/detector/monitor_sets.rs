//! 监控 App 清单：哪些 App 计入时长、进时间线。
//!
//! 配置存在 config 表（MONITOR_VIDEO_APPS / MONITOR_GAME_APPS / MONITOR_OTHER_APPS），
//! 键不存在时用环境变量播种（兼容旧部署）；键存在但为空表示「用户明确关掉了全部」。
//! 用量采集每轮都会重读，改完不用重启容器。

use std::collections::HashSet;

use tracing::warn;

use crate::db::Database;

pub const VIDEO_KEY: &str = "MONITOR_VIDEO_APPS";
pub const GAME_KEY: &str = "MONITOR_GAME_APPS";
pub const OTHER_KEY: &str = "MONITOR_OTHER_APPS";

const DEFAULT_VIDEO: &[&str] = &["xiaohongshu", "tencent_video", "hongguo"];
const DEFAULT_GAME: &[&str] = &["game_egg", "game_preternatural", "game_miga"];
const DEFAULT_OTHER: &[&str] = &[];

fn env_list(key: &str, default: &[&str]) -> HashSet<String> {
    match std::env::var(key) {
        Ok(v) if !v.trim().is_empty() => parse_csv(&v),
        _ => default.iter().map(|s| s.to_string()).collect(),
    }
}

fn parse_csv(v: &str) -> HashSet<String> {
    v.split(',')
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

/// 当前监控清单（视频 / 游戏 / 其他）
pub struct MonitorSets {
    pub video: HashSet<String>,
    pub game: HashSet<String>,
    pub other: HashSet<String>,
}

impl MonitorSets {
    pub fn all_ids(&self) -> Vec<String> {
        self.video
            .iter()
            .chain(self.game.iter())
            .chain(self.other.iter())
            .cloned()
            .collect()
    }

    pub fn is_monitored(&self, app: &str) -> bool {
        self.video.contains(app) || self.game.contains(app) || self.other.contains(app)
    }
}

/// 键缺失时用环境变量（或内置默认）播种并写库；键存在就按用户设置来，空字符串也算有效值。
fn load_or_seed(db: &Database, key: &str, env_key: &str, default: &[&str]) -> HashSet<String> {
    if let Some(v) = db.get_config(key) {
        return parse_csv(&v);
    }
    let seeded = env_list(env_key, default);
    let mut list: Vec<String> = seeded.into_iter().collect();
    list.sort();
    if let Err(e) = db.set_config(key, &list.join(",")) {
        warn!("写入监控清单 {} 失败: {}", key, e);
    }
    list.into_iter().collect()
}

pub fn monitor_sets(db: &Database) -> MonitorSets {
    MonitorSets {
        video: load_or_seed(db, VIDEO_KEY, "DPI_VIDEO_APPS", DEFAULT_VIDEO),
        game: load_or_seed(db, GAME_KEY, "DPI_GAME_APPS", DEFAULT_GAME),
        other: load_or_seed(db, OTHER_KEY, "DPI_OTHER_APPS", DEFAULT_OTHER),
    }
}

/// 按分类读/写清单，供 web 端开关使用。category 取 video / game / other。
pub fn set_monitored(db: &Database, app: &str, category: &str, enabled: bool) -> anyhow::Result<()> {
    let (key, env_key, default): (&str, &str, &[&str]) = match category {
        "video" => (VIDEO_KEY, "DPI_VIDEO_APPS", DEFAULT_VIDEO),
        "game" => (GAME_KEY, "DPI_GAME_APPS", DEFAULT_GAME),
        _ => (OTHER_KEY, "DPI_OTHER_APPS", DEFAULT_OTHER),
    };
    let mut set = load_or_seed(db, key, env_key, default);
    let app = app.trim().to_lowercase();
    if enabled {
        set.insert(app);
    } else {
        set.remove(&app);
    }
    let mut list: Vec<String> = set.into_iter().collect();
    list.sort();
    db.set_config(key, &list.join(","))
}
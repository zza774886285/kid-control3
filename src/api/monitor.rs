//! 监控 App 开关：web 端读/改「哪些 App 计入时长、进时间线」。
//!
//! 配置存在 config 表（MONITOR_VIDEO_APPS / MONITOR_GAME_APPS / MONITOR_OTHER_APPS），
//! 用量采集每轮重读，所以改完不用重启容器（最多一个采样周期生效）。

use std::collections::HashMap;
use std::sync::Arc;

use axum::{extract::State, Json};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::detector::{app_catalog, monitor_sets};
use crate::AppState;

#[derive(Deserialize)]
pub struct ToggleRequest {
    pub id: String,
    pub enabled: bool,
    #[serde(default)]
    pub category: Option<String>,
}

fn category_rank(c: &str) -> u8 {
    match c {
        "video" => 0,
        "game" => 1,
        _ => 2,
    }
}

/// GET /api/monitor-apps — 可监控的 App 清单 + 今日用量
pub async fn get_monitor_apps(State(state): State<Arc<AppState>>) -> Json<Value> {
    let sets = monitor_sets::monitor_sets(&state.db);

    // 今日各 App 的判定分钟数（来自 video_windows 的 ACTIVE 行，1 行 ≈ 1 分钟）
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let mut usage: HashMap<String, (i64, i64)> = HashMap::new();
    for (app, minutes, bytes) in state.db.get_day_app_usage(&today) {
        usage.insert(app, (minutes, bytes));
    }

    // id -> (label, category, known)
    let mut entries: HashMap<String, (String, String, bool)> = HashMap::new();
    for a in app_catalog::all() {
        entries.insert(
            a.id.to_string(),
            (a.label.to_string(), a.category.to_string(), true),
        );
    }
    for id in sets.all_ids() {
        entries
            .entry(id.clone())
            .or_insert_with(|| (app_catalog::label_for(&id), app_catalog::category_for(&id).to_string(), false));
    }

    let mut apps: Vec<Value> = entries
        .into_iter()
        .map(|(id, (label, category, known))| {
            let (minutes, bytes) = usage.get(&id).copied().unwrap_or((0, 0));
            let enabled = sets.is_monitored(&id);
            json!({
                "id": id,
                "label": label,
                "category": category,
                "known": known,
                "enabled": enabled,
                "minutes": minutes,
                "mb": (bytes as f64 / 1048576.0 * 10.0).round() / 10.0,
            })
        })
        .collect();

    apps.sort_by(|a, b| {
        let ca = a["category"].as_str().unwrap_or("other");
        let cb = b["category"].as_str().unwrap_or("other");
        let ea = a["enabled"].as_bool().unwrap_or(false);
        let eb = b["enabled"].as_bool().unwrap_or(false);
        let ma = a["minutes"].as_i64().unwrap_or(0);
        let mb = b["minutes"].as_i64().unwrap_or(0);
        category_rank(ca)
            .cmp(&category_rank(cb))
            .then(eb.cmp(&ea))
            .then(mb.cmp(&ma))
            .then_with(|| a["id"].as_str().unwrap_or("").cmp(b["id"].as_str().unwrap_or("")))
    });

    Json(json!({
        // 数据源固定是爱快 L7 应用统计（早期 DPI/MySQL 已移除）
        "source": "ikuai",
        "apps": apps,
    }))
}

/// POST /api/monitor-apps — 打开/关闭某个 App 的监控
pub async fn toggle_monitor_app(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ToggleRequest>,
) -> Json<Value> {
    let id = req.id.trim().to_lowercase();
    let valid = !id.is_empty()
        && id.len() <= 48
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if !valid {
        return Json(json!({"ok": false, "error": "App 标识不合法"}));
    }

    let category = match req.category.as_deref() {
        Some("video") | Some("game") | Some("other") => req.category.unwrap(),
        _ => app_catalog::category_for(&id).to_string(),
    };

    match monitor_sets::set_monitored(&state.db, &id, &category, req.enabled) {
        Ok(()) => {
            tracing::info!("监控开关：{} ({}) → {}", id, category, req.enabled);
            Json(json!({
                "ok": true,
                "id": id,
                "category": category,
                "enabled": req.enabled,
                "hint": "最多 1 分钟生效"
            }))
        }
        Err(e) => Json(json!({"ok": false, "error": e.to_string()})),
    }
}
//! 监控 App 开关：web 端读/改「哪些 App 计入时长、进时间线」。
//!
//! 配置存在 config 表（MONITOR_VIDEO_APPS / MONITOR_GAME_APPS / MONITOR_OTHER_APPS），
//! dpi_source 每 30 秒重读一次，所以改完不用重启容器。

use std::collections::HashMap;
use std::sync::Arc;

use axum::{extract::State, Json};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::detector::{app_catalog, dpi_source};
use crate::AppState;

/// 目录之外的 App 只有流量够大才展示，避免把几百个 v2_* 规则桶全推给前端
const DISCOVERED_MIN_BYTES: i64 = 5 * 1024 * 1024;
const DISCOVERED_LIMIT: i64 = 300;

#[derive(Deserialize)]
pub struct ToggleRequest {
    pub id: String,
    pub enabled: bool,
    #[serde(default)]
    pub category: Option<String>,
}

fn today_start() -> i64 {
    chrono::Local::now()
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .and_then(|dt| dt.and_local_timezone(chrono::Local).single())
        .map(|dt| dt.timestamp())
        .unwrap_or(0)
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
    let sets = dpi_source::monitor_sets(&state.db);
    let discovered = dpi_source::discovered_apps(today_start(), DISCOVERED_LIMIT).await;

    let mut usage: HashMap<String, (i64, i64)> = HashMap::new();
    if let Some(rows) = &discovered {
        for r in rows {
            usage.insert(r.app.clone(), (r.minutes, r.bytes));
        }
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
    if let Some(rows) = &discovered {
        for r in rows {
            if entries.contains_key(&r.app) {
                continue;
            }
            if r.bytes < DISCOVERED_MIN_BYTES || app_catalog::is_infra(&r.app) {
                continue;
            }
            entries.insert(
                r.app.clone(),
                (app_catalog::label_for(&r.app), app_catalog::category_for(&r.app).to_string(), false),
            );
        }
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
        "dpi": dpi_source::is_ready(),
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

    match dpi_source::set_monitored(&state.db, &id, &category, req.enabled) {
        Ok(()) => {
            tracing::info!("监控开关：{} ({}) → {}", id, category, req.enabled);
            Json(json!({
                "ok": true,
                "id": id,
                "category": category,
                "enabled": req.enabled,
                "hint": "最多 30 秒后生效"
            }))
        }
        Err(e) => Json(json!({"ok": false, "error": e.to_string()})),
    }
}
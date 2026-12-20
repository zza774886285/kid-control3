use std::sync::Arc;
use axum::{Json, extract::State};
use serde_json::{json, Value};
use crate::AppState;

pub async fn collect_api_data(state: &AppState) -> Result<Value, String> {
    let tablets = state.config.get_tablets();
    let mac_ip = state.router.mac_ip_map().await;
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();

    let mut devices = Vec::new();
    for (mac, tablet) in &tablets {
        let mac_upper = mac.to_uppercase();
        let ip = if tablet.ip.is_empty() { mac_ip.get(&mac_upper).cloned().unwrap_or_default() } else { tablet.ip.clone() };
        let online = !ip.is_empty();
        let (active_min, video_min, game_min) =
            crate::scheduler::usage::effective_minutes(&state.db, &state.config, &mac_upper, &today);
        let limit_sec = state.config.get_current_limit(&mac_upper);
        let usage_sec = active_min * 60;

        devices.push(json!({
            "mac": mac_upper,
            "name": tablet.name,
            "ip": ip,
            "online": online,
            "daily_active_min": active_min,
            "daily_video_min": video_min,
            "daily_game_min": game_min,
            "limit_sec": limit_sec,
            "usage_sec": usage_sec,
        }));
    }

    let config = state.config.get_all();
    // 查询所有设备今日的 video_windows
    let mut all_windows = Vec::new();
    for (mac, _) in &tablets {
        let mac_upper = mac.to_uppercase();
        let windows = state.db.get_video_windows(&mac_upper, &today);
        all_windows.extend(windows.into_iter().map(|w| {
            serde_json::to_value(w).unwrap_or(serde_json::Value::Null)
        }));
    }

    Ok(json!({
        "devices": devices,
        "config": config,
        "video_windows": all_windows,
        "backend": state.router.name(),
    }))
}

pub async fn get_data(State(state): State<Arc<AppState>>) -> Json<Value> {
    match collect_api_data(&state).await {
        Ok(data) => Json(data),
        Err(e) => Json(json!({"error": e}))
    }
}

pub async fn get_weekly_stats(State(state): State<Arc<AppState>>) -> Json<Value> {
    let rows = state.db.get_weekly_stats();
    let mut result = serde_json::Map::new();
    for (date, mac, active_min) in rows {
        let entry = result.entry(date).or_insert_with(|| json!({}));
        entry.as_object_mut().unwrap().insert(mac, json!(active_min));
    }
    Json(json!({"weekly": result}))
}

pub async fn get_recent_activity(State(state): State<Arc<AppState>>) -> Json<Value> {
    let rows = state.db.get_recent_activity(20);
    let tablets = state.config.get_tablets();
    let mut device_map: std::collections::HashMap<String, Vec<Value>> =
        std::collections::HashMap::new();
    for (ts, mac, status, activity_type) in rows {
        let entry = device_map.entry(mac).or_insert_with(Vec::new);
        // 提取 HH:mm
        let time = ts
            .split('T')
            .nth(1)
            .and_then(|s| s.get(..5))
            .unwrap_or("")
            .to_string();
        entry.push(json!({"time": time, "status": status, "type": activity_type}));
    }
    let devices: Vec<Value> = tablets
        .iter()
        .map(|(mac, tablet)| {
            let mac_upper = mac.to_uppercase();
            let minutes = device_map.get(&mac_upper).cloned().unwrap_or_default();
            json!({
                "mac": mac_upper,
                "name": tablet.name,
                "minutes": minutes,
            })
        })
        .collect();
    Json(json!({"devices": devices}))
}

pub async fn get_activity_log(
    State(state): State<Arc<AppState>>,
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Json<Value> {
    let mac = params
        .get("mac")
        .map(|s| s.trim().to_uppercase())
        .unwrap_or_default();
    let date = params
        .get("date")
        .cloned()
        .unwrap_or_else(|| chrono::Local::now().format("%Y-%m-%d").to_string());
    if mac.is_empty() {
        return Json(json!({"error": "mac required"}));
    }

    let tablets = state.config.get_tablets();
    let name = tablets.get(&mac).map(|t| t.name.clone()).unwrap_or_default();

    // kc3 自己的分钟判定（1 行 = 1 分钟）
    let windows: Vec<Value> = state
        .db
        .get_video_windows(&mac, &date)
        .into_iter()
        .map(|w| {
            let time = w
                .ts
                .split('T')
                .nth(1)
                .and_then(|s| s.get(..5))
                .unwrap_or("")
                .to_string();
            let app = if w.video_status == "ACTIVE" {
                w.activity_type.to_lowercase()
            } else {
                String::new()
            };
            let label = if app.is_empty() || app == "none" {
                String::new()
            } else {
                crate::detector::app_catalog::label_for(&app)
            };
            json!({
                "time": time,
                "status": w.video_status,
                "type": app,
                "label": label,
            })
        })
        .collect();

    let (active_min, video_min, game_min) = state.db.get_daily_active_minutes(&mac, &date);
    // 空档桥接阈值：前端按同一口径给 10 分钟格子补空洞，前后端数字才对得上
    let bridge = state
        .db
        .get_config("USAGE_BRIDGE_MIN")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(3)
        .clamp(0, 10);
    // 归因窗口：前端把「未识别」分钟归给前后唯一的 App，和 summary 的分游戏/视频口径一致
    let attr_window = state
        .db
        .get_config("USAGE_ATTR_WINDOW")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(2)
        .clamp(0, 5);

    // 分段明细：没有 DPI MySQL 之后不再有现成桶，直接给空数组，
    // 前端用 windows（每分钟 1 行）兜底拼 10 分钟段。
    let buckets: Vec<Value> = Vec::new();
    let dpi_ok = false;

    // 管控事件（封禁/解封/开关/大人模式/加减时间）
    let events: Vec<Value> = state
        .db
        .get_events(&mac, &date)
        .into_iter()
        .map(|(time, kind, detail)| json!({"time": time, "kind": kind, "detail": detail}))
        .collect();

    Json(json!({
        "mac": mac,
        "name": name,
        "date": date,
        "dpi": dpi_ok,
        "bridge": bridge,
        "attr_window": attr_window,
        "summary": {
            "active_min": active_min,
            "video_min": video_min,
            "game_min": game_min,
        },
        "windows": windows,
        "buckets": buckets,
        "events": events,
    }))
}

pub async fn get_video_windows(
    State(state): State<Arc<AppState>>,
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Json<Value> {
    let mac = params.get("mac").map(|s| s.as_str()).unwrap_or("");
    let date = params.get("date").map(|s| s.as_str()).unwrap_or("");
    if mac.is_empty() || date.is_empty() {
        return Json(json!({"error": "mac and date required"}));
    }
    let windows = state.db.get_video_windows(mac, date);
    Json(json!({"windows": windows}))
}

export interface Device {
  mac: string;
  name: string;
  ip: string;
  online: boolean;
  daily_active_min: number;
  daily_video_min: number;
  daily_game_min: number;
  limit_sec: number;
  usage_sec: number;
}

export interface VideoWindow {
  id: number;
  ts: string;
  date: string;
  mac: string;
  activity_type: string;
}

export interface UserData {
  devices: Device[];
  config: Record<string, string>;
  video_windows: VideoWindow[];
  /** 当前路由后端：ros / ikuai */
  backend?: string;
}

export interface ControlStatus {
  devices: ControlDevice[];
}

export interface ControlDevice {
  mac: string;
  name: string;
  ip: string;
  online: boolean;
  blocked: boolean;
  paused: boolean;
  switch_enabled: boolean | null;
  usage_sec: number;
  limit_sec: number;
}

export interface PointsBalance {
  user_id: number;
  username: string;
  display_name: string;
  balance: number;
}

export interface PointRequest {
  id: number;
  user_id: number;
  request_type: string;
  points: number;
  status: string;
  admin_note: string | null;
  created_at: string;
}

export interface PointTransaction {
  id: number;
  user_id: number;
  tx_type: string;
  points: number;
  balance_after: number;
  description: string;
  created_at: string;
}

export interface PointsConfig {
  tutoring: number;
  homework: number;
  other: number;
}

export interface User {
  id: number;
  username: string;
  display_name: string;
  role: string;
}

export interface GameIpEntry {
  addr: string;
  source: string;
  label: string | null;
  first_seen: string | null;
}

export interface GameIpListResponse {
  domains: string[];
  ips: GameIpEntry[];
  total: number;
}

export interface RecentMinute {
  time: string;
  status: string;
  type: string;
}

export interface RecentDeviceActivity {
  mac: string;
  name: string;
  minutes: RecentMinute[];
}

export interface OpResponse {
  ok: boolean;
  message: string;
}

// ============ 监控开关 ============

export interface MonitorApp {
  id: string;
  label: string;
  category: string; // video | game | other
  known: boolean;
  enabled: boolean;
  minutes: number;
  mb: number;
}

export interface MonitorAppsResponse {
  source: string; // 固定 "ikuai"（爱快 L7 应用统计）
  apps: MonitorApp[];
}

// ============ 活动日志 ============

export interface ActivityBucketApp {
  id: string;
  label: string;
  category: string;
  monitored: boolean;
  minutes: number;
  mb: number;
}

export interface ActivityBucket {
  start: string;
  end: string;
  minutes: number;
  mb: number;
  apps: ActivityBucketApp[];
}

export interface ActivityWindow {
  time: string;
  status: string;
  type: string;
  label: string;
}

export interface ActivityEvent {
  time: string;
  kind: string;
  detail: string;
}

export interface ActivityLog {
  mac: string;
  name: string;
  date: string;
  dpi: boolean;
  /** 空档桥接阈值（分钟）：前端按同一口径补 10 分钟格子里的短空洞 */
  bridge: number;
  /** 归因窗口（分钟）：未识别 App 的分钟归给前后唯一的 App */
  attr_window: number;
  summary: {
    active_min: number;
    video_min: number;
    game_min: number;
  };
  windows: ActivityWindow[];
  buckets: ActivityBucket[];
  events: ActivityEvent[];
}

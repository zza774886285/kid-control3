import { useState, useEffect, useCallback } from "react";
import type { UserData, RecentDeviceActivity } from "../types";
import { fetchData, fetchRecentActivity, kidAdjust, kidSetRemaining, pauseDevice, switchDevice } from "../api";
import RealTimeActivity from "./RealTimeActivity";
import SlideConfirm from "./SlideConfirm";
import { isHuawei } from "../utils/device";
import RollingNumber from "./RollingNumber";
import { toast } from "./Toast";
import { useTheme } from "../ThemeContext";


/** 用量环：lucian #099 的「第二圈叠走 + 超限带影端头」技法（单环版，SVG 描边） */
function UsageRing({ ratio, color, over, className }: { ratio: number; color: string; over: boolean; className?: string }) {
  const R = 33, C = 2 * Math.PI * R, SW = 8;
  const a = Math.max(0, Math.min(ratio, 1));
  const b = Math.max(0, Math.min(ratio - 1, 1));
  const ang = ratio * Math.PI * 2;
  const cx = 42 + Math.cos(ang - Math.PI / 2) * R;
  const cy = 42 + Math.sin(ang - Math.PI / 2) * R;
  return (
    <svg viewBox="0 0 84 84" className={className || "w-[76px] h-[76px] shrink-0"} aria-hidden="true">
      <circle cx="42" cy="42" r={R} fill="none" stroke="var(--ring-track, rgba(148,163,184,0.16))" strokeWidth={SW} />
      <circle
        cx="42" cy="42" r={R} fill="none" stroke={color} strokeWidth={SW} strokeLinecap="round"
        transform="rotate(-90 42 42)"
        strokeDasharray={`${(a * C).toFixed(2)} ${C.toFixed(2)}`}
        style={{ transition: "stroke-dasharray .9s cubic-bezier(.2,.8,.2,1)" }}
      />
      {b > 0 && (
        <circle
          cx="42" cy="42" r={R} fill="none" stroke={color} strokeWidth={SW} strokeLinecap="round"
          transform="rotate(-90 42 42)"
          strokeDasharray={`${(b * C).toFixed(2)} ${C.toFixed(2)}`}
          style={{ transition: "stroke-dasharray .9s cubic-bezier(.2,.8,.2,1)" }}
        />
      )}
      {over && <circle cx={cx} cy={cy} r={SW / 2} fill={color} style={{ filter: "drop-shadow(0 0 2.5px rgba(0,0,0,.55))" }} />}
    </svg>
  );
}

function MiniBar({
  value,
  max,
  color,
  flat,
}: {
  value: number;
  max: number;
  color: string;
  flat?: boolean;
}) {
  // max<=0 表示今天额度为 0（已用完），直接按 100% 画，避免 0/0 算出 NaN
  const pct = max <= 0 ? 100 : Math.min((value / max) * 100, 100);
  return (
    <div
      className="mini-bar h-1.5 rounded-full overflow-hidden"
      style={{ background: flat ? "var(--ring-track, #2a2a2a)" : "rgba(148,163,184,0.12)" }}
    >
      <div
        className="h-full rounded-full transition-all duration-700"
        style={{
          width: `${pct}%`,
          background: flat ? color : `linear-gradient(90deg, ${color}99, ${color})`,
          boxShadow: flat ? "none" : `0 0 12px ${color}66`,
        }}
      />
    </div>
  );
}

/** 华为绿色系 or iPad 紫色系（按 MAC 判定，见 utils/device.ts） */
function deviceColor(mac: string, name: string) {
  if (isHuawei(mac, name)) {
    return {
      c: "var(--hw)",
      g: "var(--hw-g)",
      b: "var(--hw-b)",
      ring: "var(--ring-hw)",
      slot: "var(--slot-hw)",
      icon: "📱",
      css: "hw",
    };
  }
  return {
    c: "var(--ip)",
    g: "var(--ip-g)",
    b: "var(--ip-b)",
    ring: "var(--ring-ip)",
    slot: "var(--slot-ip)",
    icon: "📺",
    css: "ip",
  };
}

export default function Dashboard() {
  const { theme } = useTheme();
  const minimal = theme === "minimal";
  const [data, setData] = useState<UserData | null>(null);
  const [recentActivity, setRecentActivity] = useState<RecentDeviceActivity[]>([]);
  const [loading, setLoading] = useState(true);
  const [remainingInputs, setRemainingInputs] = useState<Record<string, string>>({});
  const [focusMac, setFocusMac] = useState<string | null>(null);

  /** 统一的操作封装：成功/失败都弹 toast（之前失败只写 console，界面没反应） */
  const run = async (fn: () => Promise<unknown>, okMsg: string): Promise<boolean> => {
    let ok = false;
    try {
      await fn();
      toast(okMsg, "ok");
      ok = true;
    } catch (e) {
      console.error(e);
      toast("操作失败，请重试", "err");
    }
    setTimeout(load, 500);
    return ok;
  };

  // 主数据加载
  const load = useCallback(async () => {
    try {
      const d = await fetchData();
      setData(d);
    } catch (e) {
      console.error(e);
    } finally {
      setLoading(false);
    }
  }, []);

  // 最近20分钟活动数据（跟随主数据一起刷新）
  const loadRecent = useCallback(async () => {
    try {
      const r = await fetchRecentActivity();
      setRecentActivity(r);
    } catch {}
  }, []);

  useEffect(() => {
    loadRecent();
    const timer = setInterval(loadRecent, 30000);
    return () => clearInterval(timer);
  }, [loadRecent]);

  useEffect(() => {
    load();
    const timer = setInterval(load, 30000);
    return () => clearInterval(timer);
  }, [load]);

  if (loading && !data) {
    // #439 骨架屏：位置和真实卡片一致，先占位 + 微光
    return (
      <div className="space-y-6" aria-busy="true" aria-label="加载中">
        <div className="flex items-center justify-between">
          <div>
            <div className="sk h-6 w-32" />
            <div className="sk h-3 w-40 mt-2" />
          </div>
          <div className="sk h-3 w-24" />
        </div>
        <div className="glass rounded-2xl px-5 py-4">
          <div className="grid grid-cols-3">
            {[0, 1, 2].map((i) => (
              <div key={i} className={i ? "pl-4" : ""}>
                <div className="sk h-3 w-16" />
                <div className="sk h-6 w-12 mt-2" />
              </div>
            ))}
          </div>
          <div className="sk h-1.5 w-full mt-3 rounded-full" />
          <div className="sk h-3 w-40 mt-2" />
        </div>
        <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
          {[0, 1].map((i) => (
            <div key={i} className="glass rounded-2xl p-5" style={{ height: 341 }}>
              <div className="flex items-start justify-between">
                <div className="flex items-center gap-3">
                  <div className="sk w-10 h-10 rounded-xl" />
                  <div>
                    <div className="sk h-4 w-16" />
                    <div className="sk h-3 w-12 mt-2" />
                  </div>
                </div>
                <div className="sk w-[76px] h-[76px] rounded-full" />
              </div>
              <div className="sk h-2.5 w-full rounded-full mt-6" />
              <div className="sk h-8 w-40 mt-6" />
            </div>
          ))}
        </div>
        <div className="glass rounded-2xl p-5">
          <div className="sk h-4 w-24" />
          <div className="sk h-10 w-full mt-4" />
          <div className="sk h-10 w-full mt-3" />
        </div>
      </div>
    );
  }

  if (!data)
    return (
      <div className="text-center py-20" style={{ color: "var(--t3)" }}>
        加载失败
      </div>
    );

  const hasAnyActivity = recentActivity.some((r) =>
    (r.minutes || []).some((m) => m.status && m.status !== "NODATA"),
  );
  const now = new Date();
  const HHMM = `${String(now.getHours()).padStart(2, "0")}:${String(now.getMinutes()).padStart(2, "0")}`;

  // 设备固定排序：周楷依 → 周芓翕
  const ORDER = ["周楷依", "周芓翕"];
  const sortedDevices = [...data.devices].sort(
    (a, b) => ORDER.indexOf(a.name) - ORDER.indexOf(b.name)
  );

  return (
    <div className="space-y-6">
      {/* 顶部状态栏 */}
      <div className="flex items-center justify-between">
        <div>
          <h1 className="text-xl font-bold" style={{ color: "var(--t1)" }}>
            管控仪表盘
          </h1>
          <p className="text-sm mt-1" style={{ color: "var(--t3)" }}>
            {now.getFullYear()}年{now.getMonth() + 1}月{now.getDate()}日 ·{" "}
            {HHMM}
          </p>
        </div>
        <div className="flex items-center gap-2 text-xs" style={{ color: "var(--t3)" }}>
          <div
            className="w-1.5 h-1.5 rounded-full"
            style={{
              background: "var(--ok)",
              animation: "pulse-glow 2s ease-in-out infinite",
            }}
          />
          <span>系统运行中</span>
        </div>
      </div>

      {/* 顶部统计区：#426 三数字统计卡 + #472 分段用量条 */}
      {data.devices.length > 0 && (() => {
        const totalUsage = data.devices.reduce((s, d) => s + Math.round((d.usage_sec || 0) / 60), 0);
        const onlineCount = data.devices.filter((d) => d.online).length;
        const blockedCount = data.devices.filter(
          (d) => data?.config?.[`SWITCH_${d.mac.toUpperCase()}`] === "false",
        ).length;
        const totalLimit = Math.round(
          data.devices.reduce((s, d) => s + (Number.isFinite(d.limit_sec) ? d.limit_sec : 0), 0) / 60,
        );
        const videoMin = data.devices.reduce((s, d) => s + (d.daily_video_min || 0), 0);
        const gameMin = data.devices.reduce((s, d) => s + (d.daily_game_min || 0), 0);
        const otherMin = Math.max(0, totalUsage - videoMin - gameMin);
        const ratio = totalLimit > 0 ? Math.min(totalUsage / totalLimit, 1) : 0;
        const pct = totalLimit > 0 ? Math.round((totalUsage / totalLimit) * 100) : 0;
        const near = ratio >= 0.8;
        const segPct = (v: number) => (totalLimit > 0 ? `${Math.min((v / totalLimit) * 100, 100)}%` : "0%");

        return (
          <div className="glass rounded-2xl px-5 py-3">
            {/* 第一层：总用时（最突出） + 在线/状态（弱化为次要信息） */}
            <div className="flex items-baseline justify-between gap-4">
              <div className="flex items-baseline gap-1.5 min-w-0">
                <span className="text-[11px] mr-1" style={{ color: "var(--t3)" }}>今日总用时</span>
                <RollingNumber
                  className="text-[28px] font-bold font-mono leading-none tracking-tight whitespace-nowrap"
                  style={{ color: "var(--t1)" }}
                  value={`${totalUsage}`}
                />
                <span className="text-xs" style={{ color: "var(--t2)" }}>分钟</span>
              </div>
              <div className="flex items-center gap-3 text-xs whitespace-nowrap" style={{ color: "var(--t2)" }}>
                <span>在线设备 <span className="font-mono">{onlineCount}/{data.devices.length}</span></span>
                <span style={{ width: 1, height: 12, background: "var(--glass-b)" }} />
                <span style={blockedCount > 0 ? { color: "var(--err)" } : undefined}>
                  管控状态 <span className="font-medium">{blockedCount > 0 ? `${blockedCount} 台断网` : "正常"}</span>
                </span>
              </div>
            </div>

            {/* 第二层：进度条 + 分类明细放一起 */}
            <div className="flex items-center gap-3 mt-2">
              <div
                className="kpi-bar"
                role="img"
                aria-label={`今日已用 ${totalUsage} 分钟，限额 ${totalLimit} 分钟（${pct}%）；视频 ${videoMin}、游戏 ${gameMin}、其他 ${otherMin}`}
              >
                {minimal ? (
                  <i style={{ width: `${Math.round(ratio * 100)}%`, background: "var(--acc)" }} />
                ) : (
                  <>
                    <i style={{ width: segPct(videoMin), background: "var(--hw)" }} />
                    <i style={{ width: segPct(gameMin), background: "var(--purple)" }} />
                    <i style={{ width: segPct(otherMin), background: "var(--t3)" }} />
                  </>
                )}
              </div>
              <span className="text-[11px] whitespace-nowrap" style={{ color: "var(--t3)" }}>
                视频 {videoMin} · 游戏 {gameMin} · 其他 {otherMin}
              </span>
            </div>

            <div className="flex items-center justify-between mt-1.5 text-[11px]" style={{ color: "var(--t3)" }}>
              <span>限额 {totalLimit} 分钟</span>
              <span style={near ? { color: "var(--hw)" } : undefined}>{pct}%</span>
            </div>
          </div>
        );
      })()}

      {/* 设备卡片网格 */}
      <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
        {[...data.devices].sort((a, b) => {
          const ORDER = ["周楷依", "周芓翕"];
          const ai = ORDER.indexOf(a.name);
          const bi = ORDER.indexOf(b.name);
          if (ai !== -1 && bi !== -1) return ai - bi;
          return a.name.localeCompare(b.name, "zh");
        }).map((dev) => {
          const dc = deviceColor(dev.mac, dev.name);
          // limit_sec 为 0 是有效值（今天额度已用完），不能用 falsy 判断；
          // 只有接口真没返回数字时才显示 "--"，不用假额度掩盖后端问题
          const limitMin = Number.isFinite(dev.limit_sec)
            ? Math.round(dev.limit_sec / 60)
            : null;
          const usageMin = Math.round((dev.usage_sec || 0) / 60);
          const remainMin =
            limitMin === null ? null : Math.max(limitMin - usageMin, 0);
          const over = limitMin !== null && usageMin >= limitMin;
          const low = minimal && remainMin !== null && !over && remainMin <= 10;
          const isPaused = data?.config?.[`PAUSE_${dev.mac.toUpperCase()}`] === "true";
          const isBlocked = data?.config?.[`SWITCH_${dev.mac.toUpperCase()}`] === "false";

          const glowClass = isBlocked
            ? "glow-blocked"
            : over
              ? "glow-danger"
              : dev.online
                ? `glow-border glow-${dc.css} glow-ok`
                : "";
          const shimmerClass =
            dev.online && !over && !isBlocked ? `shimmer-${dc.css}` : "";

          // 状态徽标
          const statusBadge = isBlocked
            ? { text: "🚫 已禁止上网", color: "var(--err)", bg: "rgba(230,173,173,0.12)" }
            : isPaused
              ? { text: "👤 大人模式", color: "var(--hw)", bg: "rgba(210,174,110,0.12)" }
              : null;

          return (
            <div
              key={dev.mac}
              className={`dev-card relative rounded-2xl p-5 transition-all duration-300 overflow-hidden glass ${glowClass}`}
            >
              {/* 背景光晕 shimmer */}
              {shimmerClass && (
                <div
                  className={`absolute inset-0 rounded-2xl opacity-30 ${shimmerClass}`}
                  style={{ pointerEvents: "none" }}
                />
              )}

              <div className="relative z-10 flex h-full flex-col">
                {/* 设备头部 */}
                <div className="flex items-start justify-between mb-4">
                  <div className="flex items-center gap-3">
                    <div
                      className="w-10 h-10 rounded-xl flex items-center justify-center text-lg"
                      style={{
                        background: over ? "var(--err-g)" : `${dc.g}`,
                        border: `1px solid ${over ? "var(--err)" : dc.b}`,
                      }}
                    >
                      {dc.icon}
                    </div>
                    <div>
                      <div className="font-semibold" style={{ color: "var(--t1)" }}>
                        {dev.name}
                      </div>
                      <div
                        className="text-xs"
                        style={{
                          color: dev.online ? "var(--ok)" : "var(--t3)",
                        }}
                      >
                        {dev.online ? "● 在线" : "○ 离线"}
                      </div>
                    </div>
                  </div>

                  {/* 使用时间环形：环里只放数字，"剩余分钟"放环外 */}
                  <div className="flex flex-col items-center gap-1 shrink-0">
                    <div
                      className={`relative grid place-items-center ${
                        minimal ? "w-[68px] h-[68px]" : "w-[76px] h-[76px]"
                      }`}
                      style={{
                        filter: minimal
                          ? "none"
                          : over
                            ? "drop-shadow(0 0 10px rgba(230,173,173,0.35))"
                            : `drop-shadow(0 0 10px ${dc.g})`,
                      }}
                    >
                      <UsageRing
                        ratio={limitMin && limitMin > 0 ? usageMin / limitMin : 0}
                        color={over ? "var(--err)" : low ? "var(--warn)" : minimal ? "var(--acc)" : dc.ring}
                        over={over}
                        className={minimal ? "w-[68px] h-[68px] shrink-0" : undefined}
                      />
                      <RollingNumber
                        className={`absolute font-bold font-mono leading-none ${
                          minimal ? "text-[22px]" : "text-[26px]"
                        }`}
                        style={{ color: over ? "var(--err)" : low ? "var(--warn)" : "var(--t1)" }}
                        value={remainMin ?? "--"}
                      />
                    </div>
                    <div className="text-[12px] leading-none" style={{ color: "var(--t3)" }}>
                      剩余分钟
                    </div>
                  </div>
                </div>

                {/* 状态徽标（有就显示；下方操作区已贴底，徽标有无不影响对齐） */}
                {statusBadge && (
                  <div
                    className="inline-flex items-center gap-2 px-3 py-1 rounded-full text-xs font-medium mb-3"
                    style={{
                      color: statusBadge.color,
                      background: statusBadge.bg,
                      border: `1px solid ${statusBadge.color}33`,
                    }}
                  >
                    {statusBadge.text}
                  </div>
                )}

                {/* 进度条 */}
                <div className="mb-4">
                  <div
                    className="flex items-center justify-between text-xs mb-2"
                    style={{ color: "var(--t3)" }}
                  >
                    <span>已用 {usageMin}min</span>
                    <span>限额 {limitMin ?? "--"}min</span>
                  </div>
                  {limitMin !== null && (
                    <MiniBar
                      value={usageMin}
                      max={limitMin}
                      color={over ? "var(--err)" : minimal ? "var(--acc)" : dc.c}
                      flat={minimal}
                    />
                  )}
                </div>

                {/* 今日活动 */}
                {dev.daily_video_min > 0 && (
                  <div className="flex items-center gap-2 text-xs" style={{ color: "var(--t3)" }}>
                    <span>🎬</span>
                    <span>视频 {dev.daily_video_min}min</span>
                  </div>
                )}
                {dev.daily_game_min > 0 && (
                  <div className="flex items-center gap-2 text-xs" style={{ color: "var(--t3)" }}>
                    <span>🎮</span>
                    <span>游戏 {dev.daily_game_min}min</span>
                  </div>
                )}

                {/* ─── 操作按钮（贴底：两张卡的这一行 + 滑动确认行默认同高） ─── */}
                <div className="mt-auto flex flex-wrap gap-2 pt-3">
                  {minimal ? (
                    /* 极简主题：±30 合并成一个分段控件 */
                    <div className="seg" role="group" aria-label={`${dev.name} 加减时间`}>
                      <button
                        className="seg-btn"
                        aria-label={`${dev.name} 加 30 分钟`}
                        onClick={() => run(() => kidAdjust(dev.mac, 1800), `${dev.name} +30 分钟`)}
                      >
                        +30
                      </button>
                      <button
                        className="seg-btn"
                        aria-label={`${dev.name} 减 30 分钟`}
                        onClick={() => run(() => kidAdjust(dev.mac, -1800), `${dev.name} -30 分钟`)}
                      >
                        −30
                      </button>
                    </div>
                  ) : (
                    <>
                      <button
                        onClick={() => run(() => kidAdjust(dev.mac, 1800), `${dev.name} +30 分钟`)}
                        className="px-3 py-2 rounded-xl text-xs font-medium transition-all cursor-pointer"
                        style={{
                          background: "rgba(34,197,94,0.12)",
                          border: "1px solid rgba(34,197,94,0.3)",
                          color: "var(--ok)",
                        }}
                      >
                        +30min
                      </button>
                      <button
                        onClick={() => run(() => kidAdjust(dev.mac, -1800), `${dev.name} -30 分钟`)}
                        className="px-3 py-2 rounded-xl text-xs font-medium transition-all cursor-pointer"
                        style={{
                          background: "rgba(230,173,173,0.12)",
                          border: "1px solid rgba(230,173,173,0.3)",
                          color: "var(--err)",
                        }}
                      >
                        -30min
                      </button>
                    </>
                  )}
                  {/* #018 步进框：未聚焦时用逐位滚动的数字盖在上面，聚焦后直接输入 */}
                  <div className="relative w-16">
                    <input
                      type="number"
                      min={0}
                      step={1}
                      aria-label={`给 ${dev.name} 设定分钟数`}
                      placeholder="分钟"
                      value={remainingInputs[dev.mac] ?? ""}
                      onFocus={() => setFocusMac(dev.mac)}
                      onBlur={() => setFocusMac(null)}
                      onChange={(e) => setRemainingInputs((prev) => ({ ...prev, [dev.mac]: e.target.value }))}
                      className="roll-input w-full px-2 py-2 rounded-lg text-xs text-center outline-none transition-all"
                      style={{
                        background: "rgba(255,255,255,0.04)",
                        border: "1px solid rgba(255,255,255,0.1)",
                        color:
                          focusMac === dev.mac || !(remainingInputs[dev.mac] ?? "")
                            ? "var(--t1)"
                            : "transparent",
                        caretColor: "var(--t1)",
                      }}
                    />
                    {focusMac !== dev.mac && (remainingInputs[dev.mac] ?? "") !== "" && (
                      <span
                        className="absolute inset-0 flex items-center justify-center pointer-events-none text-xs font-mono"
                        style={{ color: "var(--t1)" }}
                      >
                        <RollingNumber value={remainingInputs[dev.mac]!} />
                      </span>
                    )}
                  </div>
                  <button
                    onClick={() => {
                      const raw = (remainingInputs[dev.mac] ?? "").trim();
                      if (raw === "") return;
                      const minutes = Number(raw);
                      if (!Number.isInteger(minutes) || minutes < 0) return;
                      run(() => kidSetRemaining(dev.mac, minutes), `${dev.name} 剩余时间设为 ${minutes} 分钟`);
                    }}
                    className="set-btn px-3 py-2 rounded-xl text-xs font-medium transition-all cursor-pointer"
                    style={{
                      background: "var(--acc-g2)",
                      border: "1px solid var(--acc-g)",
                      color: "var(--acc)",
                    }}
                  >
                    设定
                  </button>
                  {minimal ? (
                    /* 极简主题：大人模式改成状态胶囊开关（role=switch） */
                    <button
                      role="switch"
                      aria-checked={data?.config?.[`PAUSE_${dev.mac.toUpperCase()}`] === "true"}
                      aria-label={`${dev.name} 大人模式`}
                      onClick={() => {
                        const paused = data?.config?.[`PAUSE_${dev.mac.toUpperCase()}`] === "true";
                        run(() => pauseDevice(dev.mac, !paused), paused ? `${dev.name} 恢复管控` : `${dev.name} 进入大人模式`);
                      }}
                      className="cap-sw cursor-pointer"
                    >
                      <span className="cap-sw-dot" aria-hidden="true" />
                      {data?.config?.[`PAUSE_${dev.mac.toUpperCase()}`] === "true" ? "恢复管控" : "大人模式"}
                    </button>
                  ) : (
                    <button
                      onClick={() => {
                        const paused = data?.config?.[`PAUSE_${dev.mac.toUpperCase()}`] === "true";
                        run(() => pauseDevice(dev.mac, !paused), paused ? `${dev.name} 恢复管控` : `${dev.name} 进入大人模式`);
                      }}
                      className="px-3 py-2 rounded-xl text-xs font-medium transition-all cursor-pointer"
                      style={{
                        background: "rgba(210,174,110,0.12)",
                        border: "1px solid rgba(210,174,110,0.3)",
                        color: "var(--hw)",
                      }}
                    >
                      {data?.config?.[`PAUSE_${dev.mac.toUpperCase()}`] === "true" ? "恢复管控" : "大人模式"}
                    </button>
                  )}
                  {data?.config?.[`SWITCH_${dev.mac.toUpperCase()}`] !== "false" ? (
                    <SlideConfirm
                      label="滑动禁止上网"
                      onConfirm={async () => {
                        const ok = await run(() => switchDevice(dev.mac, false), `${dev.name} 已禁止上网`);
                        if (!ok) throw new Error("switch failed");
                      }}
                    />
                  ) : (
                    <button
                      onClick={() => run(() => switchDevice(dev.mac, true), `${dev.name} 已恢复上网`)}
                      className="px-3 py-2 rounded-xl text-xs font-medium transition-all cursor-pointer"
                      style={{
                        background: "rgba(34,197,94,0.12)",
                        border: "1px solid rgba(34,197,94,0.3)",
                        color: "var(--ok)",
                      }}
                    >
                      恢复上网
                    </button>
                  )}
                </div>
              </div>
            </div>
          );
        })}
      </div>

      {/* 实时活动卡片 */}
      <RealTimeActivity
        windows={data.video_windows}
        devices={data.devices.map((d) => ({
          mac: d.mac,
          name: d.name,
          online: d.online,
        }))}
      />

      {/* 最近20分钟活动 */}
      <div className="rounded-2xl p-5 glass">
        <div className="flex items-center justify-between mb-3">
          <h3
            className="text-[15px] font-semibold tracking-wide uppercase"
            style={{ color: "var(--t1)" }}
          >
            最近20分钟活动
          </h3>
          <div className="flex items-center gap-3 text-[11px]" style={{ color: "var(--t3)" }}>
            <span className="inline-flex items-center gap-1.5">
              <i
                className="w-2.5 h-2.5 rounded-[3px] inline-block"
                style={{ background: "linear-gradient(90deg, var(--slot-hw), var(--slot-ip))" }}
              />
              活跃
            </span>
            <span className="inline-flex items-center gap-1.5">
              <i className="w-2.5 h-2.5 rounded-[3px] inline-block" style={{ background: "var(--slot-idle)" }} />
              空闲
            </span>
          </div>
        </div>
        {!hasAnyActivity ? (
          <div className="text-xs py-5 text-center" style={{ color: "var(--t3)" }}>
            暂无活动记录
          </div>
        ) : (
        <div className="space-y-4">
          {sortedDevices.map((dev) => {
            const dc = deviceColor(dev.mac, dev.name);
            const devActivity = recentActivity.find((r) => r.mac === dev.mac);
            const minutes = devActivity?.minutes || [];

            // 生成20个时间槽（当前分钟往前推19分钟），每个带结束时间用于 hover 提示
            const slots: { time: string; endTime: string; status: string; type: string }[] = [];
            for (let i = 19; i >= 0; i--) {
              const d = new Date(now.getTime() - i * 60000);
              const time = `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
              const e = new Date(d.getTime() + 60000);
              const endTime = `${String(e.getHours()).padStart(2, "0")}:${String(e.getMinutes()).padStart(2, "0")}`;
              const found = minutes.find((m) => m.time === time);
              slots.push({ ...(found || { time, status: "NODATA", type: "none" }), time, endTime });
            }

            const activeCount = slots.filter((s) => s.status === "ACTIVE").length;

            return (
              <div key={dev.mac}>
                <div className="flex items-center gap-2 mb-2">
                  <span className="text-sm">{dc.icon}</span>
                  <span className="text-sm font-medium" style={{ color: "var(--t1)" }}>
                    {dev.name}
                  </span>
                  <span className="text-xs font-mono" style={{ color: "var(--t3)" }}>
                    {activeCount}/20min 活跃
                  </span>
                </div>
                {/* 时间轴 */}
                <div>
                  <div className="flex gap-1">
                    {slots.map((slot, i) => {
                      const isActive = slot.status === "ACTIVE";
                      const isNoData = slot.status === "NODATA";
                      const bg = isActive
                        ? dc.slot
                        : isNoData
                          ? "rgba(255,255,255,0.04)"
                          : "var(--slot-idle)";
                      const stateText =
                        slot.status === "ACTIVE"
                          ? "活跃"
                          : slot.status === "IDLE"
                            ? "空闲"
                            : slot.status === "BLOCKED"
                              ? "已限制"
                              : "无数据";
                      return (
                        <div
                          key={i}
                          className="flex-1 h-5 rounded-md transition-all duration-300"
                          style={{
                            background: bg,
                            border: isActive
                              ? `1px solid ${dc.slot}`
                              : "1px solid rgba(255,255,255,0.04)",
                          }}
                          title={`${slot.time}–${slot.endTime} ${stateText}`}
                        />
                      );
                    })}
                  </div>
                  <div
                    className="flex justify-between mt-1.5 text-[11px] font-mono"
                    style={{ color: "var(--t3)" }}
                  >
                    <span>-20m</span>
                    <span>-10m</span>
                    <span>now</span>
                  </div>
                </div>
              </div>
            );
          })}
        </div>
        )}
      </div>
    </div>
  );
}

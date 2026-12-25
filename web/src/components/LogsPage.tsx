import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { ActivityLog, Device } from "../types";
import { fetchActivityLog, fetchData } from "../api";

const CATEGORY_COLOR: Record<string, string> = {
  video: "var(--hw)",
  game: "var(--purple)",
  other: "rgba(148,163,184,0.55)",
};

const EVENT_META: Record<string, { icon: string; text: string; color: string }> = {
  block: { icon: "🚫", text: "断网", color: "var(--err)" },
  release: { icon: "✅", text: "恢复上网", color: "var(--ok)" },
  switch_off: { icon: "⛔", text: "手动断网", color: "var(--err)" },
  switch_on: { icon: "🔓", text: "手动恢复", color: "var(--ok)" },
  pause: { icon: "👤", text: "大人模式", color: "var(--hw)" },
  unpause: { icon: "👤", text: "关闭大人模式", color: "var(--t3)" },
  adjust: { icon: "⏱️", text: "调整时间", color: "var(--ip)" },
};

/** 小流量按 KB 显示，避免一片 0 MB */
function fmtMb(mb: number) {
  if (!mb || mb <= 0) return "0 MB";
  if (mb < 1) return `${Math.max(1, Math.round(mb * 1024))} KB`;
  return `${mb} MB`;
}

function today() {
  const d = new Date();
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

/** 10 分钟分桶的下标：00:00 → 0，23:50 → 143 */
function slotIndex(hhmm: string) {
  const [h, m] = hhmm.split(":").map((v) => parseInt(v, 10));
  if (Number.isNaN(h) || Number.isNaN(m)) return -1;
  return Math.floor((h * 60 + m) / 10);
}

export default function LogsPage() {
  const [devices, setDevices] = useState<Device[]>([]);
  const [mac, setMac] = useState("");
  const [pill, setPill] = useState<{ x: number; w: number } | null>(null);
  const pillWrap = useRef<HTMLDivElement>(null);
  const pillBtns = useRef<Record<string, HTMLButtonElement | null>>({});
  const [date, setDate] = useState(today());
  const [log, setLog] = useState<ActivityLog | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    fetchData()
      .then((d) => {
        const list = [...(d.devices || [])].sort((a, b) =>
          a.name.localeCompare(b.name, "zh")
        );
        setDevices(list);
        if (list.length > 0) setMac((prev) => prev || list[0].mac);
      })
      .catch((e) => console.error(e));
  }, []);

  const load = useCallback(async () => {
    if (!mac) return;
    setLoading(true);
    setError("");
    try {
      const res = await fetchActivityLog(mac, date);
      if ((res as unknown as { error?: string }).error) {
        setError((res as unknown as { error: string }).error);
      } else {
        setLog(res);
      }
    } catch (e) {
      console.error(e);
      setError("日志加载失败");
    } finally {
      setLoading(false);
    }
  }, [mac, date]);

  useEffect(() => {
    load();
    const isToday = date === today();
    if (!isToday) return;
    const timer = setInterval(load, 60000);
    return () => clearInterval(timer);
  }, [load, date]);

  /** DPI 不可用时的兜底：用 kc3 自己的分钟判定拼出 10 分钟段 */
  const windowBuckets = useMemo(() => {
    // 每格：slot → (分钟内序号 → App)。先按分钟收集，再按 bridge 阈值补短空洞，
    // 这样格子的分钟数和上面 summary 的用量口径一致（用户要求 8/10 显示 10/10）。
    const bridge = Math.max(0, Math.min(10, log?.bridge ?? 3));
    const perSlot = new Map<number, Map<number, string>>();
    for (const w of log?.windows || []) {
      if (w.status !== "ACTIVE") continue;
      const idx = slotIndex(w.time);
      if (idx < 0) continue;
      const [h, m] = w.time.split(":").map((v) => parseInt(v, 10));
      const minute = h * 60 + m;
      const key = !w.type || w.type === "none" ? "__unidentified" : w.type;
      const mins = perSlot.get(idx) || new Map<number, string>();
      mins.set(minute, key);
      perSlot.set(idx, mins);
    }
    const slots = new Map<number, Map<string, number>>();
    const attr = Math.max(0, Math.min(5, log?.attr_window ?? 2));
    for (const [idx, mins] of perSlot) {
      if (bridge > 0) {
        const keys = [...mins.keys()].sort((a, b) => a - b);
        for (let i = 0; i < keys.length - 1; i++) {
          const gap = keys[i + 1] - keys[i] - 1;
          if (gap > 0 && gap <= bridge) {
            const kind = mins.get(keys[i])!;
            for (let m = keys[i] + 1; m < keys[i + 1]; m++) mins.set(m, kind);
          }
        }
      }
      // 归因：未识别 App 的分钟，前后 attr 分钟内只出现一种具体 App 就归给它
      // （挂机时游戏只剩心跳小包，爱快认不出包名，这步把游戏分钟数补回来）
      if (attr > 0) {
        const snapshot = new Map(mins);
        for (const [m, key] of snapshot) {
          if (key !== "__unidentified") continue;
          const ids = new Set<string>();
          for (let d = 1; d <= attr; d++) {
            for (const probe of [m - d, m + d]) {
              const k = snapshot.get(probe);
              if (k && k !== "__unidentified") ids.add(k);
            }
          }
          if (ids.size === 1) mins.set(m, [...ids][0]);
        }
      }
      const apps = new Map<string, number>();
      for (const kind of mins.values()) apps.set(kind, (apps.get(kind) || 0) + 1);
      slots.set(idx, apps);
    }
    return [...slots.entries()]
      .sort((a, b) => a[0] - b[0])
      .map(([idx, apps]) => {
        const list = [...apps.entries()]
          .sort((a, b) => b[1] - a[1])
          .map(([id, minutes]) => ({
            id,
            label: id === "__unidentified" ? "在用·未识别 App" : (log?.windows.find((w) => w.type === id)?.label) || id,
            category: id === "__unidentified" ? "other" : id.startsWith("game") ? "game" : "video",
            monitored: true,
            minutes,
            mb: 0,
          }));
        const pad = (n: number) => String(n).padStart(2, "0");
        return {
          start: `${pad(Math.floor((idx * 10) / 60))}:${pad((idx * 10) % 60)}`,
          end: `${pad(Math.floor(((idx + 1) * 10) / 60) % 24)}:${pad(((idx + 1) * 10) % 60)}`,
          minutes: list.reduce((s, a) => s + a.minutes, 0),
          mb: 0,
          apps: list,
        };
      });
  }, [log]);

  const usingDpi = (log?.buckets?.length || 0) > 0;
  const bucketSource = usingDpi ? log!.buckets : windowBuckets;
  const activeBuckets = bucketSource.filter((b) => b.minutes > 0);

  const bucketBySlot = useMemo(() => {
    const map = new Map<number, ActivityLog["buckets"][number]>();
    for (const b of bucketSource) {
      const idx = slotIndex(b.start);
      if (idx >= 0) map.set(idx, b);
    }
    return map;
  }, [bucketSource]);

  /** 每个 10 分钟格子的主类别：优先监控类（视频/游戏），否则算「其它流量」 */
  useLayoutEffect(() => {
    const el = pillBtns.current[mac];
    const wrap = pillWrap.current;
    if (!el || !wrap) return;
    const r = el.getBoundingClientRect();
    const wr = wrap.getBoundingClientRect();
    setPill({ x: r.left - wr.left, w: r.width });
  }, [mac, devices]);

  const slotColor = (idx: number) => {
    const b = bucketBySlot.get(idx);
    if (!b || b.minutes === 0) return "rgba(255,255,255,0.04)";
    const minutes = { video: 0, game: 0, other: 0 } as Record<string, number>;
    for (const a of b.apps) {
      const cat = a.category === "video" || a.category === "game" ? a.category : "other";
      minutes[cat] += a.minutes;
    }
    if (minutes.game > 0 && minutes.game >= minutes.video) return CATEGORY_COLOR.game;
    if (minutes.video > 0) return CATEGORY_COLOR.video;
    return CATEGORY_COLOR.other;
  };

  const events = log?.events || [];

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-xl font-bold" style={{ color: "var(--t1)" }}>活动日志</h1>
          <p className="text-xs mt-1" style={{ color: "var(--t3)" }}>
            每 10 分钟一段，看这台设备在干什么；下面还有管控事件记录
          </p>
        </div>
        <div className="flex items-center gap-2">
          <input
            aria-label="选择日期"
            type="date"
            value={date}
            max={today()}
            onChange={(e) => setDate(e.target.value)}
            className="rounded-xl px-3 py-2 text-sm outline-none"
            style={{ background: "rgba(255,255,255,0.06)", border: "1px solid rgba(255,255,255,0.08)", color: "var(--t1)" }}
          />
          <button
            onClick={load}
            className="px-3 py-2 rounded-xl text-xs cursor-pointer"
            style={{ background: "var(--acc-g2)", border: "1px solid var(--acc-g)", color: "var(--acc)" }}
          >
            刷新
          </button>
        </div>
      </div>

      {/* 设备切换（#039 滑动胶囊） */}
      <div ref={pillWrap} className="relative flex flex-wrap gap-2">
        {pill && (
          <span
            className="sliding-pill"
            aria-hidden="true"
            style={{ width: pill.w, transform: `translateX(${pill.x}px)` }}
          />
        )}
        {devices.map((d) => {
          const active = d.mac === mac;
          return (
            <button
              key={d.mac}
              ref={(el) => {
                pillBtns.current[d.mac] = el;
              }}
              onClick={() => setMac(d.mac)}
              className="relative z-[1] px-4 py-2 rounded-full text-sm cursor-pointer transition-colors"
              style={{
                background: "transparent",
                border: `1px solid ${active ? "transparent" : "rgba(255,255,255,0.06)"}`,
                color: active ? "var(--acc)" : "var(--t3)",
              }}
            >
              {d.name}
            </button>
          );
        })}
      </div>

      {error && (
        <div className="rounded-xl px-4 py-3 text-sm" style={{ background: "rgba(230,173,173,0.1)", color: "var(--err)" }}>
          {error}
        </div>
      )}

      {/* 汇总 */}
      <div className="grid grid-cols-3 gap-3">
        {[
          { label: "计入时长", value: log?.summary.active_min ?? 0, unit: "分钟", color: "var(--t1)" },
          { label: "视频", value: log?.summary.video_min ?? 0, unit: "分钟", color: CATEGORY_COLOR.video },
          { label: "游戏", value: log?.summary.game_min ?? 0, unit: "分钟", color: CATEGORY_COLOR.game },
        ].map((s) => (
          <div key={s.label} className="rounded-2xl glass px-4 py-3">
            <div className="text-xs" style={{ color: "var(--t3)" }}>{s.label}</div>
            <div className="text-2xl font-bold font-mono" style={{ color: s.color }}>
              {s.value}
              <span className="text-xs font-normal ml-1" style={{ color: "var(--t3)" }}>{s.unit}</span>
            </div>
          </div>
        ))}
      </div>

      {/* 全天时间条 */}
      <div className="rounded-2xl glass p-5">
        <div className="flex items-center justify-between mb-3">
          <h3 className="text-[15px] font-semibold" style={{ color: "var(--t1)" }}>全天分布（00:00 – 24:00）</h3>
          <div className="flex items-center gap-3 text-[11px]" style={{ color: "var(--t3)" }}>
            <span><span style={{ color: CATEGORY_COLOR.video }}>■</span> 视频</span>
            <span><span style={{ color: CATEGORY_COLOR.game }}>■</span> 游戏</span>
            <span><span style={{ color: CATEGORY_COLOR.other }}>■</span> 其它流量</span>
          </div>
        </div>
        <div className="flex gap-[2px] items-end">
          {Array.from({ length: 144 }).map((_, i) => {
            const b = bucketBySlot.get(i);
            const title = b
              ? `${b.start}-${b.end} ${b.minutes} 分钟 / ${fmtMb(b.mb)}｜${(b.apps || [])
                  .slice(0, 3)
                  .map((a) => `${a.label}${a.monitored ? "" : "(未监控)"} ${a.minutes}分`)
                  .join("，")}`
              : `${String(Math.floor((i * 10) / 60)).padStart(2, "0")}:${String((i * 10) % 60).padStart(2, "0")} 无流量`;
            const mins = b?.minutes ?? 0;
            // #151 热力图：统一格子高度，用明度档位表示强度
            const lvl = mins === 0 ? 1 : mins <= 2 ? 0.45 : mins <= 6 ? 0.72 : 1;
            return (
              <div
                key={i}
                title={title}
                className="flex-1 rounded-[3px] transition-all duration-200 hover:brightness-125"
                style={{
                  height: 26,
                  background: mins === 0 ? "rgba(148,163,184,0.14)" : slotColor(i),
                  opacity: mins === 0 ? 1 : lvl,
                  border: i % 6 === 0 ? "1px solid rgba(255,255,255,0.08)" : "none",
                }}
              />
            );
          })}
        </div>
        <div className="flex justify-between mt-1 text-[11px] font-mono" style={{ color: "var(--t3)" }}>
          {["00", "04", "08", "12", "16", "20", "24"].map((h) => <span key={h}>{h}:00</span>)}
        </div>
        {log && !log.dpi && (
          <p className="text-xs mt-3 leading-relaxed" style={{ color: "var(--t2)" }}>
            分段明细来自 kc3 的分钟判定（爱快 L7 只提供当天累计，没有字节细分）：一段的分钟数 = 该 10 分钟内判定为在用的分钟数，不等于钟表走过的 10 分钟。
          </p>
        )}
      </div>

      {/* 逐段明细 */}
      <div className="rounded-2xl glass p-5">
        <div className="flex items-center justify-between mb-3">
          <h3 className="text-[15px] font-semibold" style={{ color: "var(--t1)" }}>
            分段明细{activeBuckets.length > 0 ? `（${activeBuckets.length} 段有流量）` : ""}
            {!usingDpi && activeBuckets.length > 0 && (
              <span className="ml-2 text-[11px] font-normal" style={{ color: "var(--t3)" }}>来自 kc3 分钟判定</span>
            )}
          </h3>
          {loading && <span className="text-xs" style={{ color: "var(--t3)" }}>加载中...</span>}
        </div>
        {activeBuckets.length === 0 ? (
          <div className="text-sm text-center py-6" style={{ color: "var(--t3)" }}>
            {loading ? "加载中..." : "这一天没有记录到流量"}
          </div>
        ) : (
          <div className="space-y-2">
            {activeBuckets.map((b) => (
              <div
                key={b.start}
                className="rounded-xl px-3 py-2"
                style={{ background: "rgba(255,255,255,0.03)", border: "1px solid rgba(255,255,255,0.06)" }}
              >
                <div className="flex items-baseline gap-3">
                  <span className="text-xs font-mono tabular-nums shrink-0 w-[96px]" style={{ color: "var(--t3)" }}>{b.start}–{b.end}</span>
                  <span className="text-base font-semibold font-mono tabular-nums leading-none" style={{ color: "var(--t1)" }}>
                    {b.minutes}
                    <span className="text-[11px] font-normal ml-1" style={{ color: "var(--t3)" }}>分钟</span>
                  </span>
                  {b.mb > 0 && (
                    <span className="text-[11px] font-mono tabular-nums ml-auto" style={{ color: "var(--t3)" }}>{fmtMb(b.mb)}</span>
                  )}
                </div>
                <div className="flex flex-wrap gap-2 mt-2">
                  {(b.apps || []).map((a) => {
                    const color = CATEGORY_COLOR[a.category] || CATEGORY_COLOR.other;
                    return (
                      <span
                        key={a.id}
                        className="text-xs px-2 py-1 rounded-full"
                        title={`${a.id}｜${a.minutes} 分钟 / ${a.mb} MB`}
                        style={{
                          color: a.monitored ? color : "var(--t2)",
                          background: a.monitored ? `${color}22` : "rgba(255,255,255,0.04)",
                          border: `1px solid ${a.monitored ? `${color}55` : "rgba(255,255,255,0.07)"}`,
                          opacity: a.monitored ? 1 : 0.85,
                        }}
                      >
                        {a.label} <span className="font-mono tabular-nums">{a.minutes}</span>分
                      </span>
                    );
                  })}
                </div>
              </div>
            ))}
          </div>
        )}
      </div>

      {/* 事件 */}
      <div className="rounded-2xl glass p-5">
        <h3 className="text-[15px] font-semibold mb-3" style={{ color: "var(--t1)" }}>
          管控事件{events.length > 0 ? `（${events.length} 条）` : ""}
        </h3>
        {events.length === 0 ? (
          <div className="text-sm text-center py-6" style={{ color: "var(--t3)" }}>
            这一天没有断网/恢复/调时间等操作
          </div>
        ) : (
          <div className="space-y-2">
            {events.map((e, i) => {
              const meta = EVENT_META[e.kind] || { icon: "•", text: e.kind, color: "var(--t3)" };
              return (
                <div key={`${e.time}-${i}`} className="flex items-start gap-2 text-xs">
                  <span className="font-mono shrink-0" style={{ color: "var(--t3)" }}>{e.time.slice(0, 5)}</span>
                  <span className="shrink-0">{meta.icon}</span>
                  <span className="shrink-0" style={{ color: meta.color }}>{meta.text}</span>
                  <span className="min-w-0" style={{ color: "var(--t2)" }}>{e.detail}</span>
                </div>
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
}
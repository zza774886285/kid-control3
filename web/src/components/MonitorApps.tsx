import { useCallback, useEffect, useState } from "react";
import type { MonitorApp } from "../types";
import { fetchMonitorApps, toggleMonitorApp } from "../api";

const GROUPS: { key: string; title: string; hint: string }[] = [
  { key: "video", title: "视频 / 短剧", hint: "计入视频分钟，也计入总时长" },
  { key: "game", title: "游戏", hint: "计入游戏分钟，也计入总时长" },
  { key: "other", title: "其他应用", hint: "只计入总时长，不分类" },
];

function AppRow({
  app,
  busy,
  onToggle,
}: {
  app: MonitorApp;
  busy: boolean;
  onToggle: (app: MonitorApp) => void;
}) {
  return (
    <div
      className="flex items-center justify-between gap-3 px-3 py-2 rounded-xl"
      style={{ background: "rgba(255,255,255,0.03)", border: "1px solid rgba(255,255,255,0.06)" }}
    >
      <div className="min-w-0">
        <div className="flex items-center gap-2">
          <span className="text-sm" style={{ color: "var(--t1)" }}>{app.label}</span>
          {app.label !== app.id && (
            <span className="text-[10px] font-mono" style={{ color: "var(--t3)" }}>{app.id}</span>
          )}
        </div>
        <div className="text-[11px] mt-0.5" style={{ color: "var(--t3)" }}>
          今日 {app.minutes} 分钟 · {app.mb} MB
        </div>
      </div>
      <button
        onClick={() => onToggle(app)}
        disabled={busy}
        className="shrink-0 px-3 py-1 rounded-full text-xs font-medium cursor-pointer transition-all disabled:opacity-40"
        style={
          app.enabled
            ? { background: "rgba(34,197,94,0.15)", border: "1px solid rgba(34,197,94,0.35)", color: "#22c55e" }
            : { background: "rgba(255,255,255,0.04)", border: "1px solid rgba(255,255,255,0.1)", color: "var(--t3)" }
        }
      >
        {app.enabled ? "监控中" : "已关闭"}
      </button>
    </div>
  );
}

export default function MonitorApps() {
  const [apps, setApps] = useState<MonitorApp[]>([]);
  const [dpi, setDpi] = useState(false);
  const [loading, setLoading] = useState(true);
  const [busyId, setBusyId] = useState("");
  const [msg, setMsg] = useState("");

  // 目录内/已启用的进主列表；今天新发现、还没打开监控的收进「其它 App」
  const extras = apps.filter((a) => !a.known && !a.enabled);

  const load = useCallback(async () => {
    try {
      const res = await fetchMonitorApps();
      setApps(res.apps);
      setDpi(res.dpi);
    } catch (e) {
      console.error("加载监控清单失败:", e);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    load();
  }, [load]);

  function flash(text: string) {
    setMsg(text);
    setTimeout(() => setMsg(""), 2500);
  }

  async function handleToggle(app: MonitorApp) {
    const next = !app.enabled;
    setBusyId(app.id);
    setApps((prev) => prev.map((a) => (a.id === app.id ? { ...a, enabled: next } : a)));
    try {
      const res = await toggleMonitorApp(app.id, next, app.category);
      if (!res?.ok) {
        setApps((prev) => prev.map((a) => (a.id === app.id ? { ...a, enabled: app.enabled } : a)));
        flash(res?.error || "保存失败");
      } else {
        flash(`${app.label} ${next ? "开始监控" : "已关闭监控"} · 最多 30 秒生效`);
      }
    } catch {
      setApps((prev) => prev.map((a) => (a.id === app.id ? { ...a, enabled: app.enabled } : a)));
      flash("保存失败");
    } finally {
      setBusyId("");
    }
  }

  return (
    <div className="rounded-2xl glass p-5">
      <div className="flex items-center justify-between mb-1">
        <h3 className="font-semibold" style={{ color: "var(--t1)" }}>🎬 监控内容</h3>
        <span className="text-xs" style={{ color: dpi ? "var(--ok)" : "#f59e0b" }}>
          {dpi ? "DPI 已连接" : loading ? "加载中" : "DPI 未连接（只显示配置）"}
        </span>
      </div>
      <p className="text-xs mb-3" style={{ color: "var(--t3)" }}>
        关掉的 App 不计入时长、也不进时间线。改完最多 30 秒生效，当天已记的分钟数会按新口径重算。
      </p>
      {msg && (
        <div className="text-xs mb-2 px-3 py-1.5 rounded-lg" style={{ background: "rgba(59,130,246,0.12)", color: "#93c5fd" }}>
          {msg}
        </div>
      )}

      {loading ? (
        <div className="text-sm py-4 text-center" style={{ color: "var(--t3)" }}>加载中...</div>
      ) : (
        <div className="space-y-4">
          {GROUPS.map((g) => {
            const list = apps.filter((a) => a.category === g.key && (a.known || a.enabled));
            if (list.length === 0) return null;
            return (
              <div key={g.key}>
                <div className="flex items-baseline gap-2 mb-1.5">
                  <span className="text-xs font-medium" style={{ color: "var(--t2)" }}>{g.title}</span>
                  <span className="text-[10px]" style={{ color: "var(--t3)" }}>{g.hint}</span>
                </div>
                <div className="space-y-1.5">
                  {list.map((a) => (
                    <AppRow key={a.id} app={a} busy={busyId === a.id} onToggle={handleToggle} />
                  ))}
                </div>
              </div>
            );
          })}

          {extras.length > 0 && (
            <details className="pt-1">
              <summary className="text-xs cursor-pointer" style={{ color: "var(--t3)" }}>
                今天发现的其它 App（{extras.length} 个，点开可加入监控）
              </summary>
              <div className="space-y-1.5 mt-2">
                {extras.map((a) => (
                  <AppRow key={a.id} app={a} busy={busyId === a.id} onToggle={handleToggle} />
                ))}
              </div>
            </details>
          )}
        </div>
      )}
    </div>
  );
}
import HoldButton from "./HoldButton";
import { toast } from "./Toast";
import { useEffect, useMemo, useState } from "react";
import { fetchSettings, postSettings, setVacation, fetchGameIps, addGameIp, removeGameIp, addGameDomain, removeGameDomain } from "../api";
import type { GameIpEntry } from "../types";
import MonitorApps from "./MonitorApps";

interface TabletInfo {
  name: string;
  mac: string;
  ip: string;
  ipv6_comment: string;
  /** 每天到此时间自动断网（HH:MM），空字符串=关闭 */
  curfew: string;
}

const glassInput =
  "w-full rounded-xl px-3 py-2 text-sm outline-none transition-all duration-200";

function GroupHeader({ n, title, desc }: { n: string; title: string; desc: string }) {
  return (
    <div className="flex items-center gap-3">
      <span
        className="w-5 h-5 rounded-md flex items-center justify-center text-[12px] font-bold shrink-0 font-mono"
        style={{ background: "var(--acc-g2)", color: "var(--acc)", border: "1px solid var(--acc-g)" }}
      >
        {n}
      </span>
      <span className="text-[13px] font-semibold shrink-0" style={{ color: "var(--t1)" }}>{title}</span>
      <span className="text-[12px] truncate" style={{ color: "var(--t3)" }}>{desc}</span>
      <span className="flex-1 h-px" style={{ background: "var(--border)" }} />
    </div>
  );
}

function GameIpManager() {
  const [domains, setDomains] = useState<string[]>([]);
  const [ips, setIps] = useState<GameIpEntry[]>([]);
  const [newIp, setNewIp] = useState("");
  const [newLabel, setNewLabel] = useState("");
  const [newDomain, setNewDomain] = useState("");
  const [msg, setMsg] = useState("");
  const [autoExpanded, setAutoExpanded] = useState(false);
  const [ipQuery, setIpQuery] = useState("");

  async function reload() {
    try {
      const data = await fetchGameIps();
      setDomains(data.domains);
      setIps(data.ips);
    } catch (e) {
      console.error("加载游戏IP表失败:", e);
    }
  }
  useEffect(() => { reload(); }, []);

  function flash(text: string) {
    setMsg(text);
    setTimeout(() => setMsg(""), 2000);
  }

  async function handleAddIp() {
    if (!newIp.trim()) return;
    const res = await addGameIp(newIp.trim(), newLabel.trim() || undefined);
    flash(res.message);
    if (res.ok) { setNewIp(""); setNewLabel(""); reload(); }
  }

  async function handleRemoveIp(addr: string) {
    const res = await removeGameIp(addr);
    flash(res.message);
    if (res.ok) reload();
  }

  async function handleAddDomain() {
    if (!newDomain.trim()) return;
    const res = await addGameDomain(newDomain.trim());
    flash(res.message);
    if (res.ok) { setNewDomain(""); reload(); }
  }

  async function handleRemoveDomain(domain: string) {
    const res = await removeGameDomain(domain);
    flash(res.message);
    if (res.ok) reload();
  }

  const manualIps = ips.filter(i => i.source === "manual");
  const autoIps = ips.filter(i => i.source === "auto");

  // 自动发现的 IP 常有两三千条，默认只显示前一小段，配搜索框
  const filteredAuto = useMemo(() => {
    const q = ipQuery.trim().toLowerCase();
    if (!q) return autoIps;
    return autoIps.filter(i => i.addr.toLowerCase().includes(q) || (i.label || "").toLowerCase().includes(q));
  }, [autoIps, ipQuery]);
  const visibleAuto = autoExpanded ? filteredAuto : filteredAuto.slice(0, 8);

  return (
    <div className="rounded-2xl glass p-5">
      <div className="flex items-center justify-between mb-3">
        <h3 className="text-[15px] font-semibold" style={{ color: "var(--t1)" }}>🎮 游戏识别</h3>
        {msg && <span className="text-xs" style={{ color: "var(--t2)" }}>{msg}</span>}
      </div>

      {/* 域名模式 */}
      <div className="mb-4">
        <label className="text-xs block mb-2" style={{ color: "var(--t3)" }}>域名模式（匹配则判定为游戏）</label>
        <div className="flex flex-wrap gap-2 mb-2">
          {domains.map(d => (
            <span key={d} className="inline-flex items-center gap-1 text-xs px-2 py-1 rounded-full"
              style={{ background: "var(--purple-b)", border: "1px solid var(--purple-g)", color: "var(--purple)" }}>
              {d}
              <button onClick={() => handleRemoveDomain(d)} aria-label={`删除域名 ${d}`} className="ml-1 cursor-pointer hover:opacity-70 px-2 py-1 rounded">×</button>
            </span>
          ))}
        </div>
        <div className="flex gap-2">
          <input value={newDomain} onChange={e => setNewDomain(e.target.value)}
            aria-label="新增域名模式"
            placeholder="*.example.com"
            className={`flex-1 ${glassInput}`}
            style={{ background: "rgba(255,255,255,0.06)", border: "1px solid rgba(255,255,255,0.08)", color: "var(--t1)" }}
            onKeyDown={e => e.key === "Enter" && handleAddDomain()} />
          <button onClick={handleAddDomain}
            className="text-xs px-3 py-1 rounded-lg cursor-pointer"
            style={{ background: "var(--acc-g2)", border: "1px solid var(--acc-g)", color: "var(--acc)" }}>
            + 域名
          </button>
        </div>
      </div>

      {/* 手动添加的 IP */}
      <div className="mb-4">
        <label className="text-xs block mb-2" style={{ color: "var(--t3)" }}>手动添加的 IP/CIDR</label>
        <div className="space-y-2 mb-2">
          {manualIps.map(ip => (
            <div key={ip.addr} className="flex items-center justify-between text-xs px-3 py-2 rounded-lg"
              style={{ background: "rgba(255,255,255,0.03)", border: "1px solid rgba(255,255,255,0.06)" }}>
              <div className="flex items-center gap-2">
                <span className="font-mono" style={{ color: "var(--t1)" }}>{ip.addr}</span>
                {ip.label && <span style={{ color: "var(--t3)" }}>({ip.label})</span>}
              </div>
              <HoldButton
                label="删除"
                ariaLabel={`长按删除 ${ip.addr}`}
                onConfirm={() => handleRemoveIp(ip.addr)}
                className="cursor-pointer transition-colors"
                style={{ color: "var(--err)" }}
              />
            </div>
          ))}
          {manualIps.length === 0 && (
            <div className="text-xs text-center py-2" style={{ color: "var(--t3)" }}>暂无手动 IP</div>
          )}
        </div>
        <div className="flex gap-2">
          <input value={newIp} onChange={e => setNewIp(e.target.value)}
            aria-label="新增 IP 或 CIDR"
            placeholder="IP 或 CIDR（如 1.2.3.4 或 10.0.0.0/24）"
            className={`flex-1 ${glassInput}`}
            style={{ background: "rgba(255,255,255,0.06)", border: "1px solid rgba(255,255,255,0.08)", color: "var(--t1)" }}
            onKeyDown={e => e.key === "Enter" && handleAddIp()} />
          <input value={newLabel} onChange={e => setNewLabel(e.target.value)}
            aria-label="新增 IP 的备注（可选）"
            placeholder="备注（可选）"
            className={`w-28 ${glassInput}`}
            style={{ background: "rgba(255,255,255,0.06)", border: "1px solid rgba(255,255,255,0.08)", color: "var(--t1)" }} />
          <button onClick={handleAddIp}
            className="text-xs px-3 py-1 rounded-lg cursor-pointer"
            style={{ background: "var(--acc-g2)", border: "1px solid var(--acc-g)", color: "var(--acc)" }}>
            + IP
          </button>
        </div>
      </div>

      {/* 自动发现的 IP */}
      {autoIps.length > 0 && (
        <div>
          <div className="flex items-center justify-between mb-2">
            <label className="text-xs" style={{ color: "var(--t3)" }}>
              自动发现（{autoIps.length} 条，来自 DNS 和连接表）
              {ipQuery.trim() && `｜匹配 ${filteredAuto.length} 条`}
            </label>
            <button
              onClick={() => setAutoExpanded(v => !v)}
              className="text-xs px-2 py-1 rounded-lg cursor-pointer"
              style={{ background: "rgba(121,196,167,0.12)", border: "1px solid rgba(121,196,167,0.25)", color: "var(--ok)" }}
            >
              {autoExpanded ? "收起" : `展开全部 ${autoIps.length} 条`}
            </button>
          </div>
          <input
            value={ipQuery}
            onChange={e => setIpQuery(e.target.value)}
            aria-label="搜索自动发现的 IP 或标签"
            placeholder="搜索 IP 或标签…"
            className="w-full mb-2 px-3 py-2 rounded-lg text-xs outline-none"
            style={{ background: "rgba(255,255,255,0.05)", border: "1px solid rgba(255,255,255,0.08)", color: "var(--t1)" }}
          />
          <div className="space-y-2">
            {visibleAuto.map(ip => (
              <div key={ip.addr} className="flex items-center justify-between text-xs px-3 py-2 rounded-lg"
                style={{ background: "rgba(121,196,167,0.05)", border: "1px solid rgba(121,196,167,0.1)" }}>
                <div className="flex items-center gap-2">
                  <span className="font-mono" style={{ color: "var(--t1)" }}>{ip.addr}</span>
                  {ip.first_seen && <span style={{ color: "var(--t3)" }}>{ip.first_seen}</span>}
                </div>
                <HoldButton
                  label="删除"
                  ariaLabel={`长按删除 ${ip.addr}`}
                  onConfirm={() => handleRemoveIp(ip.addr)}
                  className="cursor-pointer transition-colors"
                  style={{ color: "var(--err)" }}
                />
              </div>
            ))}
            {visibleAuto.length === 0 && (
              <div className="text-xs text-center py-3" style={{ color: "var(--t3)" }}>没有匹配的 IP</div>
            )}
          </div>
          {!autoExpanded && filteredAuto.length > visibleAuto.length && (
            <div className="text-[12px] text-center mt-2" style={{ color: "var(--t3)" }}>
              还有 {filteredAuto.length - visibleAuto.length} 条未显示，点右上角展开或搜索缩小范围
            </div>
          )}
        </div>
      )}
    </div>
  );
}

export default function SettingsPage() {
  const [settings, setSettings] = useState<Record<string, string>>({});
  const [tablets, setTablets] = useState<Record<string, TabletInfo>>({});
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [msg, setMsg] = useState("");

  async function reload() {
    setLoading(true);
    try {
      const data = await fetchSettings();
      setSettings(data);
      try {
        const raw = data.TABLETS || "{}";
        const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
        const normalized: Record<string, TabletInfo> = {};
        for (const [mac, info] of Object.entries(parsed) as [string, any][]) {
          normalized[mac.toUpperCase()] = {
            name: info.name || "",
            mac: info.mac || mac.toUpperCase(),
            ip: info.ip || "",
            ipv6_comment: info.ipv6_comment || "",
            curfew: (data[`CURFEW_${mac.toUpperCase()}`] || "").toString(),
          };
        }
        setTablets(normalized);
      } catch {
        setTablets({});
      }
    } catch (e) {
      console.error("加载设置失败:", e);
    }
    setLoading(false);
  }
  useEffect(() => { reload(); }, []);

  async function handleSave() {
    setSaving(true);
    try {
      const result = await postSettings(settings);
      if (result.ok) {
        const curfewPayload: Record<string, string> = {};
        for (const [mac, info] of Object.entries(tablets)) {
          curfewPayload[`CURFEW_${mac.toUpperCase()}`] = (info.curfew || "").trim();
        }
        const tabletsResult = await postSettings({
          TABLETS: JSON.stringify(tablets),
          ...curfewPayload,
        });
        if (tabletsResult.ok) {
          setMsg("✅ 保存成功");
          toast("设置已保存", "ok");
        } else {
          setMsg("❌ " + (tabletsResult.error || "设备保存失败"));
          toast(tabletsResult.error || "设备保存失败", "err");
        }
      } else {
        setMsg("❌ " + (result.error || "保存失败"));
        toast(result.error || "保存失败", "err");
      }
    } catch {
      setMsg("❌ 保存失败");
      toast("保存失败", "err");
    }
    setTimeout(() => setMsg(""), 2000);
    setSaving(false);
  }

  async function handleVacation(enabled: boolean) {
    await setVacation(enabled);
    reload();
  }

  function update(key: string, value: string) {
    setSettings((prev) => ({ ...prev, [key]: value }));
  }

  function updateTablet(mac: string, field: keyof TabletInfo, value: string) {
    setTablets((prev) => ({
      ...prev,
      [mac.toUpperCase()]: { ...prev[mac], [field]: value },
    }));
  }

  function addTablet() {
    const newMac = "XX:XX:XX:XX:XX:XX";
    setTablets((prev) => ({
      ...prev,
      [newMac]: { name: "", mac: newMac, ip: "", ipv6_comment: "", curfew: "" },
    }));
  }

  function removeTablet(mac: string) {
    setTablets((prev) => {
      const next = { ...prev };
      delete next[mac];
      return next;
    });
  }

  const inputStyle = {
    background: "rgba(255,255,255,0.06)",
    border: "1px solid rgba(255,255,255,0.08)",
    color: "var(--t1)",
  };
  const inputFocus = "focus:border-[var(--acc)]/50 focus:bg-white/[0.08]";

  if (loading) {
    return (
      <div className="flex items-center justify-center py-20">
        <div className="flex items-center gap-3" style={{ color: "var(--t3)" }}>
          <div
            className="w-5 h-5 border-2 rounded-full animate-spin"
            style={{ borderColor: "rgba(255,255,255,0.2)", borderTopColor: "rgba(255,255,255,0.6)" }}
          />
          <span>加载中...</span>
        </div>
      </div>
    );
  }

  return (
    <div className="space-y-8 max-w-2xl mx-auto">
      <h2 className="text-xl font-bold tracking-tight" style={{ color: "var(--t1)" }}>
        ⚙️ 设置
      </h2>

      <section className="space-y-3">
        <GroupHeader n="1" title="设备" desc="每台平板的名字、MAC 和到点断网时间" />
        {/* 设备管理 */}
      <div className="rounded-2xl glass p-5">
        <div className="flex items-center justify-between mb-3">
          <h3 className="text-[15px] font-semibold" style={{ color: "var(--t1)" }}>📱 设备管理</h3>
          <button
            onClick={addTablet}
            className="text-xs px-3 py-1 rounded-lg cursor-pointer transition-all duration-200"
            style={{ background: "var(--acc-g2)", border: "1px solid var(--acc-g)", color: "var(--acc)" }}
          >
            + 添加设备
          </button>
        </div>
        <div className="space-y-4">
          {Object.entries(tablets).map(([mac, tablet]) => (
            <div key={mac} className="rounded-xl p-4 space-y-3" style={{ background: "rgba(255,255,255,0.03)", border: "1px solid rgba(255,255,255,0.06)" }}>
              <div className="flex items-center justify-between">
                <span className="text-xs font-mono" style={{ color: "var(--t3)" }}>{mac}</span>
                <HoldButton
                  label="删除"
                  ariaLabel={`长按删除设备 ${mac}`}
                  onConfirm={() => removeTablet(mac)}
                  className="text-xs cursor-pointer transition-colors"
                  style={{ color: "var(--err)" }}
                />
              </div>
              <div className="grid grid-cols-2 gap-3">
                <div>
                  <label htmlFor={`tbl-${mac}-name`} className="text-xs block mb-1" style={{ color: "var(--t3)" }}>设备名称</label>
                  <input
                    id={`tbl-${mac}-name`}
                    value={tablet.name}
                    onChange={(e) => updateTablet(mac, "name", e.target.value)}
                    className={`${glassInput} ${inputFocus}`}
                    style={inputStyle}
                    placeholder="如 周芓翕"
                  />
                </div>
                <div>
                  <label htmlFor={`tbl-${mac}-mac`} className="text-xs block mb-1" style={{ color: "var(--t3)" }}>MAC 地址</label>
                  <input
                    id={`tbl-${mac}-mac`}
                    value={tablet.mac}
                    onChange={(e) => updateTablet(mac, "mac", e.target.value)}
                    className={`${glassInput} ${inputFocus}`}
                    style={inputStyle}
                    placeholder="A0:DE:0F:45:2D:39"
                  />
                </div>
                <div>
                  <label htmlFor={`tbl-${mac}-ip`} className="text-xs block mb-1" style={{ color: "var(--t3)" }}>IP（可选）</label>
                  <input
                    id={`tbl-${mac}-ip`}
                    value={tablet.ip}
                    onChange={(e) => updateTablet(mac, "ip", e.target.value)}
                    className={`${glassInput} ${inputFocus}`}
                    style={inputStyle}
                    placeholder="10.1.1.97"
                  />
                </div>
                <div>
                  <label htmlFor={`tbl-${mac}-ipv6`} className="text-xs block mb-1" style={{ color: "var(--t3)" }}>IPv6 规则 comment</label>
                  <input
                    id={`tbl-${mac}-ipv6`}
                    value={tablet.ipv6_comment}
                    onChange={(e) => updateTablet(mac, "ipv6_comment", e.target.value)}
                    className={`${glassInput} ${inputFocus}`}
                    style={inputStyle}
                    placeholder="华为平板"
                  />
                </div>
                <div>
                  <label htmlFor={`tbl-${mac}-curfew`} className="text-xs block mb-1" style={{ color: "var(--t3)" }}>
                    定时断网（每天到此时间断网，留空=不启用）
                  </label>
                  <input
                    id={`tbl-${mac}-curfew`}
                    type="time"
                    value={tablet.curfew}
                    onChange={(e) => updateTablet(mac, "curfew", e.target.value)}
                    className={`${glassInput} ${inputFocus}`}
                    style={inputStyle}
                  />
                </div>
              </div>
            </div>
          ))}
          {Object.keys(tablets).length === 0 && (
            <div className="text-sm text-center py-4" style={{ color: "var(--t3)" }}>
              暂无设备，点击"添加设备"开始
            </div>
          )}
        </div>
      </div>
      </section>

      <section className="space-y-3">
        <GroupHeader n="2" title="限时规则" desc="每天给多少分钟，以及假期怎么算" />

      {/* 假期模式 */}
      <div className="rounded-2xl glass p-5">
        <h3 className="text-[15px] font-semibold mb-3" style={{ color: "var(--t1)" }}>🏖️ 假期模式</h3>
        <div className="flex gap-2">
          <button
            onClick={() => handleVacation(false)}
            className="flex-1 px-4 py-2 rounded-xl text-sm font-medium transition-all duration-200 border cursor-pointer"
            style={
              settings.VACATION_MODE !== "true"
                ? { background: "rgba(143,188,214,0.2)", borderColor: "rgba(143,188,214,0.3)", color: "var(--ip)" }
                : { background: "rgba(255,255,255,0.03)", borderColor: "rgba(255,255,255,0.06)", color: "var(--t3)" }
            }
          >
            关闭（工作日/周末）
          </button>
          <button
            onClick={() => handleVacation(true)}
            className="flex-1 px-4 py-2 rounded-xl text-sm font-medium transition-all duration-200 border cursor-pointer"
            style={
              settings.VACATION_MODE === "true"
                ? { background: "rgba(121,196,167,0.2)", borderColor: "rgba(121,196,167,0.3)", color: "var(--ok)" }
                : { background: "rgba(255,255,255,0.03)", borderColor: "rgba(255,255,255,0.06)", color: "var(--t3)" }
            }
          >
            开启（假期规则）
          </button>
        </div>
      </div>

      {/* 时间规则 */}
      <div className="rounded-2xl glass p-5">
        <h3 className="text-[15px] font-semibold mb-3" style={{ color: "var(--t1)" }}>⏰ 时间规则</h3>
        <div className="space-y-3">
          <div className="grid grid-cols-3 gap-3 items-center">
            <label htmlFor="set-daily-limit" className="text-sm" style={{ color: "var(--t2)" }}>每日额度（分钟）</label>
            <input
              id="set-daily-limit"
              type="number"
              value={settings.DAILY_LIMIT || "60"}
              onChange={(e) => update("DAILY_LIMIT", e.target.value)}
              className={glassInput}
              style={inputStyle}
            />
          </div>
        </div>
      </div>
      </section>

      <section className="space-y-3">
        <GroupHeader n="3" title="识别与采集" desc="哪些 App 计入时长、游戏 IP 库、采集频率" />

      {/* DNS 采集间隔 */}
      <div className="rounded-2xl glass p-5">
        <h3 className="text-[15px] font-semibold mb-3" style={{ color: "var(--t1)" }}>📡 采集设置</h3>
        <div className="space-y-3">
          <div className="grid grid-cols-3 gap-3 items-center">
            <label htmlFor="set-dns-interval" className="text-sm" style={{ color: "var(--t2)" }}>DNS 采集间隔（秒）</label>
            <input
              id="set-dns-interval"
              type="number"
              value={settings.DNS_INTERVAL || "60"}
              onChange={(e) => update("DNS_INTERVAL", e.target.value)}
              className={glassInput}
              style={inputStyle}
            />
          </div>
        </div>
      </div>

      {/* 监控内容开关（视频/游戏/其他 App 是否计入时长） */}
      <MonitorApps />

      {/* 游戏 IP 管理 */}
      <GameIpManager />
      </section>

      {/* 保存按钮 */}
      <div
        className="save-bar flex items-center gap-3 sticky bottom-0 py-3 -mx-1 px-1"
        style={{ background: "linear-gradient(180deg, transparent, var(--bg) 35%)" }}
      >
        <button
          onClick={handleSave}
          disabled={saving}
          className="px-6 py-2 rounded-xl font-semibold text-sm transition-all duration-200 cursor-pointer disabled:opacity-50"
          style={{
            background: "linear-gradient(135deg, #7f76b5, #6a6cb3)",
            boxShadow: "var(--glow-btn, 0 4px 15px rgba(179,175,220,0.3))",
          }}
        >
          {saving ? "保存中..." : "💾 保存设置"}
        </button>
        {msg && <span className="text-sm" style={{ color: "var(--t2)" }}>{msg}</span>}
      </div>
    </div>
  );
}

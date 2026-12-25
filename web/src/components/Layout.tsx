import { useEffect, useState } from "react";
import { Outlet, Link, useLocation } from "react-router-dom";
import ThemeToggle from "./ThemeToggle";
import { useTheme } from "../ThemeContext";
import { setEmojiIcons } from "../emojiIcons";
import { ToastHost } from "./Toast";
import { fetchData } from "../api";

const NAV = [
  { path: "/", label: "首页", icon: "🏠" },
  { path: "/logs", label: "日志", icon: "📜" },
  { path: "/points", label: "积分", icon: "⭐" },
  { path: "/settings", label: "设置", icon: "⚙️" },
];

export default function Layout() {
  const location = useLocation();
  const { theme } = useTheme();

  useEffect(() => {
    setEmojiIcons(theme === "minimal");
    return () => setEmojiIcons(false);
  }, [theme, location.pathname]);
  const [backend, setBackend] = useState<string>("");

  useEffect(() => {
    fetchData()
      .then((data) => setBackend(data.backend || ""))
      .catch(() => setBackend(""));
  }, []);

  const isActive = (path: string) =>
    path === "/" ? location.pathname === "/" : location.pathname.startsWith(path);

  const backendBadge = backend ? (
    <span
      className="text-[11px] px-2 py-1 rounded-md font-medium"
      style={{
        background: "var(--acc-g2)",
        border: "1px solid var(--acc-g)",
        color: "var(--acc)",
      }}
      title="当前路由后端"
    >
      {backend === "ikuai" ? "爱快" : "ROS"}
    </span>
  ) : null;

  return (
    <div className="min-h-screen">
      {/* ━━ 桌面左侧竖导航：fixed 固定，滚动页面不动 ━━ */}
      <aside
        className="hidden md:flex md:flex-col left-0 top-0 h-screen w-[208px] z-40 glass"
        style={{
          position: "fixed",
          borderRight: "1px solid var(--glass-b)",
          borderRadius: 0,
        }}
      >
        <div className="px-5 h-16 flex items-center gap-2 shrink-0">
          <span className="text-xl" aria-hidden="true">📱</span>
          <span className="font-semibold text-[17px]" style={{ color: "var(--t1)" }}>
            平板管控
          </span>
          {backendBadge}
        </div>

        <nav className="flex-1 px-3 py-2 space-y-1 overflow-y-auto">
          {NAV.map((item) => {
            const active = isActive(item.path);
            return (
              <Link
                key={item.path}
                to={item.path}
                aria-current={active ? "page" : undefined}
                className="flex items-center gap-3 px-3 py-3 rounded-xl text-[15px] font-medium transition-all duration-200 hover:bg-white/5"
                style={
                  active
                    ? {
                        background: "var(--acc-g2)",
                        color: "var(--acc)",
                        boxShadow: "inset 3px 0 0 var(--acc)",
                      }
                    : { color: "var(--t3)" }
                }
              >
                <span className="text-lg leading-none" aria-hidden="true">{item.icon}</span>
                <span>{item.label}</span>
              </Link>
            );
          })}
        </nav>

        <div
          className="px-4 py-3 shrink-0 flex flex-col gap-2 items-start"
          style={{ borderTop: "1px solid var(--glass-b)" }}
        >
          <div className="flex items-center gap-2 text-xs" style={{ color: "var(--t3)" }}>
            <span
              className="w-1.5 h-1.5 rounded-full"
              style={{ background: "var(--ok)", animation: "pulse-glow 2s ease-in-out infinite" }}
            />
            运行中
          </div>
          <ThemeToggle />
        </div>
      </aside>

      <div className="main-wrap flex-1 min-w-0 flex flex-col md:pl-[208px]">
        {/* ━━ 手机顶部导航 ━━ */}
        <header
          className="md:hidden top-0 z-50 glass"
          style={{
            position: "sticky",
            borderBottom: "1px solid var(--glass-b)",
            borderRadius: 0,
          }}
        >
          <div className="px-4 flex items-center justify-between h-14">
            <div className="flex items-center gap-2">
              <span className="text-lg" aria-hidden="true">📱</span>
              <span className="font-semibold" style={{ color: "var(--t1)" }}>
                平板管控
              </span>
              {backendBadge}
            </div>
            <ThemeToggle />
          </div>
        </header>

        <main className="flex-1 w-full max-w-5xl mx-auto px-4 py-6 pb-28 md:pb-6 md:px-8">
          <Outlet />
        </main>

        {/* ━━ 手机底部 Tab Bar（HIG：#041 凹口标签栏） ━━ */}
        <nav
          className="md:hidden fixed bottom-0 left-0 right-0 z-50 glass"
          aria-label="主导航"
          style={{
            position: "fixed",
            borderTop: "1px solid var(--glass-b)",
            borderRadius: 0,
            paddingBottom: "env(safe-area-inset-bottom, 0px)",
          }}
        >
          <div className="relative grid grid-cols-4">
            <span
              className="tab-notch"
              aria-hidden="true"
              style={{ transform: `translateX(${Math.max(NAV.findIndex((i) => isActive(i.path)), 0) * 100}%)` }}
            />
            {NAV.map((item) => {
              const active = isActive(item.path);
              return (
                <Link
                  key={item.path}
                  to={item.path}
                  aria-current={active ? "page" : undefined}
                  className={`relative z-[1] flex flex-col items-center justify-center gap-1 h-[52px] text-[11px] font-medium${active ? " tab-on" : ""}`}
                  style={{ color: active ? "var(--acc)" : "var(--t3)" }}
                >
                  <span className="tab-ic text-[19px] leading-none" aria-hidden="true">{item.icon}</span>
                  <span>{item.label}</span>
                </Link>
              );
            })}
          </div>
        </nav>

        <ToastHost />
      </div>
    </div>
  );
}
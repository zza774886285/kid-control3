import { useTheme, THEME_META, type Theme } from "../ThemeContext";

const ORDER: Theme[] = ["dark", "buzz", "light", "minimal", "mac", "auto"];

export default function ThemeToggle() {
  const { theme, setTheme, cycle } = useTheme();

  return (
    <>
      {/* 桌面：六个方块直选（含 macOS 玻璃 / 跟随系统） */}
      <div
        className="hidden sm:flex items-center gap-0.5 rounded-xl p-1"
        style={{ background: "var(--bg-card)", border: "1px solid var(--border)" }}
      >
        {ORDER.map((t) => {
          const active = theme === t;
          return (
            <button
              key={t}
              onClick={() => setTheme(t)}
              title={THEME_META[t].label}
              aria-label={`切换到${THEME_META[t].label}主题`}
              aria-pressed={active}
              className="w-6 h-6 rounded-lg flex items-center justify-center text-[14px] transition-all cursor-pointer"
              style={{
                background: active ? "var(--acc-g2)" : "transparent",
                border: `1px solid ${active ? "var(--acc-g)" : "transparent"}`,
                boxShadow: active ? "0 0 12px var(--acc-g2)" : "none",
                opacity: active ? 1 : 0.55,
              }}
            >
              {THEME_META[t].icon}
            </button>
          );
        })}
      </div>

      {/* 手机：单个按钮，点一下换下一个主题（省出顶栏宽度） */}
      <button
        onClick={cycle}
        title={`当前：${THEME_META[theme].label}（点击切换）`}
        aria-label={`切换主题，当前${THEME_META[theme].label}`}
        className="sm:hidden w-9 h-9 rounded-xl flex items-center justify-center text-base cursor-pointer"
        style={{ background: "var(--bg-card)", border: "1px solid var(--border)" }}
      >
        {THEME_META[theme].icon}
      </button>
    </>
  );
}
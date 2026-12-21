import { useTheme, THEME_META, type Theme } from "../ThemeContext";

const ORDER: Theme[] = ["dark", "buzz", "light"];

export default function ThemeToggle() {
  const { theme, setTheme } = useTheme();

  return (
    <div
      className="flex items-center gap-1 rounded-xl p-1"
      style={{ background: "var(--bg-card)", border: "1px solid var(--border)" }}
    >
      {ORDER.map((t) => {
        const active = theme === t;
        return (
          <button
            key={t}
            onClick={() => setTheme(t)}
            title={THEME_META[t].label}
            className="w-8 h-8 rounded-lg flex items-center justify-center text-base transition-all cursor-pointer"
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
  );
}
import { createContext, useContext, useState, useEffect, type ReactNode } from "react";

/** 主题：dark（深空蓝灰，默认）/ buzz（巴斯光年）/ light（瑞士白）/ minimal（极简·去 AI 味） */
export type Theme = "dark" | "buzz" | "light" | "minimal";
const THEMES: Theme[] = ["dark", "buzz", "light", "minimal"];

export const THEME_META: Record<Theme, { label: string; icon: string }> = {
  dark: { label: "深空", icon: "🌌" },
  buzz: { label: "巴斯光年", icon: "🚀" },
  light: { label: "浅色", icon: "☀️" },
  minimal: { label: "极简", icon: "▢" },
};

const ThemeCtx = createContext<{
  theme: Theme;
  setTheme: (t: Theme) => void;
  cycle: () => void;
}>({
  theme: "dark",
  setTheme: () => {},
  cycle: () => {},
});

export function ThemeProvider({ children }: { children: ReactNode }) {
  const [theme, setTheme] = useState<Theme>(() => {
    const saved = localStorage.getItem("kc3-theme") as Theme | null;
    return saved && THEMES.includes(saved) ? saved : "dark";
  });

  useEffect(() => {
    document.documentElement.setAttribute("data-theme", theme);
    localStorage.setItem("kc3-theme", theme);
  }, [theme]);

  const cycle = () => setTheme((t) => THEMES[(THEMES.indexOf(t) + 1) % THEMES.length]);

  return (
    <ThemeCtx.Provider value={{ theme, setTheme, cycle }}>
      {children}
    </ThemeCtx.Provider>
  );
}

export function useTheme() {
  return useContext(ThemeCtx);
}
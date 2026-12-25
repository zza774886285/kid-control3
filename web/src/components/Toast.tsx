import { useEffect, useState } from "react";

export type ToastKind = "ok" | "err" | "info";

type Item = { id: number; msg: string; kind: ToastKind };

let push: ((msg: string, kind?: ToastKind) => void) | null = null;

/** 全局 toast：任何组件调用 toast("已保存") 即可（lucian #435 / #070）。
 *  单独写一个函数而不是 context，省得每个调用点都拿 hook。 */
export function toast(msg: string, kind: ToastKind = "ok") {
  push?.(msg, kind);
}

function Check() {
  return (
    <svg viewBox="0 0 24 24" className="w-4 h-4" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <circle cx="12" cy="12" r="10" className="toast-ring" />
      <path d="M7.6 12.4l3 3 5.6-6.2" className="toast-tick" />
    </svg>
  );
}

function Cross() {
  return (
    <svg viewBox="0 0 24 24" className="w-4 h-4" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" aria-hidden="true">
      <circle cx="12" cy="12" r="10" />
      <path d="M8.6 8.6l6.8 6.8M15.4 8.6l-6.8 6.8" />
    </svg>
  );
}

export function ToastHost() {
  const [items, setItems] = useState<Item[]>([]);

  useEffect(() => {
    push = (msg, kind = "ok") => {
      const id = Date.now() + Math.random();
      setItems((v) => [...v.slice(-2), { id, msg, kind }]);
      window.setTimeout(() => setItems((v) => v.filter((x) => x.id !== id)), 2600);
    };
    return () => {
      push = null;
    };
  }, []);

  return (
    <div className="toast-host" role="status" aria-live="polite">
      {items.map((t) => (
        <div key={t.id} className={`toast toast-${t.kind}`}>
          <span className="toast-ico">{t.kind === "err" ? <Cross /> : <Check />}</span>
          <span className="toast-msg">{t.msg}</span>
          <span className="toast-bar" aria-hidden="true" />
        </div>
      ))}
    </div>
  );
}

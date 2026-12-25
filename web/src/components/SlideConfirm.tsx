import { useRef, useState } from "react";

/** lucian #462「Slide to confirm」：拖圆柄到尽头才触发，半途松手回弹 */
type Phase = "idle" | "busy" | "done" | "error";

export default function SlideConfirm({
  label,
  onConfirm,
  disabled,
  busyLabel = "处理中…",
}: {
  label: string;
  onConfirm: () => void | Promise<void>;
  disabled?: boolean;
  busyLabel?: string;
}) {
  const track = useRef<HTMLDivElement>(null);
  const drag = useRef<{ x: number; base: number } | null>(null);
  const [x, setX] = useState(0);
  const [phase, setPhase] = useState<Phase>("idle");
  const KNOB = 34;
  const max = () => Math.max(0, (track.current?.offsetWidth ?? 180) - KNOB - 6);
  const locked = !!disabled || phase !== "idle";

  function reset(delay: number) {
    window.setTimeout(() => {
      setPhase("idle");
      setX(0);
    }, delay);
  }

  function finish() {
    if (locked) return;
    setPhase("busy");
    setX(max());
    Promise.resolve()
      .then(() => onConfirm())
      .then(() => {
        setPhase("done");
        reset(900);
      })
      .catch(() => {
        setPhase("error");
        reset(1400);
      });
  }

  function down(e: React.PointerEvent) {
    if (locked || e.button !== 0) return;
    drag.current = { x: e.clientX, base: x };
    (e.target as HTMLElement).setPointerCapture(e.pointerId);
  }
  function move(e: React.PointerEvent) {
    if (!drag.current) return;
    const nx = Math.max(0, Math.min(max(), drag.current.base + (e.clientX - drag.current.x)));
    setX(nx);
  }
  function up() {
    if (!drag.current) return;
    drag.current = null;
    if (x >= max() * 0.86) finish();
    else setX(0);
  }

  const text =
    phase === "done" ? "已禁止上网" : phase === "busy" ? busyLabel : phase === "error" ? "操作失败，请重试" : label;

  return (
    <div
      ref={track}
      className={`kc-slide${phase === "idle" ? "" : ` is-${phase}`}${disabled ? " is-disabled" : ""}`}
      style={{ ["--kx" as string]: `${x}px` }}
      aria-busy={phase === "busy" || undefined}
    >
      <i className="kc-slide-fill" />
      <span className="kc-slide-lb" aria-live="polite">{text}</span>
      <div
        className="kc-slide-th"
        role="slider"
        tabIndex={disabled ? -1 : 0}
        aria-label={label}
        aria-disabled={disabled || locked}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round((x / (max() || 1)) * 100)}
        onPointerDown={down}
        onPointerMove={move}
        onPointerUp={up}
        onPointerCancel={up}
        onKeyDown={(e) => {
          if (locked) return;
          if (e.key === "Enter" || e.key === "End") {
            e.preventDefault();
            finish();
          }
        }}
      >
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path d="m9 6 6 6-6 6" />
          <path d="m4 7 5 5-5 5" transform="translate(-1 0)" opacity=".45" />
        </svg>
      </div>
    </div>
  );
}

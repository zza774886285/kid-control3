import { useRef, useState } from "react";

/** lucian #462「Slide to confirm」：拖圆柄到尽头才触发，半途松手回弹 */
export default function SlideConfirm({
  label,
  onConfirm,
  disabled,
}: {
  label: string;
  onConfirm: () => void | Promise<void>;
  disabled?: boolean;
}) {
  const track = useRef<HTMLDivElement>(null);
  const drag = useRef<{ x: number; base: number } | null>(null);
  const [x, setX] = useState(0);
  const [done, setDone] = useState(false);
  const KNOB = 34;
  const max = () => Math.max(0, (track.current?.offsetWidth ?? 180) - KNOB - 6);

  function finish() {
    setDone(true);
    setX(max());
    Promise.resolve(onConfirm()).finally(() => {
      window.setTimeout(() => {
        setDone(false);
        setX(0);
      }, 900);
    });
  }

  function down(e: React.PointerEvent) {
    if (disabled || done || e.button !== 0) return;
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

  return (
    <div
      ref={track}
      className={`kc-slide ${done ? "is-done" : ""} ${disabled ? "opacity-40" : ""}`}
      style={{ ["--kx" as string]: `${x}px` }}
    >
      <i className="kc-slide-fill" />
      <span className="kc-slide-lb">{done ? "已禁止上网" : label}</span>
      <div
        className="kc-slide-th"
        role="slider"
        tabIndex={0}
        aria-label={label}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round((x / (max() || 1)) * 100)}
        onPointerDown={down}
        onPointerMove={move}
        onPointerUp={up}
        onPointerCancel={up}
        onKeyDown={(e) => {
          if (disabled || done) return;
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

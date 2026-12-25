import { useRef, useState } from "react";

/** 长按确认按钮（lucian #003 Hold to delete）：按住时红色填充从下往上蓄满，满 700ms 才触发。
 *  尺寸/文案与原按钮一致，只多一层绝对定位的填充条。
 */
export default function HoldButton({
  label,
  onConfirm,
  className,
  style,
  ariaLabel,
}: {
  label: string;
  onConfirm: () => void;
  className?: string;
  style?: React.CSSProperties;
  ariaLabel?: string;
}) {
  const [prog, setProg] = useState(0);
  const raf = useRef<number | null>(null);
  const done = useRef(false);

  const tick = (t0: number) => {
    const p = Math.min(1, (performance.now() - t0) / 700);
    setProg(p);
    if (p < 1) {
      raf.current = requestAnimationFrame(() => tick(t0));
    } else if (!done.current) {
      done.current = true;
      setProg(0);
      onConfirm();
    }
  };

  const start = () => {
    done.current = false;
    const t0 = performance.now();
    raf.current = requestAnimationFrame(() => tick(t0));
  };
  const cancel = () => {
    if (raf.current) cancelAnimationFrame(raf.current);
    raf.current = null;
    done.current = false;
    setProg(0);
  };

  return (
    <button
      type="button"
      aria-label={ariaLabel || label}
      onPointerDown={start}
      onPointerUp={cancel}
      onPointerLeave={cancel}
      onPointerCancel={cancel}
      onKeyDown={(e) => {
        if ((e.key === "Enter" || e.key === " ") && !e.repeat) start();
      }}
      onKeyUp={cancel}
      className={`hold-btn${className ? " " + className : ""}`}
      style={style}
    >
      <span className="hold-fill" style={{ height: `${prog * 100}%` }} aria-hidden="true" />
      <span className="relative">{label}</span>
    </button>
  );
}

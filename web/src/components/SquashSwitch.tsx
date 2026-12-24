import { useRef, useState } from "react";

/** lucian #013「Stretchy switch」：拨动时滑块先拉长再回弹，✕→✓ 由描边画出 */
export default function SquashSwitch({
  checked,
  onChange,
  disabled,
  label,
}: {
  checked: boolean;
  onChange: () => void;
  disabled?: boolean;
  label: string;
}) {
  const [stretch, setStretch] = useState(false);
  const timer = useRef<number | undefined>(undefined);

  function toggle() {
    if (disabled) return;
    setStretch(true);
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setStretch(false), 170);
    onChange();
  }

  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={toggle}
      className={`kc-sw shrink-0 ${checked ? "is-on" : ""} ${stretch ? "is-stretch" : ""} disabled:opacity-40`}
    >
      <span className="kc-sw-knob" aria-hidden="true">
        <svg viewBox="0 0 24 24">
          <path className="kc-sw-x" d="M7.5 7.5l9 9M16.5 7.5l-9 9" />
          <path className="kc-sw-v" d="M5.5 12.5l4.5 4.5 8.5-9" />
        </svg>
      </span>
    </button>
  );
}

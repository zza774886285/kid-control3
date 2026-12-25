import { useEffect, useState } from "react";

/** 单个数位：20 格数字带（0-9 两轮），用 translateY 滚到目标数字。
 *  来源：lucian #098「Live metric with rolling digits」——只滚变化的位。
 */
function Digit({ d }: { d: number }) {
  const [pos, setPos] = useState(d);
  const [still, setStill] = useState(true);

  useEffect(() => {
    const id = requestAnimationFrame(() => setStill(false));
    setPos((p) => {
      const base = Math.floor(p / 10) * 10;
      let next = base + d;
      if (next <= p) next += 10;
      if (next > 19) return d; // 兜底：超出带子就跳回第一轮
      return next;
    });
    return () => cancelAnimationFrame(id);
  }, [d]);

  return (
    <span className="rn-col" aria-hidden="true">
      <span
        className={`rn-strip${still ? " rn-still" : ""}`}
        style={{ transform: `translateY(${(-pos * 100) / 20}%)` }}
      >
        {Array.from({ length: 20 }, (_, i) => (
          <span className="rn-d" key={i}>
            {i % 10}
          </span>
        ))}
      </span>
    </span>
  );
}

/** 逐位滚动的数字（#098）。字宽用 1ch，占位和等宽数字一致，不改变原布局尺寸。 */
export default function RollingNumber({
  value,
  className,
  style,
}: {
  value: string | number;
  className?: string;
  style?: React.CSSProperties;
}) {
  const s = String(value ?? "");
  return (
    <span className={`rn${className ? " " + className : ""}`} style={style} aria-label={s}>
      {s.split("").map((ch, i) =>
        /\d/.test(ch) ? (
          <Digit key={`${i}-${s.length}`} d={Number(ch)} />
        ) : (
          <span key={i} aria-hidden="true">
            {ch}
          </span>
        ),
      )}
    </span>
  );
}

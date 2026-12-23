import { useEffect, useRef, useState, type CSSProperties } from "react";
import { layout, restore, storageKey, type Side, type Sizes } from "./layout.ts";

export function usePanels() {
  const [sizes, setSizes] = useState<Sizes>(restore);
  const [screen, setScreen] = useState({ width: innerWidth, height: innerHeight });
  const [warning, setWarning] = useState("");
  const drag = useRef<number | null>(null);
  const current = layout(sizes, screen.width, screen.height);

  useEffect(() => {
    const resize = () => setScreen({ width: innerWidth, height: innerHeight });
    window.addEventListener("resize", resize);
    return () => window.removeEventListener("resize", resize);
  }, []);

  function commit(next: Sizes) {
    setSizes(next);
    try {
      localStorage.setItem(storageKey, JSON.stringify(next));
      setWarning("");
    } catch { setWarning("Размеры панелей сохранены только на время сеанса"); }
  }

  function grip(side: Side, label: string) {
    if (!current[side]) return null;
    const vertical = side !== "bottom";
    const sign = side === "left" ? 1 : -1;
    const coord = (e: { clientX: number; clientY: number }) =>
      sign * (vertical ? e.clientX : e.clientY);
    const next = (n: number) => {
      const clamped = layout({ ...sizes, [side]: Math.max(1, n) }, screen.width, screen.height);
      return { ...sizes, [side]: clamped[side] };
    };
    return <div role="separator" className={"grip " + side} tabIndex={0} aria-label={label}
      aria-orientation={vertical ? "vertical" : "horizontal"} aria-valuenow={current[side]}
      aria-valuemin={layout({ [side]: 1 }, screen.width, screen.height)[side]}
      aria-valuemax={layout({ ...sizes, [side]: screen.width + screen.height }, screen.width, screen.height)[side]}
      onPointerDown={e => {
        if (e.button !== 0 || !e.isPrimary) return;
        e.currentTarget.setPointerCapture(e.pointerId);
        drag.current = current[side] - coord(e);
      }}
      onPointerMove={e => {
        if (drag.current !== null && e.currentTarget.hasPointerCapture(e.pointerId)) {
          setSizes(next(drag.current + coord(e)));
        }
      }}
      onLostPointerCapture={() => { drag.current = null; commit(sizes); }}
      onKeyDown={e => {
        const delta = e.key === (vertical ? "ArrowLeft" : "ArrowUp") ? -16 :
          e.key === (vertical ? "ArrowRight" : "ArrowDown") ? 16 : 0;
        if (!delta) return;
        e.preventDefault();
        commit(next(current[side] + sign * delta));
      }} />;
  }

  const style = Object.fromEntries(Object.entries(current).flatMap(([key, value]) =>
    [["--" + key, value + "px"], ["--" + key + "-gap", value ? "6px" : "0px"]])) as CSSProperties;
  return { current, style, grip, reset: () => commit({}), warning };
}

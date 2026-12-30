import {tr} from "./locale.ts";
import { useEffect, useRef, useState, type CSSProperties } from "react";
import { consoleHeight, layout, restore, storageKey, type Side, type Profile } from "./layout.ts";

export function usePanels(page: string) {
  const [profiles, setProfiles] = useState(restore);
  const [preview, setPreview] = useState<Profile>();
  const sizes = preview ?? profiles[page] ?? {};
  const [screen, setScreen] = useState({ width: innerWidth, height: innerHeight });
  const [warning, setWarning] = useState("");
  const drag = useRef<number | null>(null);
  function measure(value: Profile) {
    return { ...layout(value, screen.width, screen.height),
      consoleHeight: consoleHeight(value, screen.width, screen.height) };
  }
  const current = measure(sizes);

  useEffect(() => {
    const resize = () => setScreen({ width: innerWidth, height: innerHeight });
    window.addEventListener("resize", resize);
    return () => window.removeEventListener("resize", resize);
  }, []);

  function commit(next: Profile) {
    const updated = { ...profiles, [page]: next };
    setProfiles(updated);
    setPreview(undefined);
    try {
      localStorage.setItem(storageKey, JSON.stringify(updated));
      setWarning("");
    } catch { setWarning(tr("Раскладка сохранена только на время сеанса")); }
  }

  function grip(side: Side | "consoleHeight", label: string) {
    if (!current[side]) return null;
    const vertical = side === "left" || side === "right";
    const sign = side === "left" ? 1 : -1;
    const coord = (e: { clientX: number; clientY: number }) =>
      sign * (vertical ? e.clientX : e.clientY);
    const next = (n: number) => {
      const clamped = measure({ ...sizes, [side]: Math.max(1, n) });
      return { ...sizes, [side]: clamped[side] };
    };
    return <div role="separator" className={"grip " + side} tabIndex={0} aria-label={tr(label)} title={tr("Drag to resize the panel")}
      aria-orientation={vertical ? "vertical" : "horizontal"} aria-valuenow={current[side]}
      aria-valuemin={measure({ ...sizes, [side]: 1 })[side]}
      aria-valuemax={measure({ ...sizes, [side]: screen.width + screen.height })[side]}
      onPointerDown={e => {
        if (e.button !== 0 || !e.isPrimary) return;
        e.currentTarget.setPointerCapture(e.pointerId);
        drag.current = current[side] - coord(e);
      }}
      onPointerMove={e => {
        if (drag.current !== null && e.currentTarget.hasPointerCapture(e.pointerId)) {
          setPreview(next(drag.current + coord(e)));
        }
      }}
      onPointerUp={e => {
        if (drag.current !== null && e.currentTarget.hasPointerCapture(e.pointerId)) {
          commit(next(drag.current + coord(e)));
        }
      }}
      onLostPointerCapture={() => { drag.current = null; setPreview(undefined); }}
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
  Object.assign(style, { "--preview-height": measure({ ...sizes, consoleBelow: true }).consoleHeight + "px" });
  return { current, style, grip, reset: () => commit({}), warning,
    moveConsole: (consoleBelow: boolean) => commit({ ...sizes, consoleBelow }) };
}

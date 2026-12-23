export const defaults = { left: 258, right: 326, bottom: 216 };
export type Side = keyof typeof defaults;
export type Sizes = Partial<typeof defaults>;
export const storageKey = "l2-next.panels.v1";

export function layout(sizes: Sizes, width: number, height: number) {
  function panel(side: Side, min: number, max: number) {
    const value = sizes[side];
    const n = value && Number.isFinite(value) && value > 0 ? value : defaults[side];
    return max < min ? 0 : Math.min(Math.floor(max), Math.max(min, n));
  }
  const right = panel("right", 210, Math.min(width * 0.48, width - 260));
  const left = panel("left", 140, Math.min(width * 0.35, width - right - 270));
  const bottom = panel("bottom", 112, Math.min(height * 0.55, height - 280));
  return { left, right, bottom };
}

export function restore(): Sizes {
  try {
    const value = JSON.parse(localStorage.getItem(storageKey) ?? "{}");
    return value && typeof value === "object" && !Array.isArray(value) ? value : {};
  } catch { return {}; }
}

export const defaults = { left: 240, right: 320, bottom: 240 };
export type Side = keyof typeof defaults;
export type Sizes = Partial<typeof defaults>;
export const storageKey = "l2-next.workspaces.v2";
export type Profile = Sizes & { consoleBelow?: boolean; consoleHeight?: number };
type Profiles = Record<string, Profile>;

export function layout(sizes: Sizes, width: number, height: number) {
  function panel(side: Side, min: number, max: number) {
    const value = sizes[side];
    const initial = side === "bottom" ? Math.max(204, height * .24) : width * (side === "left" ? .16 : .22);
    const n = value && Number.isFinite(value) && value > 0 ? value : Math.min(defaults[side], Math.round(initial));
    return max < min ? 0 : Math.min(Math.floor(max), Math.max(min, n));
  }
  const right = panel("right", 230, Math.min(width * 0.45, width - 260));
  const left = panel("left", 155, Math.min(width * 0.32, width - right - 320));
  const bottom = panel("bottom", 130, Math.min(height * 0.55, height - 330));
  return { left, right, bottom };
}

export function consoleHeight(profile: Profile, width: number, height: number) {
  if (!profile.consoleBelow || width < 490 || height < 460) return 0;
  const space = height - 120;
  return Math.max(112, Math.min(space - 160, profile.consoleHeight ?? Math.floor(space / 2)));
}

function profile(value: unknown): Profile {
  const result: Profile = {};
  if (!value || typeof value !== "object" || Array.isArray(value)) return result;
  const data = value as Record<string, unknown>;
  for (const key of ["left", "right", "bottom", "consoleHeight"] as const) {
    const n = data[key];
    if (typeof n === "number" && Number.isFinite(n) && n > 0) result[key] = n;
  }
  if (data.consoleBelow === true) result.consoleBelow = true;
  return result;
}

export function restore(): Profiles {
  try {
    return decodeProfiles(localStorage.getItem(storageKey));
  } catch { return {}; }
}

export function decodeProfiles(raw: string | null): Profiles {
  try {
    if (raw === null) return {};
    const value = JSON.parse(raw);
    if (!value || typeof value !== "object" || Array.isArray(value)) return {};
    return Object.fromEntries(Object.entries(value).map(([id, data]) => [id, profile(data)]));
  } catch { return {}; }
}

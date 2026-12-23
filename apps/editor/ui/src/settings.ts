export const commands = {
  rotate: "Повернуть +30°",
  reset: "Сбросить куб",
  color: "Сменить цвет",
  reload_css: "Обновить CSS",
  settings: "Настройки",
  layout: "Сбросить панели",
  focus: "Только сцена",
} as const;

export type Action = keyof typeof commands;
export const actions = Object.keys(commands) as Action[];
export type Bindings = Record<Action, string>;
export const defaults: Bindings = {
  rotate: "", reset: "", color: "", reload_css: "F8", settings: "", layout: "", focus: "F2",
};

const valid = /^(Ctrl\+)?(Alt\+)?(Shift\+)?(Super\+)?([A-Z0-9]|F[1-9]|F1[0-2])$/;

export function chord(e: Pick<KeyboardEvent, "code" | "ctrlKey" | "altKey" |
    "shiftKey" | "metaKey" | "repeat" | "isComposing">) {
  if (e.repeat || e.isComposing) return "";
  const base = e.code.replace(/^(Key|Digit)/, "");
  const value = (e.ctrlKey ? "Ctrl+" : "") + (e.altKey ? "Alt+" : "") +
    (e.shiftKey ? "Shift+" : "") + (e.metaKey ? "Super+" : "") + base;
  return valid.test(value) ? value : "";
}

export function assigned(keys: Bindings, key: string) {
  return actions.find(id => key !== "" && keys[id] === key);
}

// Keep the v1 format so switching UI does not reset an existing workspace.
export function encode(keys: Bindings) {
  return actions.map(id => id + "=" + keys[id] + "\n").join("");
}

export function decode(data: string): Bindings | null {
  const rows = data.replace(/\r?\n$/, "").split(/\r?\n/);
  const keys = { ...defaults };
  const seen = new Set<Action>();
  const used = new Set<string>();
  for (const row of rows) {
    const [name, key, extra] = row.split("=");
    const id = actions.find(a => a === name);
    if (!id || seen.has(id) || key === undefined || extra !== undefined ||
        (key && (!valid.test(key) || used.has(key)))) return null;
    seen.add(id);
    used.add(key);
    keys[id] = key;
  }
  // Old v1 records contain the original five actions. Preserve a user's F2.
  if (seen.size === 5 && !seen.has("layout") && !seen.has("focus")) {
    if (used.has("F2")) keys.focus = "";
    return keys;
  }
  return seen.size === actions.length ? keys : null;
}

export function loadPreferences() {
  try {
    const saved = localStorage.getItem("l2-next.shortcuts.v1");
    const keys = saved === null ? defaults : decode(saved);
    const raw = localStorage.getItem("l2-next.appearance.v1") ?? "11";
    const appearance = /^[01]{2}$/.test(raw) ? raw : "11";
    return { keys: keys ?? defaults, appearance,
      warning: !keys || raw !== appearance ? "Повреждённые настройки сброшены." : "" };
  } catch {
    return { keys: defaults, appearance: "11", warning: "Хранилище недоступно. Настройки действуют до перезагрузки." };
  }
}

export function save(group: "shortcuts" | "appearance", value: string) {
  try {
    localStorage.setItem("l2-next." + group + ".v1", value);
    return "Настройки сохранены";
  } catch {
    return "Хранилище недоступно. Настройки действуют до перезагрузки.";
  }
}

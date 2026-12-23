export const kinds = {
  model: "Модели",
  material: "Материалы",
  light: "Свет",
  camera: "Камеры",
} as const;
export type Kind = keyof typeof kinds;
export type Item = { id: string; name: string; kind: Kind };
export type WorkspaceInfo = { version: 1; mode: "preview"; scene: "sample"; items: Item[] };

export function parseWorkspace(data: unknown): WorkspaceInfo {
  const info = data as Partial<WorkspaceInfo> | null;
  if (info?.version !== 1 || info.mode !== "preview" || info.scene !== "sample" ||
      !Array.isArray(info.items)) throw Error("Несовместимая версия описания сцены");
  const ids = new Set<string>();
  for (const row of info.items) {
    if (!row || typeof row.name !== "string" || !row.name.trim() ||
        typeof row.id !== "string" || !row.id || ids.has(row.id) ||
        typeof row.kind !== "string" || !Object.hasOwn(kinds, row.kind)) {
      throw Error("Ошибка в описании элементов сцены");
    }
    ids.add(row.id);
  }
  if (!info.items.some(i => i.id === "cube" && i.kind === "model")) {
    throw Error("В тестовой сцене отсутствует куб");
  }
  return { version: info.version, mode: info.mode, scene: info.scene, items: info.items };
}

export async function getWorkspace(signal: AbortSignal) {
  const res = await fetch("/api/v1/workspace", { signal, cache: "no-store" });
  if (!res.ok) throw Error("Host вернул HTTP " + res.status);
  return parseWorkspace(await res.json());
}

export function matches(item: Item, kind: Kind | "all", search: string) {
  return (kind === "all" || item.kind === kind) &&
    item.name.toLowerCase().includes(search.trim().toLowerCase());
}

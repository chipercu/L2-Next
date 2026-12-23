export const kinds = {
  model: "Модели",
  material: "Материалы",
  light: "Свет",
  camera: "Камеры",
} as const;
export type Kind = keyof typeof kinds;
type Model = {
  id: string; name: string; path: string; bytes: number; modified: boolean;
  vertices: number; triangles: number; sections: number;
};
export type Item = { id: string; name: string; kind: Kind; model?: Model };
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

export function parseLibrary(data: unknown): Item[] {
  const result = data as { version?: number; models?: Model[] } | null;
  if (result?.version !== 1 || !Array.isArray(result.models)) throw Error("Неизвестная версия каталога");
  const ids = new Set<string>();
  return result.models.map(model => {
    if (!model || typeof model.id !== "string" || !/^[a-z0-9-]{1,64}$/.test(model.id) ||
        ids.has(model.id) || typeof model.name !== "string" || !model.name.trim() ||
        typeof model.path !== "string" || typeof model.modified !== "boolean" ||
        ![model.bytes, model.vertices, model.triangles, model.sections].every(n => Number.isSafeInteger(n) && n > 0)) {
      throw Error("Некорректное описание модели");
    }
    ids.add(model.id);
    return { id: "library:" + model.id, name: model.name, kind: "model", model };
  });
}

export async function getLibrary(signal: AbortSignal) {
  const response = await fetch("/api/v1/library", { signal, cache: "no-store" });
  if (!response.ok) throw Error("Библиотека · HTTP " + response.status);
  return parseLibrary(await response.json());
}

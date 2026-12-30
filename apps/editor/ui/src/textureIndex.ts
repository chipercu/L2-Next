import type { Texture } from "./api.ts";

// An unchanged poll should not invalidate every visible material preview.
export function reconcileTextures(current: Texture[], incoming: Texture[]): Texture[] {
  if (current.length !== incoming.length) return incoming;
  return current.every((a, i) => {
    const b = incoming[i];
    return a.id === b.id && a.digest === b.digest && a.path === b.path &&
      a.modified === b.modified && a.name === b.name && a.source === b.source;
  }) ? current : incoming;
}

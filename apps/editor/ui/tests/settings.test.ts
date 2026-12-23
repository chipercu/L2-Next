import test from "node:test";
import assert from "node:assert/strict";
import { assigned, chord, decode, defaults, encode } from "../src/settings.ts";

test("v1 settings survive reassignment, including moving F8", () => {
  const original = "rotate=F8\nreset=\ncolor=\nreload_css=Shift+K\nsettings=Ctrl+1\n";
  const keys = decode(original)!;
  assert.equal(assigned(keys, "F8"), "rotate");
  assert.equal(assigned(keys, ""), undefined);
  assert.equal(keys.focus, "F2");
  assert.equal(encode(keys), original + "layout=\nfocus=F2\n");
  assert.equal(decode(original.replace("rotate=F8", "rotate=F2"))!.focus, "");
  assert.deepEqual(decode(encode(defaults)), defaults);
});

test("reject missing, duplicated and invalid assignments", () => {
  const raw = encode(defaults);
  for (const bad of ["", raw + "rotate=\n", raw.replace("color=", "reset="),
    raw.replace("reset=", "reset=F8"), raw.replace("F8", "F13"),
    raw.replace("F8", "A=B"), raw.replace("F8", "Ctrl+Ctrl+K")]) {
    assert.equal(decode(bad), null);
  }
});

test("physical key mapping ignores auto-repeat and composition", () => {
  const e = { code: "KeyK", shiftKey: true, ctrlKey: true };
  assert.equal(chord(e), "Ctrl+Shift+K");
  assert.equal(chord({ ...e, repeat: true }), "");
  assert.equal(chord({ ...e, isComposing: true }), "");
  assert.equal(chord({ code: "Digit5", metaKey: true }), "Super+5");
  assert.equal(chord({ code: "AltLeft" }), "");
});

import { readFileSync } from "node:fs";
import { matches, parseWorkspace, parseLibrary } from "../src/api.ts";
import { layout } from "../src/layout.ts";

test("workspace accepts the exact host payload, validates version, kinds and ids", () => {
  const data = parseWorkspace(JSON.parse(readFileSync(new URL("../../protocol/workspace-v1.json", import.meta.url), "utf8")));
  assert.deepEqual(data.items.filter(i => matches(i, "material", " КУБ ")).map(i => i.id), ["cube-color"]);
  for (const changed of [null, { ...data, version: 2 }, { ...data, mode: "write" },
    { ...data, items: [] }, { ...data, items: [...data.items, data.items[0]] },
    { ...data, items: [...data.items, { id: "x", name: "x", kind: "__proto__" }] }]) {
    assert.throws(() => parseWorkspace(changed));
  }
});

test("layout respects the viewport, handles invalid preferences and tiny screens", () => {
  assert.deepEqual(layout({}, 1440, 900), { left: 258, right: 326, bottom: 216 });
  assert.deepEqual(layout({left: NaN, right: -1}, 1440, 900), layout({}, 1440, 900));
  assert.deepEqual(layout({}, 320, 280), {left: 0, right: 0, bottom: 0});
  for (const width of [600, 900, 1200, 1920]) {
    const current = layout({left: 9999, right: 9999, bottom: 9999}, width, 640);
    assert.ok(width - current.left - current.right >= 260);
    assert.ok(current.bottom <= 352);
  }
});

test("library models have independent identities and validated preview statistics", () => {
  const model = { id: "cube", name: "Box", path: "models/a.glb", bytes: 128, modified: false,
    vertices: 4, triangles: 2, sections: 1 };
  const parse = (...models: unknown[]) => parseLibrary({ version: 1, models });
  assert.deepEqual(parse(), []);
  assert.equal(parse(model)[0].id, "library:cube");
  assert.throws(() => parse(model, model));
  assert.throws(() => parse({ ...model, id: "../asset" }));
  assert.throws(() => parse({ ...model, triangles: 0 }));
});

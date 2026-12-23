import test from "node:test";
import assert from "node:assert/strict";
import { assigned, chord, decode, defaults, encode } from "../src/settings.ts";

test("v1 settings survive reassignment, including moving F8", () => {
  const original = "rotate=F8\nreset=\ncolor=\nreload_css=Shift+K\nsettings=Ctrl+1\n";
  const keys = decode(original)!;
  assert.equal(assigned(keys, "F8"), "rotate");
  assert.equal(assigned(keys, ""), undefined);
  assert.equal(encode(keys), original);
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

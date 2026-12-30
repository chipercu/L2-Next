import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readdirSync, rmSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { uiInputs, update } from "../build.mjs";

test("editor reuses one output, detects source and API changes, retries failures", t => {
  const dir = mkdtempSync(join(tmpdir(), "l2-build-"));
  t.after(() => rmSync(dir, {recursive:true, force:true}));
  const out = join(dir, "out");
  const js = join(out, "ui.js");
  mkdirSync(out);
  mkdirSync(join(dir, "src/panels"), { recursive: true });
  for (const f of ["src/panels/a.tsx", "package.json", "package-lock.json", "tsconfig.json", "out/editor.d.ts"])
    writeFileSync(join(dir, f), "original");
  const build = (action = () => writeFileSync(js, "built")) =>
    update(join(out, ".ui"), uiInputs(dir, out), [js], "test", action);
  assert.equal(build(), true);
  assert.equal(build(), false);
  writeFileSync(join(dir, "workspace.css"), "live");
  assert.equal(build(), false);
  writeFileSync(join(dir, "src/panels/a.tsx"), "changed");
  assert.equal(build(), true);
  writeFileSync(join(out, "editor.d.ts"), "new API");
  assert.throws(() => build(() => { throw Error("failed"); }), /failed/);
  assert.equal(build(), true);
  unlinkSync(js);
  assert.equal(build(), true);
  writeFileSync(js, "manual build");
  assert.equal(build(), true);
  assert.equal(build(), false);
  assert.deepEqual(readdirSync(out).sort(), [".ui", "editor.d.ts", "ui.js"]);
});

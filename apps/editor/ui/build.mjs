import { createHash } from "node:crypto";
import { existsSync, readFileSync, readdirSync, statSync, unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";

// Keep one stamp per step. A failed command must never certify partial outputs.
export function update(stamp, inputs, outputs, options, build) {
  const hash = createHash("sha256").update(JSON.stringify(options));
  for (const file of inputs) {
    const data = readFileSync(file);
    hash.update(JSON.stringify([file, data.length])).update(data);
  }
  const key = hash.digest("hex");
  const signature = () => JSON.stringify([key, ...outputs.map(file => {
    const {size, mtimeMs} = statSync(file);
    return [size, mtimeMs];
  })]);
  const complete = () => outputs.every(file => existsSync(file) && statSync(file).size > 0);
  if (complete() && existsSync(stamp) && readFileSync(stamp, "utf8") === signature()) return false;
  if (existsSync(stamp)) unlinkSync(stamp);
  build();
  if (!complete()) throw Error("Incomplete output for " + stamp);
  writeFileSync(stamp, signature());
  return true;
}

export function uiInputs(ui, out) {
  const src = join(ui, "src");
  const files = readdirSync(src, { recursive: true, withFileTypes: true })
    .filter(entry => entry.isFile()).map(entry => join(entry.parentPath, entry.name)).sort();
  return [...files, ...["package.json", "package-lock.json", "tsconfig.json"].map(f => join(ui, f)),
    join(out, "editor.d.ts")];
}

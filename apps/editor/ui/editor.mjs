import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync } from "node:fs";
import { createServer } from "node:net";
import { join, resolve } from "node:path";
import { uiInputs, update } from "./build.mjs";

const ui = import.meta.dirname;
const root = resolve(ui, "../../..");
const target = join(root, "target");
const out = join(target, "editor-web");
const wasm = join(target, "wasm32-unknown-unknown/web-dev/l2_editor_viewport.wasm");
const port = Number(process.env.L2_EDITOR_PORT ?? 8038);
const buildOnly = process.argv.includes("--build-only");

function run(command, args) {
  const result = spawnSync(command, args, { cwd: root, stdio: "inherit" });
  if (result.error) throw result.error;
  if (result.status !== 0) process.exit(result.status ?? 1);
}

// Reserve the actual loopback port during preparation, including concurrent launches.
const guard = createServer(socket => socket.destroy());
guard.on("error", err => {
  console.error(err.code === "EADDRINUSE" ? "Port " + port + " is busy. Stop the running Host before rebuilding." : err);
  process.exitCode = 1;
});
guard.listen(port, "127.0.0.1", () => {
  if (process.platform === "win32") {
    for (const name of ["debug", "web-dev", "wasm32-unknown-unknown"]) {
      const dir = join(target, name);
      if (existsSync(dir)) continue;
      mkdirSync(dir, { recursive: true });
      if (spawnSync("compact.exe", ["/C", "/Q", dir]).status !== 0)
        console.warn("NTFS compression unavailable for " + dir);
    }
  }
  run("cargo", ["web-editor"]);
  mkdirSync(out, { recursive: true });
  const bind = ["--target", "web", "--remove-name-section", "--remove-producers-section",
    "--out-dir", out, "--out-name", "editor", wasm];
  const generated = ["editor.js", "editor_bg.wasm", "editor.d.ts", "editor_bg.wasm.d.ts"];
  if (!update(join(out, ".bind"), [wasm], generated.map(f => join(out, f)), bind,
    () => run("wasm-bindgen", bind))) console.log("Reusing WASM bundle");
  if (!update(join(out, ".ui"), uiInputs(ui, out), [join(out, "ui.js")], process.version,
    () => run(process.execPath, [process.env.npm_execpath, "--prefix", ui, "run", "build"])))
    console.log("Reusing UI bundle");
  guard.close(() => {
    if (buildOnly) run("cargo", ["editor-host"]);
    else run("cargo", ["run", "--locked", "-p", "l2-editor", "--", "--web"]);
  });
});

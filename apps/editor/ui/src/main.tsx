import { useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { actions, assigned, chord, commands, defaults, encode, loadPreferences, save,
  type Action, type Bindings } from "./settings.ts";

type Viewport = typeof import("../../../../target/editor-web/editor.js");
const initial = { x: 0, angle: 0, amber: false };

async function start(): Promise<Viewport> {
  const gpu = (navigator as Navigator & {gpu?: { requestAdapter(): Promise<unknown> }}).gpu;
  if (!gpu || !await gpu.requestAdapter()) {
    throw Error("WebGPU is unavailable. Check your browser and graphics driver.");
  }
  const url = "./editor.js";
  const engine: Viewport = await import(url);
  await engine.default();
  engine.start_viewport();
  return engine;
}

function Position({ value, update }: { value: number; update: (x: number) => void }) {
  const [draft, setDraft] = useState<string | null>(null);
  function commit() {
    if (draft?.trim() && Number.isFinite(Number(draft))) {
      update(Math.max(-2, Math.min(2, Number(draft))));
    }
    setDraft(null);
  }
  return <>
    <label className="line">Position X
      <input type="number" min="-2" max="2" step="0.1" value={draft ?? value.toFixed(2)}
        onChange={e => setDraft(e.target.value)} onBlur={commit}
        onKeyDown={e => {
          if (e.key === "Enter") e.currentTarget.blur();
          if (e.key === "Escape") setDraft(null);
        }} />
    </label>
    <input aria-label="Drag Position X" type="range" min="-2" max="2" step="0.1"
      value={value} onChange={e => update(e.target.valueAsNumber)} />
    <div className="line scale"><span>−2</span><span>0</span><span>+2</span></div>
  </>;
}

function Workspace() {
  const [prefs] = useState(loadPreferences);
  const [keys, setKeys] = useState(prefs.keys);
  const [appearance, setAppearance] = useState(prefs.appearance);
  const [note, setNote] = useState(prefs.warning);
  const [section, setSection] = useState("Keymap");
  const [capture, setCapture] = useState<Action | null>(null);
  const modal = useRef<HTMLDialogElement>(null);
  const [scene, setScene] = useState(initial);
  const [engine, setEngine] = useState<Viewport>();
  const [error, setError] = useState("");

  useEffect(() => {
    start().then(setEngine).catch(e => setError(String(e)));
  }, []);
  useEffect(() => {
    engine?.set_preview(scene.x, scene.angle, scene.amber);
  }, [engine, scene]);

  function bind(next: Bindings) {
    setKeys(next);
    setCapture(null);
    setNote(save("shortcuts", encode(next)));
  }
  function cancel() {
    setCapture(null);
    setNote("");
  }
  function run(id: Action) {
    const dialog = modal.current!;
    if (dialog.open && id !== "settings") return;
    switch (id) {
      case "rotate": setScene(s => ({ ...s, angle: (s.angle + 30) % 360 })); break;
      case "reset": setScene(initial); break;
      case "color": setScene(s => ({ ...s, amber: !s.amber })); break;
      case "reload_css": {
        const link = document.querySelector<HTMLLinkElement>("#theme")!;
        link.href = link.href;
        break;
      }
      case "settings":
        if (dialog.open) { cancel(); dialog.close(); }
        else dialog.showModal();
    }
  }

  useEffect(() => {
    function handle(e: KeyboardEvent) {
      if (e.isComposing || e.repeat) return;
      if (modal.current?.open && e.code === "Escape") {
        e.preventDefault();
        if (capture) cancel();
        else run("settings");
        return;
      }
      if (e.target instanceof HTMLElement &&
          e.target.matches('input[type=number], textarea, [contenteditable=true]')) return;
      const key = chord(e);
      if (!key) return;
      const id = assigned(keys, key);
      if (capture) {
        e.preventDefault();
        if (id && id !== capture) setNote("Already used by " + commands[id]);
        else bind({ ...keys, [capture]: key });
      } else if (id && (!modal.current?.open || id === "settings")) {
        e.preventDefault();
        run(id);
      }
    }
    window.addEventListener("keydown", handle);
    return () => window.removeEventListener("keydown", handle);
  });

  function button(id: Action) {
    return <button data-command={id} onClick={() => run(id)}>
      {commands[id]}
      {appearance[0] === "1" && keys[id] && <kbd>{keys[id]}</kbd>}
    </button>;
  }

  return <>
    <header>
      <strong><i/>L2 NEXT</strong>
      <div className="tools">{button("rotate")}{button("reset")}</div>
      <div className="tools">{button("reload_css")}{button("settings")}</div>
    </header>
    <main>
      <div className="stage">
        <canvas id="viewport" aria-label="3D scene" />
        {!engine && <div role="status">{error || "Loading 3D scene…"}</div>}
      </div>
      <aside>
        <h2>Inspector</h2>
        <section>
          <h3><span className="cube">◇</span> Cube</h3>
          <Position value={scene.x} update={x => setScene(s => ({ ...s, x }))} />
          <div className="line">Rotation Y <output>{scene.angle}°</output></div>
        </section>
        <section>
          <h3>Material</h3>
          <div className="line">Base color
            <span className={scene.amber ? "amber" : "teal"}>{scene.amber ? "Amber" : "Teal"}</span>
          </div>
          {button("color")}
        </section>
      </aside>
    </main>
    {appearance[1] === "1" && <footer>Local preview <span>Changes are temporary</span></footer>}
    <dialog ref={modal} aria-labelledby="title" onCancel={e => { e.preventDefault(); capture ? cancel() : run("settings"); }}>
      <div className="line"><h2 id="title">Settings</h2>
        <button onClick={() => run("settings")}>Close</button></div>
      <nav>{["Appearance", "Keymap"].map(page =>
        <button key={page} aria-pressed={page === section}
          onClick={() => { cancel(); setSection(page); }}>{page}</button>)}</nav>
      {section === "Appearance" ? <>
        {["Show shortcut hints", "Show status bar"].map((title, i) =>
          <label className="line" key={title}>{title}
            <input type="checkbox" checked={appearance[i] === "1"} onChange={e => {
              const next = appearance.split("");
              next[i] = e.target.checked ? "1" : "0";
              setAppearance(next.join(""));
              setNote(save("appearance", next.join("")));
            }}/>
          </label>)}
      </> : <>
        <p>A–Z, 0–9 or F1–F12 with Ctrl, Alt, Shift or Super</p>
        {actions.map(id => <div className="binding" key={id}>
          {commands[id]}
          <button aria-label={"Set shortcut for " + commands[id]} onClick={() => {
            setCapture(id); setNote("Press a key or combination");
          }}>{capture === id ? "Listening…" : keys[id] || "Set shortcut"}</button>
          <button aria-label={"Clear " + commands[id]} onClick={() => bind({ ...keys, [id]: "" })}>Clear</button>
        </div>)}
        <div className="line">
          <button onClick={() => bind(defaults)}>Restore defaults</button>
          {capture && <button onClick={cancel}>Cancel recording</button>}
        </div>
      </>}
      <div role="status">{note}</div>
    </dialog>
  </>;
}

createRoot(document.getElementById("root")!).render(<Workspace />);

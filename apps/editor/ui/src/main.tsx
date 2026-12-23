import { getWorkspace, kinds, type Item } from "./api.ts";
import { Hierarchy, BottomPanel, pages, type Page, type Category, type Dock } from "./panels";
import { Icon, Logo } from "./icons";
import { usePanels } from "./grips";
import { useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { actions, assigned, chord, commands, defaults, encode, loadPreferences, save,
  type Action, type Bindings } from "./settings.ts";

type Viewport = typeof import("../../../../target/editor-web/editor.js");
const initial = { x: 0, angle: 0, amber: false };

async function start(): Promise<Viewport> {
  const gpu = (navigator as Navigator & {gpu?: { requestAdapter(): Promise<unknown> }}).gpu;
  if (!gpu || !await gpu.requestAdapter()) {
    throw Error("WebGPU недоступен. Проверьте браузер и видеодрайвер.");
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
    <label className="line">Позиция X
      <input type="number" min="-2" max="2" step="0.1" value={draft ?? value.toFixed(2)}
        onChange={e => setDraft(e.target.value)} onBlur={commit}
        onKeyDown={e => {
          if (e.key === "Enter") e.currentTarget.blur();
          if (e.key === "Escape") setDraft(null);
        }} />
    </label>
    <input aria-label="Изменить позицию X" type="range" min="-2" max="2" step="0.1"
      value={value} onChange={e => update(e.target.valueAsNumber)} />
    <div className="line scale"><span>−2</span><span>0</span><span>+2</span></div>
  </>;
}

function Workspace() {
  const [prefs] = useState(loadPreferences);
  const [keys, setKeys] = useState(prefs.keys);
  const [appearance, setAppearance] = useState(prefs.appearance);
  const [note, setNote] = useState(prefs.warning);
  const [section, setSection] = useState("Клавиши");
  const [capture, setCapture] = useState<Action | null>(null);
  const modal = useRef<HTMLDialogElement>(null);
  const [scene, setScene] = useState(initial);
  const [engine, setEngine] = useState<Viewport>();
  const [error, setError] = useState("");

  const panels = usePanels();
  const [focused, setFocused] = useState(false);
  const [page, setPage] = useState<Page>("world");
  const [tab, setTab] = useState<Dock>("assets");
  const [category, setCategory] = useState<Category>("all");
  const [query, setQuery] = useState("");
  const [items, setItems] = useState<Item[]>([]);
  const [selected, setSelected] = useState("cube");
  const [apiError, setApiError] = useState("");
  const [messages, setMessages] = useState<string[]>([]);
  const active = items.find(i => i.id === selected);
  const cube = active?.id === "cube";
  const paint = cube || active?.id === "cube-color";
  const log = (message: string) => setMessages(prev => [...prev.slice(-49), message]);

  function select(item: Item) {
    setSelected(item.id);
    if (page !== "world" && page !== item.kind) setPage("world");
  }
  function switchPage(next: Page) {
    const item = items.find(i => next === "world" ? i.id === "cube" : i.kind === next);
    if (!item) return;
    setPage(next);
    setSelected(item.id);
    setTab("assets");
    setCategory(item.kind === next ? item.kind : "all");
    setQuery("");
  }
  useEffect(() => {
    const request = new AbortController();
    getWorkspace(request.signal).then(info => {
      setItems(info.items);
      log("Host · Тестовая сцена, элементов: " + info.items.length);
    }).catch(e => {
      if (!request.signal.aborted) {
        setApiError(String(e));
        log(String(e));
      }
    });
    return () => request.abort();
  }, []);

  function allowed(id: Action) {
    if (id === "rotate" || id === "reset") return cube;
    if (id === "color") return paint;
    return true;
  }

  useEffect(() => {
    start().then(value => {
      setEngine(value);
      log("Bevy WASM · Запущен предпросмотр WebGPU");
    }).catch(e => { setError(String(e)); log(String(e)); });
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
    if (!allowed(id) || (dialog.open && id !== "settings")) return;
    log(commands[id]);
    switch (id) {
      case "focus": setFocused(v => !v); break;
      case "layout": panels.reset(); break;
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
          e.target.matches('input[type=number], input[type=search], textarea, [contenteditable=true]')) return;
      const key = chord(e);
      if (!key) return;
      const id = assigned(keys, key);
      if (capture) {
        e.preventDefault();
        if (id && id !== capture) setNote("Уже назначено команде " + commands[id]);
        else bind({ ...keys, [capture]: key });
      } else if (id && (!modal.current?.open || id === "settings")) {
        e.preventDefault();
        run(id);
      }
    }
    window.addEventListener("keydown", handle);
    return () => window.removeEventListener("keydown", handle);
  });

  function button(id: Action, compact = false) {
    const label = id === "focus" && focused ? "Показать панели" : commands[id];
    const hint = appearance[0] === "1" && keys[id];
    return <button data-command={id} onClick={() => run(id)} disabled={!allowed(id)}
      aria-label={label} title={label + (hint ? " · " + hint : "")}>
      <Icon name={id}/>{!compact && label}
      {hint && <kbd>{keys[id]}</kbd>}
    </button>;
  }

  const selection = { items, selected, select };
  return <>
    <div className={focused ? "workspace focused" : "workspace"} style={panels.style}>
      <header>
        <Logo/>
        <nav aria-label="Разделы">
          {(Object.keys(pages) as Page[]).map(id => {
            const available = id === "world" || items.some(item => item.kind === id);
            return <button key={id} data-page={id} aria-pressed={page === id}
              disabled={!available} onClick={() => switchPage(id)}
              title={available ? pages[id] : "В тестовой сцене нет данных раздела"}>
              <Icon name={id}/>{pages[id]}
            </button>;
          })}
        </nav>
        {button("settings", true)}{button("layout", true)}
      </header>
      <div className="tools">
        {button("rotate")}{button("reset")}
        <small>Тестовая сцена</small>
        <div className="spacer"/>
        {button("reload_css")}{button("focus")}
      </div>
      {panels.current.left > 0 && <Hierarchy {...selection} page={page}/>}
      {panels.grip("left", "Иерархия")}
      <main className="stage">
        <canvas id="viewport" aria-label="3D-сцена" />
        {!engine && <div role="status">{error || "Загрузка 3D-сцены…"}</div>}
        {focused && button("focus")}
      </main>
      {panels.grip("right", "Свойства")}
      <aside className="inspector">
        <h2>Свойства</h2>
        {apiError && <p role="alert">{apiError}</p>}
        {active && <section>
          <h3><Icon name={active.kind}/>{active.name}</h3>
          <small>{kinds[active.kind]} · {active.id}</small>
        </section>}
        {cube && <section>
          <h3>Трансформация</h3>
          <Position value={scene.x} update={x => setScene(s => ({ ...s, x }))} />
          <div className="line">Поворот Y <output>{scene.angle}°</output></div>
        </section>}
        {paint && <section>
          <h3>Материал</h3>
          <div className="line">Базовый цвет
            <span className={scene.amber ? "amber" : "teal"}>{scene.amber ? "Янтарный" : "Бирюзовый"}</span>
          </div>
          {button("color")}
        </section>}
        {active && !paint && <section>Только просмотр</section>}
      </aside>
      {panels.grip("bottom", "Нижняя панель")}
      <BottomPanel {...selection} tab={tab} setTab={setTab} query={query} setQuery={setQuery}
        category={category} setCategory={setCategory} messages={messages}/>
    </div>
    {!focused && appearance[1] === "1" && <footer>
      {apiError || panels.warning || "Локальный просмотр"} <span>Изменения временные</span>
    </footer>}
    <dialog ref={modal} aria-labelledby="title" onCancel={e => { e.preventDefault(); capture ? cancel() : run("settings"); }}>
      <div className="line"><h2 id="title">Настройки</h2>
        <button onClick={() => run("settings")}>Закрыть</button></div>
      <nav>{["Оформление", "Клавиши"].map(page =>
        <button key={page} aria-pressed={page === section}
          onClick={() => { cancel(); setSection(page); }}>{page}</button>)}</nav>
      {section === "Оформление" ? <>
        {["Подсказки сочетаний", "Строка состояния"].map((title, i) =>
          <label className="line" key={title}>{title}
            <input type="checkbox" checked={appearance[i] === "1"} onChange={e => {
              const next = appearance.split("");
              next[i] = e.target.checked ? "1" : "0";
              setAppearance(next.join(""));
              setNote(save("appearance", next.join("")));
            }}/>
          </label>)}
      </> : <>
        <p>A–Z, 0–9 или F1–F12 с Ctrl, Alt, Shift или Super</p>
        {actions.map(id => <div className="binding" key={id}>
          {commands[id]}
          <button aria-label={"Назначить сочетание для " + commands[id]} onClick={() => {
            setCapture(id); setNote("Нажмите клавишу или сочетание");
          }}>{capture === id ? "Ожидание…" : keys[id] || "Назначить"}</button>
          <button aria-label={"Очистить " + commands[id]} onClick={() => bind({ ...keys, [id]: "" })}>Очистить</button>
        </div>)}
        <div className="line">
          <button onClick={() => bind(defaults)}>По умолчанию</button>
          {capture && <button onClick={cancel}>Отменить запись</button>}
        </div>
      </>}
      <div role="status">{note}</div>
    </dialog>
  </>;
}

createRoot(document.getElementById("root")!).render(<Workspace />);

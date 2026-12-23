import { useEffect, useState } from "react";
import { kinds, matches, type Item, type Kind } from "./api.ts";
import { Icon } from "./icons";

export const pages = {
  world: "Мир", animation: "Анимации", material: "Материалы и текстуры",
  sound: "Звук", light: "Окружение", model: "Static Mesh",
};
export type Page = keyof typeof pages;
const docks = {
  assets: "Ресурсы", import: "Импорт", console: "Консоль",
  performance: "Производительность", startup: "Загрузка",
};
export type Dock = keyof typeof docks;
export type Category = "all" | Kind;

type Selection = {
  items: Item[]; selected: string;
  select: (item: Item) => void;
};
export function Hierarchy({ items, selected, select, page }: Selection & {page: Page}) {
  return <aside className="tree">
    <h2>{page === "world" ? "Иерархия мира" : pages[page]}</h2>
    <details open>
      <summary>{page === "model" ? "Библиотека моделей" : "Тестовая сцена"}</summary>
      {items.filter(row => page === "world" ? !row.model : page === row.kind).map(row =>
        <button key={row.id} aria-pressed={selected === row.id} onClick={() => select(row)}>
          <Icon name={row.kind}/>{row.name}
        </button>)}
    </details>
  </aside>;
}

function FrameIntervals() {
  const [ms, setMs] = useState<number>();
  useEffect(() => {
    let start = performance.now(), count = 0;
    function sample(now: number) {
      count++;
      if (now - start >= 1000) {
        setMs((now - start) / count);
        start = now;
        count = 0;
      }
      id = requestAnimationFrame(sample);
    }
    let id = requestAnimationFrame(sample);
    return () => cancelAnimationFrame(id);
  }, []);
  return <p>Средний интервал кадров браузера за последнюю секунду · {ms ? ms.toFixed(1) + " мс" : "замер…"}</p>;
}

function Transfers() {
  const resources = performance.getEntriesByType("resource") as PerformanceResourceTiming[];
  return <div className="log">{resources.filter(entry => new URL(entry.name).origin === location.origin)
    .map((entry, index) => <div key={index}>{new URL(entry.name).pathname} · {entry.duration.toFixed(0)} мс
      · {Math.round(entry.encodedBodySize / 1024)} КиБ</div>)}</div>;
}

type DockProps = Selection & {
  tab: Dock; setTab: (value: Dock) => void;
  category: Category; setCategory: (value: Category) => void;
  query: string; setQuery: (query: string) => void;
  messages: string[];
};
export function BottomPanel({ items, selected, select, tab, setTab,
  query, setQuery, category, setCategory, messages }: DockProps) {
  const shown = items.filter(i => matches(i, category, query));
  return <section className="dock">
    <nav aria-label="Нижняя панель">
      {(Object.keys(docks) as Dock[]).map(id => <button key={id} data-dock={id}
        disabled={id === "import"} title={id === "import" ? "Импорт ещё не подключён" : docks[id]}
        aria-pressed={tab === id} onClick={() => setTab(id)}>
        <Icon name={id}/>{docks[id]}
      </button>)}
    </nav>
    {tab === "assets" && <div className="catalog">
      <div className="groups">
        {(["all", ...Object.keys(kinds)] as Category[]).map(id => <button key={id}
          title={id === "all" ? "Все ресурсы" : kinds[id]} aria-pressed={category === id} onClick={() => setCategory(id)}>
          <Icon name={id === "all" ? "assets" : id}/>{id === "all" ? "Все ресурсы" : kinds[id]}
        </button>)}
      </div>
      <div className="assets">
        <div className="search">
          <Icon name="search"/>
          <input type="search" aria-label="Поиск ресурсов" placeholder="Поиск по имени"
            value={query} onChange={e => setQuery(e.target.value)}/>
          <small>{shown.length} из {items.length}</small>
        </div>
        <div className="cards">
          {shown.map(row => <button key={row.id} data-item={row.id} title={row.model?.path ?? row.name}
            aria-pressed={selected === row.id} onClick={() => select(row)}>
            {row.model && <small>GLB</small>}
            <Icon name={row.kind}/><span>{row.name}</span>
          </button>)}
          {!shown.length && <small>Ничего не найдено</small>}
        </div>
      </div>
    </div>}
    {tab === "console" && <div className="log">{messages.map((msg, i) => <div key={i}>{msg}</div>)}</div>}
    {tab === "performance" && <FrameIntervals/>}
    {tab === "startup" && <Transfers/>}
  </section>;
}

import {DataBrowser} from "./dataBrowser";
import {characterFrame,type CharacterData} from "./wardrobe";
import {frameCharacter,focusAt,zoomCharacter,type OrbitView} from "./characterCamera";
import {EffectStudio,type StudioSection} from "./effects";
import {SceneFps,useCreationBatch} from "./crowd";
import {Characters,characterBase,assembleSlots,type Assembly} from "./character";
import {DocumentMenu,type MenuPoint} from "./documentMenu";
import {useMeshDraft} from "./meshDraft";
import {SoundEditor} from "./sound";
import {isSound,surface,type Texture} from "./api";
import {Volume2} from "lucide-react";
import {MaterialDocument, NewMaterial} from "./materials";
import {useTextureDisplay} from "./textureDisplay";
import {SocketGizmo} from "./socketGizmo";
import {TextureDocument, useTextureIndex} from "./textures";
import { tr, initialLanguage } from "./locale.ts";
import { Button } from "./button";
import { ImportMeshes } from "./import";
import { Sources, type Inspection, request as hostRequest } from "./sources";
import { assetKey, isTexture, isMaterial, isModel, bindings, type Asset, parseLibrary, getLibrary, parent, type Library, type Model } from "./api";
import { MeshInspector,ModelView,PreviewStyles } from "./meshInspector";
import { BottomPanel, useLibraryView, type Dock } from "./panels";
import { Close, Header, Hierarchy, Inspector } from "./editor";
import { Box, CircleDot, Image as ImageIcon, Minimize2, Folder } from "lucide-react";
import { usePanels } from "./grips";
import { useEffect, useMemo, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { actions, assigned, chord, commands, defaults, encode, loadPreferences, save,
  type Action, type Bindings } from "./settings.ts";

type Viewport = typeof import("../../../../target/editor-web/editor.js");

async function start(): Promise<Viewport> {
  const gpu = (navigator as Navigator & {gpu?: { requestAdapter(): Promise<unknown> }}).gpu;
  if (!gpu || !await gpu.requestAdapter()) {
    throw Error(tr("WebGPU недоступен. Проверьте браузер и видеодрайвер."));
  }
  const url = "./editor.js";
  const engine: Viewport = await import(url);
  await engine.default();
  engine.start_viewport();
  return engine;
}


function useThumbnails(engine: Viewport | undefined, models: Model[],materials:Library["materials"]) {
  const [images, setImages] = useState<Record<string,string>>({});
  const rendered=useRef(new Map<string,Model>());
  const palette=useRef(materials);
  useEffect(() => {
    if (!engine || !models.length) return;
    if(palette.current!==materials){rendered.current.clear();palette.current=materials}
    const current=new Map(models.map(m=>[m.id,m]));
    for(const [id,model] of rendered.current)if(current.get(id)!==model)rendered.current.delete(id);
    const byId=new Map(models.filter(m=>!rendered.current.has(m.id)).map(m=>[m.id,m]));
    if(!byId.size)return;
    const visible=new Set<Element>();
    const observer=new IntersectionObserver(entries=>{
      for(const e of entries){
        if(e.isIntersecting&&e.target.isConnected)visible.add(e.target);else visible.delete(e.target);
      }
    });
    const observe=(node:Node,add:boolean)=>{
      if(!(node instanceof Element))return;
      const watch=(el:Element)=>{if(add)observer.observe(el);else{observer.unobserve(el);visible.delete(el)}};
      if(node.matches("[data-model-thumb]"))watch(node);
      node.querySelectorAll("[data-model-thumb]").forEach(watch);
    };
    const mutations=new MutationObserver(records=>{
      for(const r of records){
        r.removedNodes.forEach(n=>observe(n,false));
        r.addedNodes.forEach(n=>observe(n,true));
      }
    });
    let pending="", resume=0;
    const pause=()=>{resume=performance.now()+300};
    const move=(e:PointerEvent)=>{if(e.buttons)pause()};
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = 192;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    observe(document.body,true);
    mutations.observe(document.body,{subtree:true,childList:true});
    window.addEventListener("pointermove",move,true);
    window.addEventListener("wheel",pause,true);
    const timer = window.setInterval(() => {
      if(document.hidden||performance.now()<resume)return;
      if (!pending) {
        for(const el of visible){
          const model=byId.get(el.getAttribute("data-model-thumb")??"");
          if(!model)continue;
          if(engine.request_thumbnail(model.id,bindings(model,materials)))pending=model.id;
          break;
        }
        return;
      }
      const id=pending;
      const pixels = engine.take_thumbnail();
      if (!pixels) return;
      if (pixels.length === 192*192*4) {
        ctx.putImageData(new ImageData(new Uint8ClampedArray(pixels),192,192),0,0);
        const image = canvas.toDataURL();
        setImages(prev => ({ ...prev, [id]: image }));
      } else setImages(prev => ({ ...prev, [id]: "" }));
      rendered.current.set(id,byId.get(id)!);
      byId.delete(id);
      pending="";
      if(!byId.size)clearInterval(timer);
    }, 80);
    return () => {
      clearInterval(timer);
      observer.disconnect();mutations.disconnect();
      window.removeEventListener("pointermove",move,true);
      window.removeEventListener("wheel",pause,true);
      if (pending) {const drain=window.setInterval(()=>{if(engine.take_thumbnail())clearInterval(drain)},80);}
    };
  }, [engine, models,materials]);
  return images;
}

function applyLanguage(value:string){
  document.documentElement.lang=value;
  document.title="L2 Next · "+(value==="ru"?"Редактор":"Editor");
}
applyLanguage(initialLanguage());

function Workspace() {
  const [language,setLanguage]=useState(document.documentElement.lang);
  const [prefs] = useState(loadPreferences);
  const [keys, setKeys] = useState(prefs.keys);
  const [appearance, setAppearance] = useState(prefs.appearance);
  const [note, setNote] = useState(prefs.warning);
  const [section, setSection] = useState("Клавиши");
  const [capture, setCapture] = useState<Action | null>(null);
  const modal = useRef<HTMLDialogElement>(null);

  const [effectSection,effects]=useState<StudioSection>();
  const effectOpen=!!effectSection;
  const [engine, setEngine] = useState<Viewport>();
  const [error, setError] = useState("");
  const [focused, setFocused] = useState(false);
  const [large, expand] = useState(false);
  const [active, activate] = useState("");
  const [tabs, setTabs] = useState<Asset[]>([]);
  const [selection, select] = useState<Asset>();
  const [hidden, hide] = useState<string[]>([]);
  const close = (panel: string) => () => { expand(false); hide(v => [...v, panel]); };
  const show = (panel: string) => () => { expand(false); hide(v => v.filter(id => id !== panel)); };
  const [compact, setCompact] = useState(prefs.compact);
  const panels = usePanels(compact ? "world.compact" : "world");
  const below = panels.current.consoleHeight > 0 && !hidden.includes("right");
  const [tab, setTab] = useState<Dock>("Content Browser");
  const clipRevision=useRef(0);
  const [library, setLibrary] = useState<Library>({folders:[],models:[]});
  const [creating,create]=useState<boolean|Texture>(false);
  const [inspector,mount]=useState<HTMLElement|null>(null);

  const [neutral, setNeutral]=useState(false);
  const [importing, setImporting] = useState(false);
  const [inspection,inspect]=useState<Inspection>();
  const [tables,setTables]=useState(false);
  const [sources, setSources] = useState<"catalog"|"settings"|null>(null);
  const [loading, setLoading] = useState(true);
  const [modelState, setModelState] = useState("");
  const [apiError, setApiError] = useState("");
  const [messages, setMessages] = useState<string[]>([]);
  const log = (message: string) => setMessages(prev => [...prev.slice(-49), message]);
  const view = useLibraryView();
  const [person,showPerson]=useState<number>();
  const nextOutfit=useRef<import("./wardrobe").OutfitKind|"base">("base");
  const batch=useCreationBatch(person,showPerson,nextOutfit);
  const [dimensions,loadDimensions]=useState<CharacterData|null>();
  const [dimensionError,reportDimensions]=useState("");
  const [common,setCommon]=useState(true),[cylinder,setCylinder]=useState(false);
  const inWardrobe=person!==undefined;
  useEffect(()=>{
    if(!inWardrobe)return;
    let live=true;
    reportDimensions("");
    hostRequest<CharacterData|null>("characterData").then(data=>{if(live)loadDimensions(data)}).catch(e=>{if(live){loadDimensions(null);reportDimensions(String(e))}});
    return ()=>{live=false};
  },[inWardrobe,library]);
  const frame=useMemo(()=>characterFrame(dimensions,person,common),[dimensions,person,common]);
  const [pageAssets,showPage]=useState<Asset[]>([]);
  const openSerial=useRef(0);
  const catalogCache=useRef<{revision:string;data:Library}|null>(null);
  async function contextFor(ids:string[],profile?:number){
    const cached=catalogCache.current;
    const data=await hostRequest<Library & {catalogRevision:string;reuse?:boolean}>("libraryContext",{ids,profile,catalogRevision:cached?.revision});
    if(data.reuse){
      if(!cached||data.catalogRevision!==cached.revision)throw Error(tr("Invalid library revision"));
      return {...cached.data,...data};
    }
    parseLibrary(data);
    catalogCache.current={revision:data.catalogRevision,data:{...data,models:[],choices:[]}};
    return data;
  }
  const [readyPerson,markReady]=useState<number>();
  const needGraphs=pageAssets.some(a=>isModel(a)||isMaterial(a));
  const opened=tabs.filter(isModel).map(m=>m.id);
  const openIds=JSON.stringify(opened);
  const needLibrary=inWardrobe||tabs.length>0||!!creating||needGraphs;
  useEffect(()=>{
    if(!needLibrary||loading)return;
    let current=true;
    const ids=JSON.parse(openIds) as string[];
    const contextReady=library.materialSchema&&person===readyPerson&&ids.every(id=>library.models.some(m=>m.id===id&&!m.summary));
    if(contextReady)return;
    contextFor(ids,person).then(data=>{
      if(!current)return;
      const result=parseLibrary(data);
      setLibrary(prev=>({...result,folders:prev.folders}));
      markReady(person);setApiError("");
    }).catch(error=>{if(current){setApiError(String(error));showPerson(undefined)}});
    return ()=>{current=false};
  },[needLibrary,loading,openIds,person,library.folders]);
  const { images, error: textureError } = useTextureIndex(person!==undefined||
    !!creating || tabs.some(isMaterial) || pageAssets.some(isMaterial) ||
    tabs.some(isModel) || tabs.some(isTexture) || !!(selection && isTexture(selection))
  );
  function current(asset: Asset): Asset {
    if(isSound(asset))return library.sounds?.find(a=>a.id===asset.id)??asset;
    if (isModel(asset)) return library.models.find(m=>m.id===asset.id&&!m.summary) ?? asset;
    if (isMaterial(asset)) return library.materials?.find(m=>m.id===asset.id) ?? asset;
    return images.find(image => image.id === asset.id) ?? asset;
  }
  const documents = tabs.map(current);
  const doc = documents.find(asset => assetKey(asset) === active);
  const draft=useMeshDraft(doc&&isModel(doc)?doc:undefined,setLibrary);
  const baseModel=draft.edited(doc&&isModel(doc)?doc:undefined);
  const [level,setLevel]=useState("");
  const [autoLod,automatic]=useState(false);
  function selectManual(id:string){automatic(false);setLevel(id)}
  function followDistance(distance:number,enabled=autoLod){
    if(!enabled||!baseModel)return;
    const {original,distances}=baseModel.settings;
    let target=baseModel.id;
    distances.forEach((range,i)=>{
      const id=original[i]??baseModel.lods?.[i];
      if(range!==null&&id&&distance>=range&&library.models.some(m=>m.id===id))target=id;
    });
    setLevel(target);
  }

  const model=person!==undefined?(person===readyPerson?characterBase(library,person):undefined):draft.edited((baseModel?.settings?.skeletal_lods?.includes(level)||baseModel?.settings?.original.includes(level)||baseModel?.lods?.includes(level))?library.models.find(m=>m.id===level)??baseModel:baseModel);
  useEffect(()=>{setLevel("");automatic(false)},[baseModel?.id]);
  const [bone,pickBone]=useState(-1);
  const [bonesMode,setBonesMode]=useState(0);
  useEffect(()=>{pickBone(-1);setBonesMode(0)},[baseModel?.id]);
  const assigning=draft.busy;
  function saveSlot(material:string,target:number){
    if(!model||assigning)return;
    const assignments={...model.assignments};
    const originals={...model.original_slots};
    const graph=surface(material,library.materials??[],images,library.textureModes);
    if(material&&!graph)return;
    const slots=model.slots?.map((g,i)=>{
      if(model.slot_numbers?.[i]!==target)return g;
      if(!(target in originals))originals[target]=g;
      return graph?graph.graph:originals[target];
    });
    if(graph)assignments[target]=graph.ref;
    else {delete assignments[target];delete originals[target]}
    draft.change(model,{assignments,slots,original_slots:originals});
    setNeutral(false);
  }
  const [assembly,showAssembly]=useState<Assembly>();
  const activeAssembly=assembly&&model?.id===assembly.base?assembly:undefined;
  const hasSurface=!!model?.slots?.some(Boolean);
  const display=useTextureDisplay(library,setLibrary);
  const [clothWire,setClothWire]=useState(false);
  const modelBindings=useMemo(()=>{
    return bindings(activeAssembly&&model?{...model,slots:assembleSlots(activeAssembly.parts,library,images)}:display.preview(model),library.materials)
  },[activeAssembly,images,model?.slots,library.materials,display.drafts,library.textureModes]);
  const selected = selection && current(selection);
  const inspectedTexture=model||doc&&isSound(doc)?undefined:doc&&isTexture(doc)?doc:selected&&isTexture(selected)?selected:undefined;
  const pageModels=useMemo(()=>pageAssets.filter(isModel).map(card=>library.models.find(m=>m.id===card.id&&!m.summary)??card),[pageAssets,library.models]);
  const thumbnails = useThumbnails(engine, pageModels,library.materials);

  const problems = [
    apiError, textureError, error, modelState === "GLB preview failed" ? doc?.name + " · " + tr(modelState) : "",
    ...pageModels.filter(model => thumbnails[model.id] === "").map(model => "Thumbnail unavailable · " + model.path),
  ].filter(Boolean);
  const tasks = [
    loading && tr("Reading project…"),
    !engine && !error && tr("Starting WebGPU…"),

    modelState === "Loading…" && tr("Loading")+" " + doc?.name,
  ].filter(Boolean).join(" · ");
  const previousModel=useRef("");
  const [socketIndex,pick]=useState(-1);
  const [mode,tool]=useState(1);
  function pickSocket(i:number){pick(i);if(!mode)tool(1)}
  useEffect(()=>pick(-1),[baseModel?.id]);
  const socket=baseModel?.settings.sockets?.[socketIndex];
  const camera = useRef<OrbitView>({ yaw: 0, pitch: 0, distance: 0 });
  const viewport = useRef<HTMLCanvasElement>(null);
  const manualCamera = useRef(false);
  function frameWardrobe() {
    const canvas=viewport.current;
    if(!canvas || !canvas.clientHeight || !canvas.clientWidth)return;
    const panel=canvas.parentElement?.querySelector<HTMLElement>(".motion-panel");
    const slot=document.querySelector<HTMLElement>(".wi-stage .wi-slot");
    const side=slot ? slot.offsetWidth + canvas.clientWidth*0.02 + 8 : 0;
    const v=frameCharacter(canvas.clientWidth,canvas.clientHeight,(panel?.offsetHeight || 44)+16,side);
    camera.current={...v,frameHeight:frame?.height};
    engine?.orbit(v.yaw,v.pitch,v.distance,v.focus);
  }
  useEffect(()=>{
    const canvas=viewport.current;
    if(person===undefined || !canvas || !engine)return;
    const observer=new ResizeObserver(()=>{if(!manualCamera.current)frameWardrobe()});
    observer.observe(canvas);
    const panel=canvas.parentElement?.querySelector(".motion-panel");
    if(panel)observer.observe(panel);
    return ()=>observer.disconnect();
  },[person,engine,model?.id,frame?.height]);
  function fitEffect(separation?:number){
    const yaw=separation===undefined?0.45:0.24;
    const distance=separation===undefined?2.1:Math.max(1.15,0.92+separation*0.009);
    const pitch=separation===undefined?0.23:0.18;
    camera.current={yaw,pitch,distance};
    engine?.orbit(yaw,pitch,distance);
  }
  function fit() {
    manualCamera.current=false;
    if(person!==undefined){frameWardrobe();return}
    const yaw = Math.atan2(2.8, 4.2);
    const pitch = Math.atan2(2.4, Math.hypot(2.8,4.2));
    const distance = Math.hypot(2.8,2.4,4.2);
    camera.current = { yaw, pitch, distance };
    engine?.orbit(yaw, pitch, distance);followDistance(distance);
  }
  const [menuPoint,setMenuPoint]=useState<MenuPoint>();
  const soundChanges=useRef({dirty:false,busy:false});
  function open(asset: Asset) {
    const serial=++openSerial.current;
    if(isModel(asset)&&asset.summary){
      const ids=Array.from(new Set([...opened,asset.id]));
      contextFor(ids).then(data=>{
        if(serial!==openSerial.current)return;
        const context=parseLibrary(data);
        const full=context.models.find(m=>m.id===asset.id&&!m.summary);
        if(!full)throw Error(tr("Unknown model"));
        setLibrary(prev=>({...context,folders:prev.folders}));
        setApiError("");open(full);
      }).catch(e=>{if(serial===openSerial.current)setApiError(String(e))});
      return;
    }
    if(doc&&isSound(doc)&&assetKey(doc)!==assetKey(asset)&&!allowClose([doc]))return;
    if(isMaterial(asset)){show("right")();setFocused(false)}
    const key = assetKey(asset);
    setTabs(prev => prev.some(item => assetKey(item) === key) ? prev : [...prev, asset]);
    activate(key);
    select(asset);
    view.opened(key);
    expand(false);
  }
  const dirtyMaterials=useRef(new Set<string>());
  const savingMaterials=useRef(new Set<string>());
  function allowClose(items:Asset[]){
    const en=document.documentElement.lang==="en";
    const pending=items.some(a=>isMaterial(a)?savingMaterials.current.has(a.id):
      isTexture(a)?display.busy===a.id:isModel(a)?draft.busy&&draft.dirty(a.id):
      active===assetKey(a)&&soundChanges.current.busy);
    if(pending){alert(en?"Saving in progress. Please wait.":"Идёт сохранение. Дождитесь завершения.");return false}
    const dirty=items.filter(a=>isMaterial(a)?dirtyMaterials.current.has(a.id):
      isTexture(a)?display.drafts[a.id]:isModel(a)?draft.dirty(a.id):
      active===assetKey(a)&&soundChanges.current.dirty);
    return !dirty.length||confirm((en?"Discard unsaved changes?":"Сбросить несохранённые изменения?")+"\n\n"+dirty.map(a=>a.name).join("\n"));
  }
  function closeDocuments(items:Asset[]){
    if(!items.length||!allowClose(items))return;
    const keys=new Set(items.map(assetKey));
    for(const a of items){
      if(isTexture(a)&&display.drafts[a.id])display.discard(a.id);
      if(isModel(a)&&draft.dirty(a.id))draft.discard(a.id);
      if(isMaterial(a))dirtyMaterials.current.delete(a.id);
    }
    const rest=tabs.filter(a=>!keys.has(assetKey(a)));
    setTabs(rest);
    if(keys.has(active)){
      const i=documents.findIndex(a=>assetKey(a)===active);
      const next=documents.slice(i+1).find(a=>!keys.has(assetKey(a)))??rest.at(-1);
      activate(next?assetKey(next):"");
      select(next);
    }else if(selection&&keys.has(assetKey(selection)))select(doc);
  }
  function closeDocument(asset:Asset){closeDocuments([asset])}
  useEffect(() => {
    const request = new AbortController();
    getLibrary(request.signal).then(result => {
      setLibrary(result);
      log("Host · " + (result.modelCount??result.models.length) + " "+tr("models"));
    }).catch(e => {
      if (!request.signal.aborted) { setApiError(String(e)); log(String(e)); }
    }).finally(() => setLoading(false));
    return () => request.abort();
  }, []);
  useEffect(() => {
    start().then(value => {
      setEngine(value);
      log("Bevy · WebGPU");
    }).catch(e => { setError(String(e)); log(String(e)); });
  }, []);
  useEffect(() => {
    if (!engine) return;
    if(effectOpen){
      const saved=camera.current;
      engine.preview_model("","[]","{}");
      fitEffect();
      return ()=>{
        engine.close_effect_scene();
        camera.current=saved;
        engine.orbit(saved.yaw,saved.pitch,saved.distance,saved.focus);
      };
    }
    if(inspection&&person===undefined){
      const saved=camera.current;
      fit();
      if(!engine.preview_model(inspection.id,inspection.slots,"{}"))engine.preview_model(inspection.id,"[]","{}");
      return ()=>{camera.current=saved;engine.orbit(saved.yaw,saved.pitch,saved.distance)};
    }
    const slots=neutral&&person===undefined?"[]":clothWire&&activeAssembly
       ? JSON.stringify(JSON.parse(modelBindings).map((slot:{cloth?:boolean}|null)=>slot?.cloth?{...slot,wireframe:true}:slot))
       : modelBindings;
    const rendered=JSON.parse(slots) as ({plan:{partial:boolean;fallback?:boolean}}|null)[];
    const id=activeAssembly?.skin?.id??model?.id??"";
    const clips=JSON.stringify(Object.fromEntries(Object.keys(library.textureAnimations??{}).map(id=>[id,String(clipRevision.current)])));
    const shown=frame?engine.preview_character(id,slots,clips,frame.height,cylinder?frame.radius:0,frame.half):engine.preview_model(id,slots,clips);
    if (!shown) { setModelState(document.documentElement.lang==="en"?"Cannot preview this model or animated material":"Не удалось открыть модель или анимированный материал"); return; }
    if (!model) { previousModel.current="";setModelState(""); return; }
    const viewId=person===undefined?(baseModel?.id??model.id):"character:"+person+":"+frame?.height;
    if (previousModel.current !== viewId) fit();
    previousModel.current=viewId;
    setModelState("Loading…");
    const start = performance.now();
    const timer = window.setInterval(() => {
      const state = engine.preview_status();
      if (state === 1 && performance.now() - start < 15000) return;
      clearInterval(timer);
      const result = state === 5 ? "Limited projection" : state === 4 ? "Missing UV1, showing UV0" : state !== 2 ? "GLB preview failed" : neutral || !hasSurface
        ? "Neutral material" : rendered.some((s,i)=>!s&&model.slots?.[i]) ? "Partial materials" : rendered.some(s=>s?.plan.fallback) ? "Using fallback" : rendered.some(s=>s?.plan.partial) ? "Partial surface preview" : "Original materials";
      setModelState(result);
      log(model.name + " · " + tr(result));
    }, 100);
    return () => clearInterval(timer);
  }, [engine, effectOpen, inspection, person, frame,cylinder,activeAssembly, model?.id, modelBindings,clothWire, neutral, library.materials,library.textureAnimations]);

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
    if ((dialog.open && id !== "settings")) return;
    log(tr(commands[id]));
    switch (id) {
      case "sources": setSources("settings"); break;
      case "catalog": setSources("catalog"); break;
      case "focus": setFocused(v => !v); break;
      case "layout": expand(false); hide([]); panels.reset(); break;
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
      if(document.querySelector(".characters-view,.effect-studio"))return;
      if (document.querySelector(".mesh-import[open],.source-window[open]")) return;
      if (e.isComposing || e.repeat) return;
      if (modal.current?.open && e.code === "Escape") {
        e.preventDefault();
        if (capture) cancel();
        else run("settings");
        return;
      }
      if (e.target instanceof HTMLElement &&
          e.target.matches('input, select, textarea, [contenteditable=true]')) return;
      const key = chord(e);
      if (!key) return;
      const id = assigned(keys, key);
      if (capture) {
        e.preventDefault();
        if (id && id !== capture) setNote(tr("Already assigned to")+" " + tr(commands[id]));
        else bind({ ...keys, [capture]: key });
      } else if (id && (!modal.current?.open || id === "settings")) {
        e.preventDefault();
        run(id);
      }
    }
    window.addEventListener("keydown", handle);
    return () => window.removeEventListener("keydown", handle);
  });


  function bottom(id: Dock) {
    show("bottom")();
    setTab(id);
  }
  const menus = {
    File: {"Content Browser": () => bottom("Content Browser"), "Close document": doc ? () => closeDocument(doc) : undefined},
    Edit: {Undo: doc&&isMaterial(doc)?()=>inspector?.querySelector<HTMLButtonElement>('[data-history="undo"]')?.click():undefined, Redo: doc&&isMaterial(doc)?()=>inspector?.querySelector<HTMLButtonElement>('[data-history="redo"]')?.click():undefined},
    View: {"Toggle focus": () => run("focus"), "Reload CSS": () => run("reload_css")},
    Tools: {[language==="en"?"Effects":"Эффекты"]:()=>effects("effects"),[language==="en"?"Skills":"Скиллы"]:()=>effects("skills"),[language==="en"?"Project data":"Данные проекта"]:()=>setTables(true),[document.documentElement.lang==="en"?"Characters":"Персонажи"]:()=>showPerson(3),"Source settings": () => run("sources"), "Source Catalog": () => run("catalog"), "Static Mesh · local": () => setImporting(true)},
    Build: {"Build sound library":(library.soundCount??library.sounds?.length)?async()=>{
      try {const r=await hostRequest<{path:string;sounds:number;files:number}>("packSounds");log(r.path+" · "+r.sounds+" / "+r.files)}
      catch(e){log(String(e))}bottom("Console")
    }:undefined,"Build inspection scene": model&&!neutral?async()=>{
      try{
        const slots=JSON.parse(modelBindings);
        if(slots.some((s:unknown,i:number)=>!s&&model.slots?.[i]))throw Error(tr("Partial materials"));
        const levels:Record<string,unknown>={};
        for(const key of new Set([...model.settings.original,...(model.lods??[])])){
          if(!key||key===model.id)continue;
          const target=library.models.find(m=>m.id===key);
          if(!target)throw Error("Missing LOD "+key);
          levels[key]=JSON.parse(bindings(target,library.materials));
        }
        const r=await hostRequest<{path:string}>("packScene",{model:model.id,slots,levels});
        log(r.path)
      }catch(e){log(String(e))}
      bottom("Console")
    }:undefined},
    Window: {Hierarchy: show("left"), Inspector: show("right"), "Content Browser": () => bottom("Content Browser"),
      Console: () => bottom("Console"), "Reset Layout": () => run("layout")},
    Help: {"Editor shortcuts": () => { setSection("Клавиши"); run("settings"); }},
  };
  return <>
    <div className={["workspace", !compact && "comfortable", focused && "focused", large && "large", ...hidden.map(id => "hide-" + id)].filter(Boolean).join(" ")}
      style={panels.style} lang={language}>
      <Header mode={mode} tool={socket&&!assigning?tool:undefined} menus={menus} settings={() => run("settings")}/>
      {panels.current.left > 0 && <Hierarchy close={close("left")}/>}
      {panels.grip("left", "Hierarchy")}
      <main className="stage">
 {batch.overlay}
 {effectSection&&engine&&<EffectStudio section={effectSection} engine={engine} fit={fitEffect} close={()=>effects(undefined)}/>}

 {person!==undefined&&readyPerson===person&&<Characters batch={batch} nextOutfit={nextOutfit} wire={setClothWire} {...{engine,camera,dimensions,dimensionError,frame,common,setCommon,cylinder,setCylinder}} key={person+"-"+(batch.job?.kind??"")} index={person} choose={showPerson} library={library} images={images} show={showAssembly} exit={()=>{showAssembly(undefined);showPerson(undefined)}}/>}
        {menuPoint&&<DocumentMenu point={menuPoint} documents={documents} dismiss={()=>setMenuPoint(undefined)} close={closeDocuments}/>}
        <nav className="documents" aria-label={tr("Documents")}>
 <Button title={document.documentElement.lang==="en"?"Character preview":"Примерка персонажа"} onClick={()=>showPerson(3)}>{document.documentElement.lang==="en"?"Characters":"Персонажи"}</Button>
 <Button onClick={()=>effects("effects")}>{language==="en"?"Effects":"Эффекты"}</Button>
 <Button onClick={()=>effects("skills")}>{language==="en"?"Skills":"Скиллы"}</Button>
          {!documents.length && <span>{tr("No open documents")}</span>}
          {documents.map(asset => <div key={assetKey(asset)} onContextMenu={e=>{
            e.preventDefault();e.stopPropagation();
            setMenuPoint({key:assetKey(asset),x:e.clientX,y:e.clientY});
          }} className={doc === asset ? "current" : ""}>
            <Button onClick={() => open(asset)} title={asset.path} aria-pressed={doc === asset}>
              {(isModel(asset)&&draft.dirty(asset.id))||(isTexture(asset)&&display.drafts[asset.id])?"● ":""}{isSound(asset)?<Volume2/>:isTexture(asset) ? <ImageIcon/> : isMaterial(asset) ? <CircleDot/> : <Box/>}{asset.name}
            </Button>
            <Close name={asset.name} close={() => closeDocument(asset)}/>
          </div>)}
        </nav>
        <div className="surface"><PreviewStyles/>
          {(model||effectOpen)&&engine&&<SceneFps engine={engine}/>}
          <canvas ref={viewport} id="viewport" aria-label={tr("3D scene")} style={{visibility: model||effectOpen ? "visible" : "hidden"}}
            onPointerDown={e => {
              if (e.isPrimary && e.button === 0) e.currentTarget.setPointerCapture(e.pointerId);
            }}
            onPointerMove={e => {
              if (!e.currentTarget.hasPointerCapture(e.pointerId)) return;
              const v = camera.current;
              manualCamera.current=true;
              if(person!==undefined && e.shiftKey){
                v.focus=focusAt(v,e.movementY*v.distance/Math.max(1,e.currentTarget.clientHeight));
              }else{
                v.yaw -= e.movementX * .008;
                v.pitch = Math.min(1.54, Math.max(-1.54, v.pitch + e.movementY * .008));
              }
              engine?.orbit(v.yaw,v.pitch,v.distance,v.focus);
            }}
            onWheel={e => {
              const previous=camera.current;
              const distance=Math.max(1, Math.min(25, previous.distance*Math.exp(e.deltaY * .001)));
              manualCamera.current=true;
              if(person!==undefined){
                const rect=e.currentTarget.getBoundingClientRect();
                camera.current=zoomCharacter(previous,distance,(e.clientY-rect.top)/Math.max(1,rect.height));
              }else{
                previous.distance=distance;
                if(!effectOpen)followDistance(distance);
              }
              const v=camera.current;
              engine?.orbit(v.yaw,v.pitch,v.distance,v.focus);
            }}/>
          {person===undefined&&socket&&baseModel&&model&&mode>0&&!assigning&&!inspection&&<SocketGizmo key={"socket:"+model.id} id={model.id} camera={camera} socket={socket} mode={mode} bone={socket.bone?model.bones?.indexOf(socket.bone)??-1:-1} update={value=>draft.change(baseModel,{settings:{...baseModel.settings,sockets:baseModel.settings.sockets!.map((s,i)=>i===socketIndex?value:s)}})}/>}
          {documents.filter(isMaterial).map(m=><MaterialDocument key={m.id} material={m} active={doc===m}
            images={images} engine={engine} saved={setLibrary} inspector={inspector} library={library} open={open}
            removed={()=>{dirtyMaterials.current.delete(m.id);savingMaterials.current.delete(m.id);closeDocument(m)}} dirty={dirtyMaterials.current} saving={savingMaterials.current}/>)}
          {!effectOpen&&model&&!!model.bones?.length&&<ModelView readonly={person!==undefined} avatar={activeAssembly?.skin} {...{camera,bone,bonesMode,setBonesMode,pickBone}} key={"view:"+person+model.id} base={baseModel??model} {...{model,engine,library}}/>}
          {model&&<div className="model-save">
            <Button title={tr("Save model changes")} disabled={assigning||!baseModel||!draft.dirty(baseModel.id)} onClick={()=>void draft.save()}>{tr("Save")}</Button>
            {draft.error&&<small role="alert">{draft.error}</small>}
          </div>}
          {model&&hasSurface && <Button className="material-toggle" aria-pressed={!neutral} onClick={()=>setNeutral(!neutral)}><CircleDot/>{tr(neutral?"Neutral material":"Original materials")}</Button>}
          {documents.filter(isTexture).map(image =>
            <TextureDocument clip={library.textureAnimations?.[image.id]} images={images} saved={lib=>{clipRevision.current++;setLibrary(lib)}} key={assetKey(image)} image={image} active={image === doc}/>)}
          {model && <Button className="fit" onClick={fit} title={person===undefined?tr("Drag to orbit · Scroll to zoom"):tr("Scroll to zoom at cursor · Shift + drag to move vertically")}>{tr("Fit")}</Button>}
          {doc&&isSound(doc)&&<div style={{position:"absolute",inset:0,display:"flex",overflow:"auto"}}><SoundEditor changes={soundChanges} key={doc.id} sound={doc} save={async settings=>{const r=await hostRequest<Library>("saveSound",{id:doc.id,previous:doc.settings,settings});setLibrary(parseLibrary(r))}}/></div>}
          {!doc&&person===undefined ? <div className="empty"><Folder/>{tr("Open a model or texture in Content Browser")}</div> :
            model && (!hasSurface || !["Original materials","Neutral material"].includes(modelState)) && <div className="preview-status" role="status">{error || tr(modelState) || tr("Starting WebGPU…")}</div>}
          {focused && <Button data-command="focus" onClick={() => run("focus")}><Minimize2/>{tr("Show panels")}</Button>}
        </div>
      </main>
      {panels.grip("right", "Inspector")}
      {doc&&isMaterial(doc)?<aside className="inspector ue-inspector" ref={mount}/>:<Inspector asset={model??inspectedTexture??(doc&&isSound(doc)?doc:selected)} children={<>{inspectedTexture&&display.panel(inspectedTexture)}{person===undefined&&model&&baseModel&&<MeshInspector key={baseModel.id} bone={bone} pickBone={i=>{pickBone(i);if(i>=0&&!bonesMode)setBonesMode(1)}} sampleControls={<div>
            {!neutral&&JSON.parse(modelBindings).some((s:{triggered?:boolean}|null)=>s?.triggered)&&<Button onClick={()=>engine?.trigger_material()}>{tr("Trigger")}</Button>}
          </div>} {...{socketIndex,pickSocket,engine,images,library,model,base:baseModel,editSettings:(settings:Model["settings"])=>draft.change(baseModel,{settings}),dirty:draft.dirty(baseModel.id),autoLod,toggleLod:(on:boolean)=>{automatic(on);followDistance(camera.current.distance,on)},setLevel:selectManual,setLibrary,saveSlot,assigning,open}}/>}</>} materials={library.materials} open={open} close={close("right")} reveal={() => {
        if (model||doc||selected) { view.visit(parent((model??doc??selected)!.path)); bottom("Content Browser"); }
      }}/> }
      {panels.grip("bottom", "Bottom panels")}
      {below && panels.grip("consoleHeight", "Console height")}
      <BottomPanel engine={engine} tab={tab} setTab={setTab} below={below} move={next => {
        show("right")(); show("bottom")(); panels.moveConsole(next);
        if (!next) setTab("Console");
        else if (tab === "Console") setTab("Content Browser");
      }} messages={messages} error={problems.join(" · ")} tasks={tasks} libraryError={apiError || textureError} loading={loading}
        showPage={showPage} createMaterial={t=>create(t??true)} images={images} openCatalog={()=>run("catalog")} {...library} thumbnails={thumbnails} view={view} selected={selected} select={asset=>{if(asset&&isModel(asset))open(asset);else select(asset)}} open={open}
        close={close("bottom")} large={large} expand={() => expand(v => !v)}/>
    </div>
    {!focused && appearance[1] === "1" && <footer>
      <i/>{panels.warning || apiError || error || (loading ? tr("Reading project…") : tr("Content")+" · "+tr("models")+" · "+(library.modelCount??library.models.length))}
      <span>{selected?.name ?? tr("No selection")}</span>
    </footer>}
    {creating&&<NewMaterial library={library} texture={creating===true?undefined:creating} folder={creating===true?view.folder:"materials"} close={()=>create(false)} created={(l,m)=>{setLibrary(l);create(false);open(m)}}/>}
    {tables&&<DataBrowser close={()=>setTables(false)}/>}
    {sources && <Sources inspect={inspect} engine={engine} imported={async()=>{
      const next=await getLibrary(new AbortController().signal);
      setLibrary(next);setNeutral(false);
      log(tr("Imported")+" - "+tr("Source Catalog"));
      bottom("Content Browser");
    }} initial={sources} close={()=>{
      setSources(null);
      getLibrary(new AbortController().signal).then(next=>setLibrary(old=>({...old,folders:next.folders}))).catch(e=>setApiError(String(e)));
    }}/>}
    {importing && <ImportMeshes close={()=>setImporting(false)} imported={async count=>{
      const next = await getLibrary(new AbortController().signal);
      setLibrary(next);
      setApiError("");
      view.visit("models");
      bottom("Content Browser");
      log(tr("Imported")+" · "+count+" "+tr("Static Mesh"));
    }}/>}
    <dialog ref={modal} aria-labelledby="title" onCancel={e => { e.preventDefault(); capture ? cancel() : run("settings"); }}>
      <div className="line"><h2 id="title">{tr("Настройки")}</h2>
        <Button onClick={() => run("settings")}>{tr("Закрыть")}</Button></div>
      <label className="line">{tr("Language")}
        <select title={tr("Change interface language")} value={language} onChange={e=>{
          const value=e.currentTarget.value;
          applyLanguage(value);
          setLanguage(value);
          setNote(save("language",value));
        }}>
          <option value="ru">Русский</option><option value="en">English</option>
        </select></label>
      <nav>{["Оформление", "Клавиши"].map(page =>
        <Button key={page} aria-pressed={page === section}
          onClick={() => { cancel(); setSection(page); }}>{tr(page)}</Button>)}</nav>
      {section === "Оформление" ? <>
        <label className="line">{tr("Compact interface")}
          <input title={tr("Change panel density")} type="checkbox" checked={compact} onChange={e => {
            setCompact(e.target.checked);
            setNote(save("compact", e.target.checked ? "1" : "0"));
          }}/>
        </label>
        {["Подсказки сочетаний", "Строка состояния"].map((title, i) =>
          <label className="line" key={tr(title)}>{tr(title)}
            <input title={tr(title)} type="checkbox" checked={appearance[i] === "1"} onChange={e => {
              const next = appearance.split("");
              next[i] = e.target.checked ? "1" : "0";
              setAppearance(next.join(""));
              setNote(save("appearance", next.join("")));
            }}/>
          </label>)}
      </> : <>
        <p>{tr("A–Z, 0–9 или F1–F12 с Ctrl, Alt, Shift или Super")}</p>
        {actions.map(id => <div className="binding" key={id}>
          {tr(commands[id])}
          <Button aria-label={tr("Assign shortcut for")+" " + tr(commands[id])} onClick={() => {
            setCapture(id); setNote("Нажмите клавишу или сочетание");
          }}>{capture === id ? tr("Ожидание…") : keys[id] || tr("Назначить")}</Button>
          <Button aria-label={tr("Clear")+" " + tr(commands[id])} onClick={() => bind({ ...keys, [id]: "" })}>{tr("Очистить")}</Button>
        </div>)}
        <div className="line">
          <Button onClick={() => bind(defaults)}>{tr("По умолчанию")}</Button>
          {capture && <Button onClick={cancel}>{tr("Отменить запись")}</Button>}
        </div>
      </>}
      <div role="status">{tr(note)}</div>
    </dialog>
  </>;
}

createRoot(document.getElementById("root")!).render(<Workspace />);

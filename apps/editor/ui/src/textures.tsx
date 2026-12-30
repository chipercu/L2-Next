import { reconcileTextures } from "./textureIndex";
import {ZoomView} from "./zoomView";
import {useEffect,useRef,useState} from "react";
import {tr} from "./locale.ts";
import {Button} from "./button";
import {request,type Pick} from "./sources";

import { textureUrl, type Texture } from "./api";

export function useTextureIndex(enabled: boolean) {
  const [images, setImages] = useState<Texture[]>([]);
  const [error, fail] = useState("");
  useEffect(() => {
    if (!enabled) return;
    let live = true;
    let timer: number;
    let cursor="";
    async function update() {
      try {
        const reply=await request<{cursor:string;rows?:Texture[]}>("textureSnapshot",{cursor});
        if(live){
          cursor=reply.cursor;
          const rows=reply.rows;
          if(rows)setImages(current=>reconcileTextures(current,rows));
          fail("");
        }
      } catch (e) { if (live) fail(String(e)); }
      if (live) timer = window.setTimeout(update, 1500);
    }
    void update();
    return () => { live = false; clearTimeout(timer); };
  }, [enabled]);
  return {images, error};
}
type Frame={format:string;w:number;h:number;pixels:Uint8Array};
type Plan=Frame&{path:string;levels:number;state:"same"|"new"|"conflict";token:string};

function Preview({item,channel,tools}:{item:Texture;channel:string;tools:import('react').ReactNode}){
 const canvas=useRef<HTMLCanvasElement>(null);
 const [error,fail]=useState(false);
 const [[w,h],size]=useState([0,0]);
 useEffect(()=>{
  const el=canvas.current!;
  const ctx=el.getContext("2d")!;
  let live=true;
  const img=new Image();
  fail(false);
  img.onload=()=>{
   if(!live)return;
   if(img.width*img.height>4194304){fail(true);return}
   el.width=img.width;el.height=img.height;
   size([img.width,img.height]);
   ctx.drawImage(img,0,0);
   if(channel==="RGBA")return;
   const out=ctx.getImageData(0,0,img.width,img.height);
   for(let i=0;i<out.data.length;i+=4){
    const pos=i+"RGBA".indexOf(channel);
    const v=out.data[pos];
    out.data.set([v,v,v,255],i)
   }
   ctx.putImageData(out,0,0)
  };
  img.onerror=()=>{if(live)fail(true)};
  img.src=textureUrl(item);
  return ()=>{live=false}
 },[item.id,item.digest,channel]);
 return <ZoomView kind="tx-image" width={w} height={h} tools={tools}>
   {error && <span role="alert">{tr("Invalid PNG")}</span>}
   <canvas ref={canvas} hidden={error}/>
 </ZoomView>
}

type Clip = import("./api").Clip;
type ClipProps={image:Texture;images:Texture[];clip?:Clip;active:boolean;saved:(lib:import("./api").Library)=>void};
export function TextureDocument({image,images,clip,active,saved}:ClipProps){
 const [channel,show]=useState("RGBA");
 const [draft,edit]=useState(clip);
 const [cursor,seek]=useState(0);
 const [running,play]=useState(false);
 const [error,fail]=useState("");
 const [busy,lock]=useState(false);
 const [stored,mark]=useState(false);
 const [pick,choose]=useState(image.id);
 const lang=(ru:string,en:string)=>document.documentElement.lang==="en"?en:ru;
 const frames=draft?.frames??[];
 const first=draft?.timing[0]?.minFrameRate;
 const fps=draft?.fps??(typeof first==="number"&&first>0&&draft?.timing.every(t=>t.minFrameRate===first&&t.maxFrameRate===first&&!t.primeCount)?first:0);
 useEffect(()=>{
  if(!running||!active||!draft||!fps)return;
  const start=performance.now(),initial=cursor;
  let raf=0;
  const tick=()=>{
   const n=initial+Math.floor((performance.now()-start)*fps/1000);
   const at=draft.loopStart;
   if(n>=frames.length&&at===null){seek(frames.length-1);play(false);return}
   seek(n<frames.length?n:at!+(n-frames.length)%(frames.length-at!));
   raf=requestAnimationFrame(tick)
  };
  raf=requestAnimationFrame(tick);return()=>cancelAnimationFrame(raf)
 },[active,running,draft,fps]);
 if (!active) return null;
 const item=draft?images.find(t=>t.id===frames[cursor]):image;
 function change(next:Partial<Clip>,i=cursor){mark(false);play(false);seek(i);edit({...draft!,...next})}
 function reorder(delta:number){
  const j=cursor+delta;
  const order=frames.map((_,i)=>i);
  [order[cursor],order[j]]=[order[j],order[cursor]];
  change({frames:order.map(i=>frames[i]),timing:order.map(i=>draft!.timing[i])},j)
 }
 async function save(){
  mark(false);lock(true);fail("");play(false);
  try{saved(await request<import("./api").Library>("saveClip",{entry:image.id,clip:draft,previous:clip??null}));mark(true)}
  catch(e){fail(String(e))}finally{lock(false)}
 }
 return <div className="texture-document">
 {item?.digest?<Preview key={image.id} item={item} channel={channel} tools={<> {!draft&&<Button title={lang("Создать клип для всех материалов с этой текстурой","Create a clip for all materials using this texture")} onClick={()=>edit({version:1,frames:[image.id],timing:[{}],loopStart:0,fps:12})}>{lang("Создать анимацию","Create animation")}</Button>}
 {draft&&<Button disabled={busy} title={lang("Отменить изменения","Discard changes")} onClick={()=>{edit(clip);seek(0);play(false);fail("")}}>{tr("Cancel")}</Button>} {["RGBA","R","G","B","A"].map(k=><Button key={k} title={tr("Channel")+" "+k} aria-pressed={channel===k} onClick={()=>show(k)}>{k}</Button>)}</>}/>:<p>{tr("Missing file")}</p>}
 {draft&&<fieldset disabled={busy} style={{display:"flex",flexWrap:"wrap",gap:6,alignItems:"center",border:0}}>
 <Button title={lang("Воспроизведение и пауза","Play or pause")} disabled={!fps} onClick={()=>play(!running)}>{running?"Ⅱ":"▶"}</Button>
 <input type="range" min={0} max={frames.length-1} value={cursor} title={lang("Кадр","Frame")} onChange={e=>{play(false);seek(+e.target.value)}}/>
 {cursor+1}/{frames.length}
 <label>FPS <input type="number" style={{width:67}} min="0.01" step="any" value={fps||""} title={lang("Кадров в секунду","Frames per second")} onChange={e=>change({fps:+e.target.value})}/></label>
 <label>{lang("Цикл с кадра","Loop from")} <input type="number" min={1} max={frames.length} placeholder="—" style={{width:60}} title={lang("Оставьте пустым для однократного показа","Clear to play once")} value={draft.loopStart===null?"":draft.loopStart+1} onChange={e=>change({loopStart:e.target.value?Math.max(0,Math.min(frames.length-1,Math.floor(+e.target.value)-1)):null})}/></label>
 <Button title={lang("Переместить влево","Move left")} disabled={!cursor} onClick={()=>reorder(-1)}>←</Button>
 <Button title={lang("Переместить вправо","Move right")} disabled={cursor===frames.length-1} onClick={()=>reorder(1)}>→</Button>
 <select title={lang("Текстура нового кадра","New frame texture")} style={{maxWidth:200}} value={pick} onChange={e=>choose(e.target.value)}>{images.map(t=><option key={t.id} value={t.id}>{t.path}</option>)}</select>
 <Button title={lang("Добавить кадр в конец","Append frame")} disabled={frames.length>=4096} onClick={()=>change({frames:[...frames,pick],timing:[...draft.timing,{}]},frames.length)}>＋</Button>
 <Button title={lang("Удалить кадр из клипа","Remove frame from clip")} disabled={frames.length<2} onClick={()=>change({frames:frames.filter((_,i)=>i!==cursor),timing:draft.timing.filter((_,i)=>i!==cursor),loopStart:draft.loopStart===null?null:Math.min(frames.length-2,draft.loopStart-Number(cursor<draft.loopStart))},Math.min(cursor,frames.length-2))}>−</Button>
 <Button title={lang("Сохранить анимацию","Save animation")} disabled={!(fps>0)} onClick={save}>{lang("Сохранить","Save")}</Button>
 {stored&&lang("Сохранено","Saved")}
 {!fps&&lang("Укажите FPS","Set FPS")}
 {error&&<span role="alert">{error}</span>}
 </fieldset>}
 </div>
}
async function readFrame<T extends Frame>(pick:Pick,selection:string,signal:AbortSignal):Promise<T>{
 const response=await fetch("/api/v1/sources",{method:"POST",headers:{"Content-Type":"application/json"},signal,
   body:JSON.stringify({...pick,op:"texture",selection})});
 if(!response.ok)throw Error(tr((await response.json()).error));
 const buffer=await response.arrayBuffer();
 const view=new DataView(buffer);
 if(buffer.byteLength<8||view.getUint32(0)!==0x4c325458)throw Error(tr("Invalid texture preview"));
 const length=view.getUint32(4,true);
 if(length>65536||8+length>buffer.byteLength)throw Error(tr("Invalid texture preview"));
 const header=JSON.parse(new TextDecoder().decode(new Uint8Array(buffer,8,length)));
 const pixels=new Uint8Array(buffer,8+length);
 const {w,h,format}=header;
 if(!Number.isInteger(w)||!Number.isInteger(h)||w<=0||h<=0||w*h>4194304||
   pixels.length!==w*h*(format==="G16"?2:4))throw Error(tr("Invalid texture preview"));
 return {...header,pixels};
}

function Original({frame}:{frame:Frame}){
 const canvas=useRef<HTMLCanvasElement>(null);
 const [channel,setChannel]=useState("RGBA");

 const [sample,read]=useState("");
 const {pixels,w,h,format}=frame;
 const gray=format==="G16";
 useEffect(()=>{
  const ctx=canvas.current!.getContext("2d")!;
  const out=ctx.createImageData(w,h);
  if(!gray&&channel==="RGBA")out.data.set(pixels);
  else for(let i=0;i<w*h;i++){
   const v=pixels[gray?2*i:4*i+"RGBA".indexOf(channel)];
   out.data.set([v,v,v,255],i*4)
  }
  ctx.putImageData(out,0,0);read("");
 },[frame,channel]);
 return <>
 <ZoomView kind="tx-image" width={w} height={h} tools={<>
 {!gray&&["RGBA","R","G","B","A"].map(k=><Button key={k} title={tr("Channel")+" "+k} aria-pressed={channel===k} onClick={()=>setChannel(k)}>{k}</Button>)}
 </>}>
 <canvas ref={canvas} width={w} height={h} onPointerLeave={()=>read("")} onPointerMove={e=>{
 const rect=e.currentTarget.getBoundingClientRect();
 const ratio=Math.min(rect.width/w,rect.height/h);
 const x=Math.floor((e.clientX-rect.left-(rect.width-ratio*w)/2)/ratio);
 const y=Math.floor((e.clientY-rect.top-(rect.height-ratio*h)/2)/ratio);
 if(x<0||y<0||x>=w||y>=h)return read("");
 const i=y*w+x;
 read(x+", "+y+" · "+(gray?"G16 "+(pixels[2*i]*256+pixels[2*i+1]):"RGBA "+pixels.subarray(i*4,i*4+4).join(", ")));
 }}/></ZoomView>
 <small>{sample||tr("Hover to inspect pixels")}</small></>
}

export function PackageTexture({pick}:{pick:Pick}){
 const [plan,set]=useState<Plan>();
 const [error,fail]=useState("");
 const {id,rev,package:pkg,ref}=pick;
 const [level,choose]=useState(0);
 const [lower,display]=useState<Frame>();
 const [issue,problem]=useState("");
 useEffect(()=>{
  const ctrl=new AbortController();
  const args={id,rev,package:pkg,ref};
  problem("");display(undefined);
  if(level===0&&plan)return;
  readFrame<Plan>(args,level?"mip/"+level:"preview",ctrl.signal)
    .then(p=>{if(!ctrl.signal.aborted){if(level)display(p);else set(p)}})
    .catch(e=>{if(!ctrl.signal.aborted)(level?problem:fail)(String(e))});
  return ()=>ctrl.abort()
 },[id,rev,pkg,ref,level]);
 const frame=level?lower:plan;
 return <div className="package-texture">
 {plan?<>{frame?<Original frame={frame}/>:<><span/><p>{issue||tr("Loading?")}</p></>}
 <div className="sc-actions">
 <select title={tr("Mip levels")} aria-label={tr("Mip levels")} value={level} onChange={e=>{display(undefined);choose(Number(e.target.value))}}>
 {Array.from({length:plan.levels},(_,i)=><option key={i} value={i}>Mip {i} · {Math.max(1,plan.w>>i)} × {Math.max(1,plan.h>>i)}</option>)}
 </select>
 <span>{plan.format} → {plan.format==="G16"?"PNG 16":"RGBA8"}</span></div>
 {plan.levels>1&&<small>{tr("Only the top level will be saved")}</small>}
 <p>{plan.path}</p>
 <small>{tr(plan.state==="same"?"Already imported":plan.state==="conflict"?"Local file conflict":"Ready to import")}</small>
 </>:!error&&tr("Reading package…")}
 {error&&<p role="alert">{error}</p>}</div>
}

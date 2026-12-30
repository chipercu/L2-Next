import {Crown,Glasses,Backpack,Check,Shirt,Smile,Scissors,Palette,Wind,Sword,Layers,Hand,Footprints,Shield} from "lucide-react";
import {type Outfits,type OutfitKind,outfitSelection,sameOutfit,uncoveredParts,garmentIndex,hairStyleIndex,underHat,shoulderParts,waistPanels,type HairRows,bodyWing,hairParts,weaponFit,placeWeapon,type CharacterData,type Piece,type CloakFit,cloakFit,wardrobe,targets,unequip,type Equipment,equipmentIndex,armor,equip,type Slot,type Item} from "./wardrobe";
import {useState,useEffect,useMemo,useRef} from "react";
import {textureUrl,surface,type Texture,type Library} from "./api";
import {request} from "./sources";
import {ClothEditor,type Sheet} from "./clothEditor";
import {Crowd} from "./crowd";
import type {Engine} from "./surface";
import type {Orbit} from "./jointOverlay";
type Part=Piece & {emblem?:string};
export type Avatar={id:string;wing?:string|null;skirt?:string|null;fabric?:unknown;joints:number[][];weights:number[][]};
export type Assembly={base:string;skin?:Avatar;parts:Part[]};
const t=(a:string,b:string)=>document.documentElement.lang==="en"?b:a;
export function assembleSlots(parts:Part[],library:Library,images:Texture[]){
 return parts.flatMap(p=>{
 const model=library.models.find(m=>m.id===p.id);
 return p.sections.map(i=>{let g=p.surfaces[i]?surface(p.surfaces[i],library.materials??[],images,library.textureModes)?.graph??null:model?.slots?.[i]??null;
 if(g&&p.id.startsWith("cloth:"))g={...g,cloth:true,twoSided:true,source:g.source+"#cloth"};
 if(i===1&&p.emblem&&g?.class==="Engine.UserDefinableMaterial"&&typeof g.fields?.BackGroundTexture==="string"){
 const bg=g.fields.BackGroundTexture;
 return {...g,source:g.source+"#emblem="+p.emblem,class:"Engine.Combiner",texture:bg,program:undefined,fields:{Material1:bg,Material2:p.emblem,Mask:p.emblem,CombineOperation:5,AlphaOperation:3}};
 }
 // Rigid accessories may pack gloss in diffuse alpha without an opacity input.
 if(p.head_style!=null&&g?.class==="Engine.Shader"&&g.mode==="mask"&&!g.fields?.Opacity&&g.fields?.Diffuse&&g.fields.Diffuse===g.fields.SpecularityMask)return {...g,mode:"opaque" as const,fields:{...g.fields,AlphaTest:false}};
 return g})
 })
}
const races=[["Человек · воин","Human fighter"],["Тёмный эльф","Dark elf"],["Гном","Dwarf"],["Эльф","Elf"],["Человек · маг","Human mage"],["Орк · воин","Orc fighter"],["Орк · шаман","Orc shaman"],["Камаэль","Kamael"],["Артея","Ertheia"]];
export function characterBase(library:Library,index:number){
 return library.models.find(m=>m.profile?.column===index)
}
export function equipmentFor(profile:number){
 return request<{items:Equipment[];hair:HairRows;outfits:Outfits|null}>("equipment",{profile}).then(({items:rows,hair,outfits})=>{
 for(const row of rows){
 if(row.hand==null&&profile!==0){
 if(row.meshes)row.meshes=Object.assign([],{[profile]:row.meshes[0]});
 if(row.looks)row.looks=Object.assign([],{[profile]:row.looks[0]});
 }
 }
 return {rows,hair,outfits}
 })
}
import {useProfileScales} from "./profileEffects";
export function Characters({batch,nextOutfit,camera,engine,wire,index,choose,library,images,show,exit,dimensions,dimensionError,frame,common,setCommon,cylinder,setCylinder}:{batch:ReturnType<typeof import("./crowd").useCreationBatch>;nextOutfit:{current:OutfitKind|"base"};wire:(v:boolean)=>void;camera:Orbit;engine?:Engine;dimensions?:CharacterData|null;dimensionError:string;frame?:{half:number;radius:number};common:boolean;setCommon:(b:boolean)=>void;cylinder:boolean;setCylinder:(b:boolean)=>void;index:number;choose:(n:number)=>void;library:Library;images:Texture[];show:(a?:Assembly)=>void;exit:()=>void}){
 const [error,fail]=useState(""),[busy,lock]=useState(false);
 const [selection,set]=useState<Partial<Record<Slot,string>>>({});
 const [category,filter]=useState("all"),[query,search]=useState(""),[drag,dragging]=useState<Item>();
 const [open,toggle]=useState(true);
 const [clothMode,editCloth]=useState(false);
 const base=characterBase(library,index),profile=base?.profile,body=profile?.body??"";
 const ref=base?.source_materials?.[profile?.hair[0]??-1]??"";
 const defaultHair=(ref.match(/_h(\d+)_m005/i)?.[1]??ref.match(/_m(\d+)_t/i)?.[1]??"000").padStart(3,"0");
 const hair=selection.hair??defaultHair,color=selection.color??ref.match(/_t(\d+)/i)?.[1]??"00";
 const catalog=useMemo(()=>{
 const graphs=new Map(library.materials?.map(m=>[m.id,m.graph]));
 function thumbnail(id:string){
 const seen=new Set<string>();
 while(!seen.has(id)){
 seen.add(id);
 const g=graphs.get(id);
 if(!g)return id;
 id=g.texture||String(g.fields?.Diffuse??g.fields?.Material??g.input);
 }
 return "";
 }
 const assets=[...(library.materials??[]).map(x=>({...x,image:thumbnail(x.id)})),...images.filter(x=>x.digest).map(x=>({...x,image:x.id}))];
 const items:Item[]=[];
 const models=new Map<string,Map<string,(typeof library.models)[number]>>();
 const colors=new Map<string,Map<string,Map<string,(typeof assets)[number]>>>();
 const prefix=body.toLowerCase()+"_";
 for(const model of library.models){
 const name=model.name.toLowerCase();
 if(!name.startsWith(prefix)||!(model.boneCount??model.bones?.length)||model.sections!==1)continue;
 const m=name.slice(prefix.length).match(/^(?:m(\d+)_m00|h(\d+)_m005)_(ah|bh)$/);
 if(!m)continue;
 const key=(m[1]??m[2]).padStart(3,"0");
 if(!models.has(key))models.set(key,new Map());
 models.get(key)!.set(m[3],model);
 }
 const seen=new Set<string>();
 for(const x of assets){
 const name=x.name.toLowerCase();
 if(!name.startsWith(prefix))continue;
 const leaf=name.slice(prefix.length);
 const face=leaf.match(/^m000_t(\d+)_f$/);
 if(face&&x.path.toLowerCase().startsWith("textures/lineagefacetex/")&&!seen.has(face[1])){
 items.push({slot:"face",code:face[1],ids:[x.id],image:x.image});seen.add(face[1]);continue
 }
 if(x.path.split("/")[1]?.toLowerCase()!==body.toLowerCase())continue;
 const m=leaf.match(/^m(\d+)_t(\d+)_m00_(ah|bh)(?:_u)?$/)??leaf.match(/^h(\d+)_m005_(ah|bh)_t(\d+)$/);
 if(!m)continue;
 const key=m[1].padStart(3,"0"),suffix=leaf.startsWith('h')?m[2]:m[3],color=leaf.startsWith('h')?m[3]:m[2];
 if(!colors.has(key))colors.set(key,new Map());
 const palette=colors.get(key)!;
 if(!palette.has(color))palette.set(color,new Map());
 const map=palette.get(color)!;
 if(!map.has(suffix))map.set(suffix,x)
 }
 const styles=new Map<string,Part[]>();
 for(const [key,pieces] of [...models].sort(([a],[b])=>a.localeCompare(b))){
 const palette=colors.get(key);
 if(!palette)continue;
 const order=["ah","bh"].filter(k=>pieces.has(k));
 for(const [code,values] of [...palette].sort(([a],[b])=>a.localeCompare(b))){
 if(!order.every(k=>values.has(k)))continue;
 const parts=order.map(k=>({id:pieces.get(k)!.id,sections:[0],surfaces:{0:values.get(k)!.id}}));
 const image=values.get(order.at(-1)!)?.image;
 if(!styles.has(key)){
 styles.set(key,parts);
 items.push({slot:"hair",code:key,ids:parts.map(p=>p.id),image});
 }
 if(key===hair)items.push({slot:"color",code,ids:parts.map(p=>p.surfaces[0]),image})
 }
 }
 return {items,styles}
 },[library,images,base,hair]);
 const [{rows:records,hair:hairRows,outfits},populate]=useState<{rows:Equipment[];hair:HairRows;outfits?:Outfits|null}>({rows:[],hair:{}});
 useEffect(()=>{let live=true;populate({rows:[],hair:{}});equipmentFor(index).then(v=>{if(live)populate(v)}).catch(e=>{if(live)fail(String(e))});return ()=>{live=false}},[library,index]);
 const [fit,changeFit]=useState<CloakFit|"auto">("auto");
 const activeFit=fit==="auto"?cloakFit(records,selection.chest):fit;
 const gear=useMemo(()=>wardrobe(records,index,library.models,[...(library.materials??[]),...images.filter(x=>x.digest)],activeFit),[library,images,index,records,activeFit]);
 const byCode=useMemo(()=>new Map(gear.map(x=>[x.code,x])),[gear]);
 const [visibility,visible]=useState("auto");
 const crestSlot=byCode.get(selection.cloak??"")?.parts?.find(p=>p.id.startsWith("cloth:"))?.surfaces[1];
 const crestGraph=library.materials?.find(m=>m.id===crestSlot)?.graph;
 const supportsCrest=crestGraph?.class==="Engine.UserDefinableMaterial";
 const example=crestGraph?.fields?.OnlyTestTexture;
 const emblems=useMemo(()=>images.filter(i=>i.digest&&i.path.startsWith("textures/ClanEmblems/")),[images]);
 const [emblem,pickEmblem]=useState("");
 const [uploading,upload]=useState(false);
 const previewId=emblem==="example"?example:emblem;
 const applied=supportsCrest&&previewId&&images.some(i=>i.digest&&i.id===previewId)?String(previewId):"";
 async function importEmblem(files:File[]){
 if(!files.length)return;
 fail("");upload(true);
 try{
 if(files.length>5||files.some(f=>f.size>65664))throw Error(t("Выберите один DDS или до пяти частей герба","Select a DDS or up to five emblem chunks"));
 const data=await Promise.all(files.map(async f=>{
 const bytes=new Uint8Array(await f.arrayBuffer());
 let binary="";
 for(const b of bytes)binary+=String.fromCharCode(b);
 return btoa(binary);
 }));
 const {id}=await request<{id:string}>("importEmblem",{files:data});
 pickEmblem(id);
 }catch(e){fail(String(e))}finally{upload(false)}
 }
 const crestInput=useRef<HTMLInputElement>(null);
 const [stowed,stow]=useState(false),[scaled,scaleFists]=useState(false);
 const placement=useMemo(()=>weaponFit(dimensions,index,base?.bones??[],byCode.get(selection.weapon??"")),[dimensions,index,base,byCode,selection.weapon]);
 const [outfit,selectOutfit]=useState<OutfitKind|"base">("base");
 const [saving,saveBusy]=useState(false);
 const [saveError,saveFailed]=useState("");
 const currentSet=outfit==="base"?undefined:outfits?.sets[outfit];
 const original=outfitSelection(currentSet?.initial??{},byCode);
 const saved=currentSet?.saved??original;
 const dirty=!!currentSet&&!sameOutfit(selection,saved);
 const discard=()=>!saving&&(!dirty||window.confirm(t("В комплекте есть несохранённые изменения. Отбросить их?","Discard unsaved outfit changes?")));
 useEffect(()=>{
  if(!dirty&&!saving)return;
  const guard=(e:BeforeUnloadEvent)=>{e.preventDefault();e.returnValue=true};
  window.addEventListener("beforeunload",guard);
  return ()=>window.removeEventListener("beforeunload",guard);
 },[dirty,saving]);
 function loadOutfit(mode:OutfitKind|"base",fromClient=false){
  const entry=mode==="base"?undefined:outfits?.sets[mode];
  const next=entry?(!fromClient&&entry.saved?entry.saved:outfitSelection(entry.initial,byCode)):{};
  selectOutfit(mode);set(next);fail("");saveFailed("");visible("auto");changeFit("auto");stow(false);scaleFists(false);pickEmblem("");
  search("");filter("all");
 }
 // Carry only the selected mode across profile remounts. Each profile
 // supplies its own gear, body meshes and project overrides.
 function switchProfile(next:number){
  if(!discard())return;
  nextOutfit.current=outfit;
  choose(next);
 }
 useEffect(()=>{
  if(batch.job){
   if(outfits?.sets[batch.job.kind])loadOutfit(batch.job.kind);
   return;
  }
  if(outfits===undefined||nextOutfit.current==="base")return;
  const mode=nextOutfit.current;
  nextOutfit.current="base";
  if(outfits)loadOutfit(outfits.sets[mode]?mode:"create");
 },[outfits]);
 async function saveOutfit(){
  if(!dirty||!currentSet||!outfits||outfit==="base"||saving||busy||!avatar)return;
  const value=sameOutfit(original,selection)?null:selection;
  saveBusy(true);saveFailed("");
  try{
   const {revision}=await request<{revision:number}>("saveOutfit",{profile:index,kind:outfit,revision:currentSet.revision,selection:value});
   populate(prev=>({...prev,outfits:{...outfits,sets:{...outfits.sets,[outfit]:{...currentSet,revision,saved:value}}}}));
  }catch(e){saveFailed(String(e))}finally{saveBusy(false)}
 }
 const lastGood=useRef({selection,visibility,fit,stowed,scaled,outfit});
 const [skin,bind]=useState<{key:string;data:Avatar}>();
 const wing=useMemo(()=>bodyWing(body,library.models,images),[body,library,images]);
 const resolve=useMemo(()=>garmentIndex(library.models,[...(library.materials??[]),...images.filter(x=>x.digest)]),[library,images]);
 const under=useMemo(()=>uncoveredParts(currentSet?outfits??undefined:undefined,selection,byCode,resolve),[currentSet,outfits,selection,byCode,resolve]);
 const chest=byCode.get(selection.chest??"")?.gear;
 const shoulders=useMemo(()=>shoulderParts(chest,resolve),[chest,resolve]);
 const skirt=useMemo(()=>currentSet&&!chest?undefined:waistPanels(body,base?.source_materials?.[profile?.chest[1]??-1],chest,resolve),[base,body,profile,chest,resolve,currentSet]);
 const cap=byCode.get(selection.hair1??"")?.gear;
 const fitted=useMemo(()=>visibility==="auto"?underHat(hairRows,cap,index,hair,color,resolve):undefined,[visibility,hairRows,cap,index,hair,color,resolve]);
 const parts=useMemo(()=>{
 if(!base||!profile)return [];
 const surfaces:Record<number,string>={};
 const hidden=new Set<number>(),extra:Part[]=[];
 for(const key of Object.keys(under.parts) as (keyof typeof armor)[]){
  for(const n of profile[key])hidden.add(n);
  extra.push(under.parts[key]!);
 }
 let mask=0;
 for(const code of new Set(Object.values(selection))){
 const item=byCode.get(code);
 if(!item?.parts)continue;
 const head=item.slot==="hair1"||item.slot==="hair2";
 if(head)mask |= item.gear?.hideMask??0;
 for(const slot of targets(item))if(slot in armor)for(const n of profile[slot as keyof typeof armor])hidden.add(n);
 if(placement&&item.gear?.id===placement.id&&(placement.scale===1?stowed:scaled)){
 extra.push(...item.parts.map(x=>placeWeapon(x,placement.id,placement.scale===1)));
 continue
 }
 extra.push(...item.parts.map(x=>head&&x.head_style!==undefined?{...x,head_style:hairStyleIndex(hair)}:applied&&x.id.startsWith("cloth:")&&x.surfaces[1]===crestSlot?{...x,emblem:applied}:x))
 }
 const style=!selection.hair&&hair===defaultHair?undefined:catalog.styles.get(hair);
 const dye=catalog.items.find(x=>x.slot==="color"&&x.code===color);
 const face=catalog.items.find(x=>x.slot==="face"&&x.code===selection.face);
 if(face)surfaces[profile.face]=face.ids[0];
 const hairMesh=hairParts(profile.hair,fitted??style,!fitted&&(style||selection.color)?dye?.ids:undefined,visibility,mask);
 hairMesh.hidden.forEach(n=>hidden.add(n));
 Object.assign(surfaces,hairMesh.surfaces);
 return [{id:base.id,sections:Array.from({length:base.sections},(_,i)=>i).filter(i=>!hidden.has(i)),surfaces},
 ...(wing?[wing]:[]),...(skirt?[skirt]:[]),...shoulders.parts,...hairMesh.parts,...extra]
 },[base,under,wing,skirt,shoulders,fitted,catalog,selection,visibility,byCode,applied,crestSlot,placement,stowed,scaled]);
 const key=JSON.stringify(parts.map(x=>[x.id,x.sections,x.head_style,x.attachment]));
 const custom=!!base&&(parts.length>1||parts[0]?.sections.length!==base.sections);
 useEffect(()=>{
 let live=true;
 lock(false);
 if(!base||!custom||skin?.key===key)return;
 fail("");
 lock(true);
 request<Avatar>("character",{id:base.id,parts:parts.map(({emblem,...part}:Part)=>part)}).then(data=>{if(live)bind({key,data})}).catch(e=>{if(live){fail(String(e));selectOutfit(lastGood.current.outfit);set(lastGood.current.selection);visible(lastGood.current.visibility);changeFit(lastGood.current.fit);stow(lastGood.current.stowed);scaleFists(lastGood.current.scaled)}}).finally(()=>{if(live)lock(false)});
 return ()=>{live=false}
 },[key]);
 useEffect(()=>{
 if(!base)return;
 if(!custom||skin?.key===key)lastGood.current={selection,visibility,fit,stowed,scaled,outfit};
 if(!custom)show({base:base.id,parts});
 else if(skin?.key===key)show({base:base.id,parts,skin:skin.data});
 },[parts,skin]);
 const byLook=useMemo(()=>equipmentIndex(records,catalog.items,index),[records,catalog,index]);
 const detail=(s:Slot,code?:string)=>byCode.get(code??"")?.gear??byLook.get(s+code);
 const [limit,expand]=useState(60);
 const head=["hair1","hair2","accessories"].includes(category);
 useEffect(()=>expand(60),[query,category]);
 const slots:Record<Slot,[string,string,typeof Shirt]>={
 hair1:["Аксессуар 1","Accessory 1",Glasses],hair2:["Аксессуар 2","Accessory 2",Crown],face:["Лицо","Face",Smile],hair:["Причёска","Hair",Scissors],color:["Цвет волос","Hair color",Palette],cloak:["Плащ","Cloak",Wind],weapon:["Оружие","Weapon",Sword],
 chest:["Нагрудник","Chest",Shirt],legs:["Поножи","Legs",Layers],hands:["Перчатки","Gloves",Hand],feet:["Обувь","Boots",Footprints],shield:["Щит","Shield",Shield]};
 const title=(s:Slot)=>t(slots[s][0],slots[s][1]);
 const tabs=[["all",t("Все","All")],["armor",t("Броня","Armor")],["weapon",t("Оружие","Weapons")],["shield",t("Щиты","Shields")],["cloak",t("Плащи","Cloaks")],["accessories",t("Головные аксессуары","Head accessories")],["face",t("Лица","Faces")],["hair",t("Причёски","Hair")],["color",title("color")]];
 function current(s:Slot){
 return selection[s]??(currentSet&&s in armor?undefined:s==="hair"?defaultHair:s==="face"?base?.source_materials?.[profile?.face??-1]?.match(/_t(\d+)/i)?.[1]:s==="color"?color:s in armor?base?.source_materials?.[profile?.[s as keyof typeof armor][0]??-1]?.match(/_t(\d+)_/i)?.[1]:undefined)
 }
 const label=(s:Slot,code?:string)=>code?.startsWith("#")?code:s==="hair"&&code?"№ "+Number(code):code?(s in armor?"T"+code:"№ "+(Number(code)+1)):t("Пусто","Empty");
 const needsCloth=(x:Item)=>x.slot==="cloak"&&x.gear?.meshes?.[index]?.some(m=>/simulation\./i.test(m));
 const list=[...gear,...catalog.items.filter(x=>!(x.slot in armor))].filter(x=>(category==="all"&&(!x.gear||x.parts)||(category==="shield"?x.slot==="shield":targets(x).some(v=>v===category))||category==="accessories"&&x.slot.startsWith("hair")&&x.slot!=="hair"||category==="armor"&&x.slot in armor)&&(title(x.slot)+" "+label(x.slot,x.code)+" "+(detail(x.slot,x.code)?.name??"")+" "+(detail(x.slot,x.code)?.id??"")).toLowerCase().includes(query.trim().toLowerCase()));
 function apply(item:Item,slot:Slot){fail("");if(targets(item).includes(slot))set(old=>equip(old,item,slot));dragging(undefined)}
 function icon(s:Slot,item?:Item){
 const meta=detail(s,item?.code);
 if(meta?.image)return <img className="wi-game" draggable={false} alt="" src={"/assets/textures/equip-"+meta.image+".png"}/>;
 const Icon=slots[s][2],tex=!(s in armor)&&item?.image&&images.find(x=>x.id===item.image);
 return <span className="wi-icon">{tex&&<img alt="" draggable={false} src={textureUrl(tex)}/>}<Icon size={28} strokeWidth={1.6}/></span>
 }
 function slot(s:Slot){
 const code=current(s),item=byCode.get(code??"")??catalog.items.find(x=>x.slot===s&&x.code===code);
 return <button key={s} className="wi-slot" data-slot={s} data-empty={!item} data-match={drag&&targets(drag).includes(s)} title={(detail(s,code)?.name??title(s))+" · "+t("Нажмите для выбора","Click to browse")}
 onContextMenu={e=>{e.preventDefault();set(old=>unequip(old,s))}} onClick={()=>{toggle(true);search("");filter(s)}}
 onDragOver={e=>{if(drag&&targets(drag).includes(s)){e.preventDefault();e.dataTransfer.dropEffect="copy"}}}
 onDrop={e=>{e.preventDefault();if(drag)apply(drag,s)}}>
 {icon(s,item)}<b>{title(s)}</b><small>{item?detail(s,code)?.name??label(s,code):code?t("Исходное","Default"):label(s)}</small></button>
 }
 const missingFit=selection.cloak&&!byCode.get(selection.cloak)?.parts;
 const missing=base?assembleSlots(parts,library,images).filter(x=>!x).length:0;
 const clothName=parts.find(p=>p.id.startsWith("cloth:"))?.id.slice(6);
 const avatar=skin?.key===key?skin.data:undefined;
 const sheet=(avatar?.fabric as Sheet[]|undefined)?.find(f=>!!f.profile);
 const ready=!!(clothName&&sheet&&avatar&&engine);
 const editing=ready&&clothMode;
 const scales=useProfileScales(!!dimensions);
 return <section className="characters-view" data-open={open||editing}>
 <style>{wardrobeCss}</style>
 <div className="wi-top">
 <button onClick={()=>{if(discard())exit()}} title={t("Вернуться в редактор","Return to editor")}>← {t("В редактор","Editor")}</button>
 <strong>{t("Персонажи","Characters")}</strong>
 <select disabled={editing} title={t("Раса","Race")} value={Math.floor(index/2)} onChange={e=>{const n=+e.target.value*2;switchProfile(characterBase(library,n+index%2)?n+index%2:n+1-index%2)}}>
 {races.map(([ru,en],i)=><option key={i} value={i} disabled={!characterBase(library,i*2)&&!characterBase(library,i*2+1)}>{t(ru,en)}</option>)}</select>
 <select disabled={editing} title={t("Пол","Sex")} value={index%2} onChange={e=>{switchProfile(index-index%2+Number(e.target.value))}}>
 {[1,0].map(i=><option key={i} value={i} disabled={!characterBase(library,index-index%2+i)}>{i?t("Женский","Female"):t("Мужской","Male")}</option>)}</select>
 {frame?<><button aria-pressed={common} onClick={()=>setCommon(!common)} title={t("Общая шкала для всех рас. Выключите для кадрирования по высоте цилиндра.","Same scale for every race. Turn off to frame the selected cylinder.")}>{t("Общий масштаб","Common scale")}</button>
 <button aria-pressed={cylinder} onClick={()=>setCylinder(!cylinder)} title={t("Радиус и полная высота коллизии в единицах клиента","Collision radius and full height in client units")}>{t("Цилиндр","Cylinder")} · R {+frame.radius.toFixed(2)} × {+(2*frame.half).toFixed(2)}</button></>:dimensions===null?<small role="status">{dimensionError||t("Импортируйте размеры персонажей","Import character dimensions")}</small>:null}
 {scales.button(dimensions?.profiles[index]?.name)}{scales.dialog}
 {placement&&(placement.scale===1?<button disabled={busy} aria-pressed={stowed} onClick={()=>stow(!stowed)}>{t("В ножнах","Sheathed")}</button>:<button disabled={busy} aria-pressed={scaled} onClick={()=>scaleFists(!scaled)}>{t("Кастеты","Fists")} ×{placement.scale}</button>)}
 <button disabled={editing||saving} title={t("Вернуть сохранённый комплект или исходную модель","Restore saved outfit or original model")} onClick={()=>loadOutfit(outfit)}>↶ {t("Сбросить","Reset")}</button>
 <button aria-pressed={editing} disabled={!ready} title={ready?t("Показать симуляцию UIX","Inspect UIX simulation"):t("Наденьте плащ с тканью UIX","Equip a UIX cloak")} onClick={()=>editCloth(!editing)}><Wind size={17}/>{t("Ткань","Cloth")}</button>
 <button aria-pressed={open&&!editing} onClick={()=>{editCloth(false);toggle(editing||!open)}}><Backpack size={17}/> {t("Инвентарь","Inventory")}</button>
 </div>
 <div className="wi-stage">
 <div>{slot("face")}{slot("hair")}{slot("color")}{slot("hair1")}{slot("cloak")}{slot("weapon")}</div>
 <div>{slot("chest")}{slot("legs")}{slot("hands")}{slot("feet")}{slot("hair2")}{slot("shield")}</div>
 </div>
 {editing&&<ClothEditor key={clothName} name={clothName!} id={avatar!.id} sheet={sheet!} engine={engine!} camera={camera} close={()=>editCloth(false)} wire={wire}/>}
 {open&&!editing&&<aside className="wi-pack">
 <div className="wi-heading"><strong>{t("Инвентарь","Inventory")}</strong><button title={t("Скрыть инвентарь","Hide inventory")} onClick={()=>toggle(false)}>×</button></div>
 {engine&&<Crowd engine={engine} camera={camera} id={avatar?.id??base?.id??""} name={body} disabled={busy||saving||!!missing}
 batch={batch} base={base?.id} avatar={avatar} outfit={outfit} hasMage={!!outfits?.sets.mage}
 canCollect={!!outfits&&!dirty&&!busy&&!saving&&(outfit!=="base"||!Object.keys(selection).length)}
 profiles={library.models.flatMap(m=>m.profile?[m.profile.column]:[])}
 ready={!!frame&&!!currentSet&&!busy&&!saving&&!dirty&&!under.missing.length&&!shoulders.missing.length&&skirt!==null&&wing!==null&&fitted!==null&&!missingFit}
 reason={error||(outfits===null?t("Нет комплектов","Missing outfits"):"")} hand={byCode.get(selection.weapon??"")?.gear?.hand}/>}
 <div className="wi-outfits">
 <label>{t("Комплект","Outfit")}
 <select aria-label={t("Комплект","Outfit")} disabled={!outfits||saving||busy} value={outfit} onChange={e=>{if(discard())loadOutfit(e.target.value as typeof outfit)}}>
 <option value="base">{t("Исходная модель","Original model")}</option>
 <option value="bare">{t("Без брони","Unarmored")}</option>
 <option value="create">{t("Создание персонажа","Character creation")}{outfits?.sets.mage?t(" · воин"," · fighter"):""}</option>
 {outfits?.sets.mage&&<option value="mage">{t("Создание персонажа · маг","Character creation · mage")}</option>}
 </select></label>
 {outfits===null&&<small>{t("Импортируйте таблицы Chargrp и CharCreategrp.","Import Chargrp and CharCreategrp tables.")}</small>}
 {currentSet&&<>
 <div className="wi-outfit-actions">
 <button className="wi-save-outfit" disabled={!dirty||saving||busy||!avatar||!!missing||!!under.missing.length||!!shoulders.missing.length||skirt===null||wing===null||fitted===null||!!missingFit} onClick={saveOutfit}>{saving?"…":t("Сохранить","Save")}</button>
 <button disabled={saving||busy||!dirty} onClick={()=>loadOutfit(outfit)}>{t("Отменить","Revert")}</button>
 <button disabled={saving||busy||sameOutfit(selection,original)} title={t("Загрузить исходный состав. Нажмите «Сохранить», чтобы заменить правки в проекте.","Load original items. Save to replace project changes.")} onClick={()=>loadOutfit(outfit,true)}>{t("Из клиента","Client")}</button>
 </div>
 <small role="status" data-dirty={dirty}>{saveError||(dirty?t("Есть несохранённые изменения","Unsaved changes"):currentSet.saved?t("Сохранено в проекте","Saved in project"):outfits?.adapted&&outfit!=="bare"?t("Артея · адаптация набора другой расы","Ertheia · adapted from another race"):t("Исходный комплект клиента","Original client outfit"))}</small>
 </>}
 </div>
 <div className="wi-tabs">{tabs.map(([key,n])=><button key={key} aria-pressed={category===key||key==="armor"&&category in armor} onClick={()=>{filter(key);search("")}}>{n}</button>)}</div>
 {category==="cloak"&&<select aria-label={t("Посадка плаща","Cloak fit")} title={t("Для плащей с тремя вариантами. Авто учитывает тип нагрудника. Без нагрудника используется лёгкая броня.","Three-pair cloaks use the chest armor type. Defaults to light without armor.")} value={fit} onChange={e=>changeFit(e.target.value as CloakFit|"auto")}>
 <option value="auto">{t("Авто","Auto")} · {{LIGHT:t("Лёгкая броня","Light armor"),HEAVY:t("Тяжёлая броня","Heavy armor"),MAGIC:t("Мантия","Robe")}[activeFit]}</option>
 <option value="HEAVY">{t("Тяжёлая броня","Heavy armor")}</option><option value="LIGHT">{t("Лёгкая броня","Light armor")}</option><option value="MAGIC">{t("Мантия","Robe")}</option></select>}
 {category==="cloak"&&supportsCrest&&<div style={{display:"flex",gap:6}}>
 <select style={{flex:1,minWidth:0}} aria-label={t("Герб клана","Clan emblem")} title={t("Меняет только примерку на плаще","Only affects cloak preview")} value={emblem} onChange={e=>pickEmblem(e.target.value)}>
 <option value="">{t("Герб · Фон плаща","Emblem · Cloak background")}</option>
 {example&&<option value="example">{t("Герб · Пример из пакета","Emblem · Package example")}</option>}
 {emblems.map(x=><option key={x.id} value={x.id}>{x.name}</option>)}
 </select>
 <button type="button" disabled={uploading} title={t("DDS из crests.data или части ExPledgeEmblem без кода пакета","DDS from crests.data or ExPledgeEmblem bodies without opcode")} onClick={()=>crestInput.current?.click()}>{uploading?"…":t("Импорт герба","Import emblem")}</button>
 <input hidden ref={crestInput} type="file" multiple onChange={e=>{const files=Array.from(e.target.files??[]);e.target.value="";void importEmblem(files)}}/>
 </div>}
 {head&&<select aria-label={t("Волосы","Hair")} title={t("Видимость волос при примерке","Hair visibility")} value={visibility} onChange={e=>visible(e.target.value)}><option value="auto">{t("Волосы · Авто","Hair · Auto")}</option><option value="show">{t("Показать волосы","Show hair")}</option><option value="hide">{t("Скрыть волосы","Hide hair")}</option></select>}
 {category in slots&&selection[category as Slot]&&<button onClick={()=>set(old=>unequip(old,category as Slot))}>{t("Снять","Remove")}</button>}
 <input type="search" placeholder={t("Поиск по названию или номеру","Search name or number")} value={query} onChange={e=>search(e.target.value)}/>
 <div className="wi-heading">{tabs.find(x=>x[0]===category)?.[1]??title(category as Slot)} · {list.length}</div>
 <div className="wi-grid">
 {list.slice(0,limit).map(x=><button key={x.slot+x.code} disabled={!!x.gear&&!x.parts} draggable={!x.gear||!!x.parts} data-kind={x.slot} title={x.gear&&!x.parts?x.gear.name+" · "+(needsCloth(x)?t("Проверьте импорт крепления и материалов плаща. Нужна пара модели и ткани UIX для выбранного типа брони","Check mount and materials. A mesh and UIX pair is required for the selected armor"):t("Нужна модель или материал","Model or surface required"))+" · "+[...x.gear.meshes?.[index]??[],...x.gear.looks?.[index]??[]].join(", "):(detail(x.slot,x.code)?detail(x.slot,x.code)?.name+" · "+t("Предмет","Item")+" #"+detail(x.slot,x.code)?.id:title(x.slot))+" · "+label(x.slot,x.code)+" · "+t("Нажмите или перетащите в слот","Click or drag to slot")} aria-pressed={current(x.slot)===x.code}
 onDragStart={e=>{dragging(x);e.dataTransfer.effectAllowed="copy";e.dataTransfer.setData("application/x-l2-wear",x.slot)}} onDragEnd={()=>dragging(undefined)}
 onClick={()=>apply(x,x.slot)}>
 {icon(x.slot,x)}<b>{detail(x.slot,x.code)?.name??title(x.slot)}</b><small>{x.gear&&!x.parts?(needsCloth(x)?t("Нет варианта","Incomplete set"):t("Нет данных","Unavailable")):label(x.slot,x.code)}{targets(x).length===2?" · ×2":""}</small>{current(x.slot)===x.code&&<Check size={15}/>}</button>)}
 {limit<list.length&&<button onClick={()=>expand(limit+60)}>{t("Ещё","More")}</button>}
 {!(list.length)&&<p>{query?t("Ничего не найдено","No results"):t("Для этого персонажа нет доступных вариантов. Нужны ресурсы и проверенные привязки к слотам.","No compatible assets and slot mappings available.")}</p>}
 </div>
 <div className="wi-hint">{t("Нажмите или перетащите предмет. ×2 занимает два слота. ПКМ по слоту снимает предмет.","Click or drag. ×2 occupies two slots. Right-click a slot to remove.")}</div>
 </aside>}
 {(error||busy||!base||wing===null||skirt===null||fitted===null||!!missing||!!under.missing.length||shoulders.missing.length>0||missingFit)&&<div className="wi-message" role="status">{error||(busy?t("Сборка…","Loading…"):under.missing.length?t("Нет ресурсов комплекта — ","Missing outfit assets — ")+under.missing.join(", "):skirt===null?t("Нет модели или материала полотнищ Камаэль","Missing Kamael waist panels or material"):fitted===null?t("Нет варианта под головной убор. Оставлена выбранная причёска.","Missing fitted hair. Keeping selected hairstyle."):wing===null?t("Не найдена модель или текстура крыла Камаэль","Kamael wing mesh or texture missing"):shoulders.missing.length?t("Не найден наплечник или его материал — ","Missing shoulder or material — ")+shoulders.missing.join(", "):missingFit?t("Нет ресурсов плаща для этой брони. Смените посадку в разделе «Плащи».","Missing cloak assets. Change the fit in Cloaks."):!base?t("Модель не импортирована","Model missing"):t("Отсутствует материалов: ","Missing materials: ")+missing)}</div>}
 </section>
}
const wardrobeCss=`
body:has(.characters-view){--pack:0px;--cap:58px;--jade:#42e5c8}
body:has(.characters-view[data-open=true]){--pack:clamp(304px,26vw,444px)}
body:has(.characters-view) .surface{position:fixed!important;inset:var(--cap) var(--pack) 0 0;z-index:9900;background:#101928;width:auto!important;height:auto!important}
body:has(.characters-view) .surface>:not(canvas,.scene-fps,.motion-panel,.model-switches,.fit,.preview-status){display:none!important}
.characters-view{position:fixed;inset:0;z-index:9901;pointer-events:none;color:#e3edff;font:14px "Segoe UI",sans-serif}
.characters-view *{box-sizing:border-box}
.characters-view :is(button,input,select){color:inherit;border-radius:6px;padding:7px 11px;border:1px solid #304055;background:#152133;font:inherit;cursor:pointer;pointer-events:auto}
.characters-view button:hover,.characters-view button[aria-pressed=true]{color:var(--jade);background:#123939;border-color:#2b9889}
.wi-top,.wi-heading,.wi-tabs{display:flex;align-items:center;gap:8px}
.wi-top{height:var(--cap);background:#101926;border-bottom:1px solid #293747;padding:0 15px;pointer-events:auto;overflow:auto;white-space:nowrap}
.wi-top strong,.wi-heading strong{font-size:17px;color:#eef5ff;margin-right:auto}
.wi-top button{display:flex;align-items:center;gap:8px}
.wi-top select:disabled{color:#b9cadf;opacity:1}
.wi-stage{position:absolute;inset:calc(var(--cap) + 58px) var(--pack) 80px 0;display:flex;justify-content:space-between;padding:0 2%}
.wi-stage>div{display:flex;flex-direction:column;gap:8px;justify-content:center}
.characters-view .wi-slot,.wi-grid button{position:relative;display:flex;align-items:center;justify-content:center;flex-direction:column;gap:2px;padding:5px;border-radius:9px;background:linear-gradient(145deg,#1a283a,#0c1523);overflow:hidden}
.characters-view .wi-slot{height:min(106px,15%);width:100px;box-shadow:0 4px 16px #0003;border-color:#43566c}
.characters-view .wi-slot[data-empty=true]{border-style:dashed;color:#9aacbf;background:#0c1422bb}
.characters-view .wi-slot[data-match=true]{box-shadow:0 0 22px #21e8c467;border:2px solid var(--jade);background:#174541}
.wi-icon{position:relative;display:grid;place-items:center;width:100%;height:56px;color:#cfdfef;isolation:isolate;overflow:hidden;border-radius:5px}
.wi-icon img{position:absolute;inset:0;width:100%;height:100%;object-fit:cover;opacity:.82;z-index:-1}
.characters-view .wi-icon svg{width:29px;height:29px;filter:drop-shadow(0 0 3px black) drop-shadow(0 1px 1px black);color:white}
[data-empty=true] .wi-icon svg{color:#778ba3}
.characters-view b{font-size:12px;font-weight:600}
.characters-view small{color:#95acc4;font-size:11px}
.characters-view .wi-pack{pointer-events:auto;position:absolute;top:var(--cap);right:0;bottom:0;width:var(--pack);padding:16px;background:#101824;border-left:1px solid #344157;display:flex;flex-direction:column;gap:12px;overflow:auto}
.wi-heading,.wi-hint,.wi-grid p{color:#9bb1c9;font-size:13px}
.wi-heading button{font-size:18px;padding:2px 10px}
.wi-outfits{display:grid;gap:8px;padding:0 0 12px;border-bottom:1px solid #2b3c50}
.wi-outfits label{display:flex;gap:8px;align-items:center;color:#b9cadf;font-size:13px}
.wi-outfits select{min-width:0;flex:1;font-size:13px}
.wi-outfit-actions{display:flex;flex-wrap:wrap;gap:5px}
.wi-outfit-actions button{padding:6px 8px;font-size:12px;flex:auto}
.wi-outfit-actions .wi-save-outfit:enabled{background:#105449;color:#abfff1;border-color:#2da992}
.wi-outfits small[data-dirty=true]{color:#ffc578}
.wi-tabs{flex-wrap:wrap;gap:6px}
.wi-tabs button{padding:5px 9px;font-size:13px}
.wi-pack input{width:100%;background:#0b1320;cursor:text}
.wi-grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(105px,1fr));flex:1;overflow:auto;align-content:start;gap:7px;min-height:145px;padding-right:4px}
.wi-grid button{height:120px;cursor:grab}
.characters-view .wi-game{width:42px;height:42px;object-fit:contain;min-height:0}
.wi-grid b{line-height:14px;max-height:42px;overflow:hidden;overflow-wrap:anywhere;white-space:normal}
.wi-grid button:disabled{opacity:.55;cursor:default}
.wi-slot small{overflow:hidden;text-overflow:ellipsis;white-space:nowrap;max-width:100%}
.wi-grid button>svg{position:absolute;top:6px;right:6px;background:#173e37;border-radius:50%}
.wi-grid p{grid-column:1/-1}
.wi-hint{border-top:1px solid #304055;padding-top:12px}
.wi-message{max-width:calc(100% - var(--pack) - 250px);overflow-wrap:anywhere;position:absolute;top:calc(var(--cap) + 12px);left:calc((100% - var(--pack)) / 2);transform:translateX(-50%);padding:7px;background:#201b16;color:#ffc578;border-radius:5px}
@media(max-height:740px){.wi-stage{bottom:92px}.characters-view .wi-slot small{display:none}.wi-stage>div{gap:4px}.wi-slot .wi-icon svg{height:21px}}
@media(max-width:1050px){.characters-view .wi-slot{width:76px}.wi-stage{padding:0 6px}.characters-view b{font-size:11px}}
`
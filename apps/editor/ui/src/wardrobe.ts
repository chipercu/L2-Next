export const armor={chest:[0,1],legs:[2],hands:[3],feet:[4]};
export type Slot=keyof typeof armor|"face"|"hair"|"color"|"weapon"|"shield"|"cloak"|"hair1"|"hair2";
export type Item={slot:Slot;code:string;ids:string[];refs?:string[];gear?:Equipment;parts?:Piece[];image?:string};
export type AssetRef={name:string;id:string;path:string;image?:string};
export function armorItems(body:string,refs:Record<number,string>,assets:AssetRef[]){
 const items:Item[]=[];
 const byPath=new Map(assets.map(a=>[a.path.toLowerCase(),a]));
 for(const slot of Object.keys(armor) as (keyof typeof armor)[]){
  const paths=armor[slot].map(i=>refs[i]?.toLowerCase().replaceAll(".","/"));
  if(!paths.every(p=>p?.startsWith(body.toLowerCase()+"/")&&/_m\d+_t\d+_/.test(p)))continue;
  const pattern=paths[0].replace(/_t\d+_/,"_t#_");
  for(const path of byPath.keys()){
   if(path.replace(/_t\d+_/,"_t#_")!=="materials/"+pattern+".json")continue;
   const code=path.match(/_t(\d+)_/)![1];
   const pair=paths.map(p=>byPath.get("materials/"+p.replace(/_t\d+_/,"_t"+code+"_")+".json"));
   if(pair.every(Boolean))items.push({slot,code,refs:pair.map(x=>body.toLowerCase()+"."+x!.path.split("/").pop()!.slice(0,-5).toLowerCase()),ids:pair.map(x=>x!.id),image:pair[0]?.image})
  }
 }
 return items.sort((a,b)=>a.code.localeCompare(b.code))
}
export function targets(x:Item):Slot[]{
 if(x.gear?.slot==="onepiece"||x.gear?.slot==="fullarmor")return ["chest","legs"];
 if(x.gear?.slot==="lrhand")return ["weapon","shield"];
 if(x.gear?.slot==="hairall")return ["hair1","hair2"];
 return [x.slot]
}
export function unequip(current:Partial<Record<Slot,string>>,slot:Slot){
 const next={...current};
 const code=next[slot];
 delete next[slot];
 if(code?.startsWith("#"))for(const key of Object.keys(next) as Slot[])if(next[key]===code)delete next[key];
 return next;
}
export function equip(current:Partial<Record<Slot,string>>,item:Item,target:Slot){
 if(!targets(item).includes(target))return current;
 let next=current;
 for(const s of targets(item))next=unequip(next,s);
 for(const s of targets(item))next[s]=item.code;
 if(target==="hair")next.color="00";
 return next;
}


export type CloakFit="HEAVY"|"LIGHT"|"MAGIC";
type ShoulderSocket="rr"|"ar"|"hr"|"sr";
export type Equipment={shoulders?:[string,string,ShoulderSocket][];skirt?:[string,string];armorType?:string|null;name:string;id:number;slot:string;icon:string;image:string|null;meshes?:string[][]|null;hideMask?:number;hand?:number|null;counts?:number[]|null;looks:string[][]|null};
export function equipmentIndex(rows:Equipment[],items:Item[],profile:number){
 const byAppearance=new Map<string,Equipment>();
 const slots:Record<string,Slot>={chest:"chest",legs:"legs",feet:"feet",gloves:"hands"};
 const variants=new Map(items.filter(x=>x.refs).map(x=>[x.slot+":"+x.refs!.join("|"),x.slot+x.code]));
 for(const row of rows){
  const refs=row.looks?.[profile];
  if(!refs||!slots[row.slot])continue;
  const key=variants.get(slots[row.slot]+":"+refs.join("|").toLowerCase());
  if(!key)continue;
  const prior=byAppearance.get(key);
  if(!prior||row.id<prior.id)byAppearance.set(key,row);
 }
 return byAppearance;
}

export type Piece={attachment?:{shoulder:ShoulderSocket}|{stowedRight:number}|{stowedLeft:number}|{fistRight:number}|{fistLeft:number}|"right"|"left"|"shield"|"cape"|"bodyBack";id:string;sections:number[];surfaces:Record<number,string>;head_style?:number};
type PartModel={boneCount?:number;hasHead?:boolean;path:string;id:string;sections:number;slot_numbers?:number[];bones?:string[]};
function ref(path:string){const p=path.toLowerCase().split("/");return p[1]+"."+p.at(-1)!.replace(/\.[^.]+$/,"")}
function lookup<T extends {path:string}>(rows:T[]){
 const index=new Map<string,T|null>();
 for(const x of rows){const key=ref(x.path);index.set(key,index.has(key)?null:x)}
 return index
}

export function cloakFit(rows:Equipment[],chest?:string):CloakFit{
 const type=chest&&rows.find(row=>"#"+row.id===chest)?.armorType;
 return type==="HEAVY"||type==="MAGIC"?type:"LIGHT";
}
export function wardrobe(rows:Equipment[],sex:number,models:PartModel[],assets:AssetRef[],fit:CloakFit="LIGHT"){
 const mesh=lookup(models.filter(x=>x.path.startsWith("skeletal-meshes/")));
 const surfaces=lookup(assets);
 const slots:Record<string,Slot>={chest:"chest",legs:"legs",gloves:"hands",feet:"feet",onepiece:"chest",fullarmor:"chest",hair:"hair1",hair2:"hair2",hairall:"hair1",rhand:"weapon",lrhand:"weapon",lhand:"shield",back:"cloak"};
 const items:Item[]=[];
 for(const gear of rows){
 const slot=slots[gear.slot],head=slot==="hair1"||slot==="hair2";
 if(!slot)continue;
 const column=gear.hand!=null?0:sex;
 const mount=slot==="weapon"||slot==="shield"||slot==="cloak";
 if(mount&&(!gear.meshes?.[column]?.length||gear.meshes[column].some(v=>!v||v.toLowerCase()==="none")))continue;
 let modelRefs=gear.meshes?.[column],looks=gear.looks?.[column];
 // Salvation preview convention, including sets where multiple slots reuse a mesh.
 if(slot==="cloak"&&modelRefs?.length===6&&(looks?.length===6||looks?.length===9)&&modelRefs.every((v,i)=>/simulation\./i.test(v)===(i%2===1))){
 const start={HEAVY:0,LIGHT:2,MAGIC:4}[fit];
 modelRefs=modelRefs.slice(start,start+2);
 const pair=looks.slice(start,start+2);
 // Guild crests occupy a separate block after the three mount/cloth pairs.
 looks=looks.length===9?[...pair,looks[6+start/2]]:pair;
 }
 // Kamael one-piece Armorgrp lists upper, lower, upper trim. The two
 // sections of the upper mesh precede the lower mesh in the assembled model.
 if(gear.skirt&&modelRefs?.length===2&&looks?.length===3&&/_u$/i.test(modelRefs[0])&&/_l$/i.test(modelRefs[1])
    &&/_u$/i.test(looks[0])&&/_l$/i.test(looks[1])&&looks[2].toLowerCase()===gear.skirt[1].toLowerCase()){
  looks=[looks[0],looks[2],looks[1]];
 }
 const parts:Piece[]=[];
 let cursor=0;
 if(modelRefs?.length&&looks?.length){
 for(const [i,name] of modelRefs.entries()){
 if(/simulation\./i.test(name)){
 if(slot!=="cloak"||modelRefs.length!==2||i!==1||parts.length!==1)break;
 const selected=looks.slice(cursor);
 if(!selected.length||selected.length>2)break;
 const surfacesBySlot:Record<number,string>={};
 for(const [slot,ref] of selected.entries()){
 const key=ref.toLowerCase().split(".");
 const mat=surfaces.get(key[0]+"."+key.at(-1));
 if(mat)surfacesBySlot[slot]=mat.id
 }
 if(Object.keys(surfacesBySlot).length!==selected.length)break;
 parts.push({id:"cloth:"+name,sections:selected.map((_,i)=>i),surfaces:surfacesBySlot});
 cursor+=selected.length;
 continue;
 }
 const model=mesh.get(name.toLowerCase());
 if(!model||head&&!(model.boneCount??model.bones?.length))break;
 const rigidHead=head&&(model.boneCount??model.bones?.length)===1;
 if(head&&!rigidHead&&!model.hasHead&&!model.bones?.some(n=>n.toLowerCase().replaceAll(" ","_")==="bip01_head"))break;
 const sections=Array.from({length:model.sections},(_,i)=>i);
 const indices=sections.map(i=>model.slot_numbers?.[i]??i);
 const count=gear.counts?.[i]??(1+Math.max(...indices));
 if(indices.some(n=>n<0||n>=count))break;
 const ids=indices.map(i=>{
 const key=looks[cursor+i]?.toLowerCase().split(".");
 if(!key)return;
 return surfaces.get(key[0]+"."+key.at(-1))?.id
 });
 if(ids.some(id=>!id))break;
 const attachment=slot==="cloak"?(name.toLowerCase().startsWith("lineageweapons.")?"cape":"bodyBack"):slot==="shield"?"shield":slot==="weapon"?(i===1||gear.hand===5?"left":"right"):undefined;
 if(mount&&i>1)break;
 parts.push({id:model.id,attachment,...(rigidHead?{head_style:0}:{}),sections,surfaces:Object.fromEntries(ids.map((id,i)=>[i,id!]))});
 // A skinned single headpiece can list unused hair overrides beyond its actual slots.
 cursor+=head&&!rigidHead&&modelRefs.length===1?looks.length:count
 }
 }
 const ready=parts.length&&parts.length===modelRefs?.length&&cursor===looks?.length;
 if(ready||head||mount)items.push({slot,code:"#"+gear.id,gear,ids:[],parts:ready?parts:undefined})
 }
 return items.sort((a,b)=>Number(!a.parts)-Number(!b.parts))
}

export type CharacterData={
 profiles:Record<number,{name:string;radius:number;half:number}>;
 weapons:Record<number,[number,number]>;
 right:Record<number,{bone:string}>;
 left:Record<number,{bone:string}>;
};
export function characterFrame(data:CharacterData|null|undefined,index:number|undefined,common:boolean){
 if(index==null||!data)return;
 const d=data.profiles[index];
 if(!d)return;
 const height=2*(common?Math.max(...Object.values(data.profiles).map(p=>p.half)):d.half);
 return {...d,height}
}
export function weaponFit(data:CharacterData|null|undefined,index:number,bones:string[],item?:Item){
 if(!data||item?.slot!=="weapon"||!item.gear||!item.parts?.length)return;
 const id=item.gear.id,row=data.weapons[id];
 if(!row||row[0]!==item.gear.hand)return;
 const [hand,scale]=row;
 if(hand===7&&scale!==1&&data.profiles[index]?.name==="FErtheia")return {id,scale};
 if(hand!==1&&hand!==3)return;
 const available=new Set(bones.map(n=>n.toLowerCase().replaceAll(" ","_")));
 if(item.parts.every(p=>{
 const side=p.attachment==="right"?data.right:p.attachment==="left"?data.left:undefined;
 return side?.[hand]&&available.has(side[hand].bone)
 }))return {id,scale:1};
}
export function placeWeapon(piece:Piece,id:number,stow:boolean):Piece{
 const left=piece.attachment==="left";
 return {...piece,attachment:stow?(left?{stowedLeft:id}:{stowedRight:id}):(left?{fistLeft:id}:{fistRight:id})}
}

// A wing belongs to the body. No equipment slot or hair/armor mask can replace it.
export function bodyWing(body:string,models:PartModel[],images:{path:string;id:string;digest:string}[]):Piece|null|undefined{
 const key=body.toLowerCase();
 if(key!=="fkamael"&&key!=="mkamael")return;
 const model=models.find(m=>m.path.toLowerCase()===`skeletal-meshes/kamael/${key}_m000_w_ad00.glb`);
 const image=images.find(i=>i.digest&&i.path.toLowerCase()===`textures/${key}/wing/${key}_m000_t00_w.png`);
 if(!model||model.sections!==1||(model.boneCount??model.bones?.length)!==18||!image)return null;
 return {id:model.id,sections:[0],surfaces:{0:image.id}};
}

// Occupying hair1 and hair2 only controls which accessories can coexist.
export function hairParts(base:number[],style:Piece[]|undefined,dye:string[]|undefined,visibility:string,mask:number){
 const hide=visibility==="hide"||visibility==="auto"&&!!(mask&32);
 const hidden=hide||style?base:[];
 const parts=hide?[]:(style??[]).map((p,i)=>dye&&dye.length===style?.length?{...p,surfaces:{0:dye[i]}}:p);
 const surfaces:Record<number,string>={};
 if(!style&&!hide&&dye?.length===base.length)base.forEach((n,i)=>surfaces[n]=dye[i]);
 return {hidden,parts,surfaces};
}

export type HairRows=Record<string,[string,string][]>;
export function garmentIndex(models:PartModel[],assets:AssetRef[]){
 const mesh=lookup(models.filter(m=>m.path.startsWith("skeletal-meshes/")));
 const surfaces=lookup(assets);
 return (pair:[string,string],color?:string):Piece|undefined=>{
  const [name,look]=pair.map(v=>{const s=v.toLowerCase().split(".");return s[0]+"."+s.at(-1)});
  const m=mesh.get(name);
  const tex=surfaces.get(color?look.replace(/_t00(?=_|$)/,"_t"+color):look)??surfaces.get(look);
  if(!m||m.sections!==1||!tex)return;
  return {id:m.id,sections:[0],surfaces:{0:tex.id}};
 }
}
// Chargrp and Hairaccessorylocgrp share zero-based style numbers.
export function hairStyleIndex(hair:string){
 const index=Number(hair);
 return Number.isInteger(index)&&index>=0&&index<15?index:0;
}
export function underHat(rows:HairRows,gear:Equipment|undefined,profile:number,hair:string,color:string,resolve:ReturnType<typeof garmentIndex>){
 if(gear?.slot!=="hairall")return;
 const variant=gear.meshes?.[profile]?.[0]?.match(/_m00([0-9])(?:_a)?$/i)?.[1];
 // Only replace a style for fitted caps. A circlet occupying both slots
 // is not sufficient evidence for removing either part of the selected hair.
 if(!variant||!["2","3","7"].includes(variant))return;
 const pairs=rows[variant+":"+Number(hair)];
 if(!pairs?.length)return;
 const pieces=pairs.map(p=>resolve(p,color));
 if(pieces.every((p):p is Piece=>p!==undefined))return pieces;
 return null;
}
export function shoulderParts(chest:Equipment|undefined,resolve:ReturnType<typeof garmentIndex>){
 const parts:Piece[]=[];
 const missing:string[]=[];
 for(const [mesh,material,shoulder] of chest?.shoulders??[]){
  const part=resolve([mesh,material]);
  if(part)parts.push({...part,attachment:{shoulder}});
  else missing.push(mesh+" / "+material);
 }
 return {parts,missing};
}
export function waistPanels(body:string,upper:string|undefined,gear:Equipment|undefined,resolve:ReturnType<typeof garmentIndex>){
 if(!/^[fm]kamael$/i.test(body))return;
 if(gear)return gear.skirt?resolve(gear.skirt)??null:undefined;
 const model=upper?.split(".").at(-1)?.match(/^([fm]kamael_m\d{3})_t\w+_ut$/i);
 if(!model||!upper)return;
 return resolve(["Kamael."+model[1]+"_l_ad00",upper])??null;
}

export type Selection=Partial<Record<Slot,string>>;
export type OutfitKind="bare"|"create"|"mage";
export type Outfit={initial:Selection;saved:Selection|null;revision:number};
export type Outfits={body:Record<keyof typeof armor,[string,string]>;sets:Partial<Record<OutfitKind,Outfit>>;adapted:boolean};

// A full suit may have no separate leg ID and a two-handed weapon may
// have either zero or the same ID in the left hand in CharCreategrp.
export function outfitSelection(source:Selection,index:Map<string,Item>):Selection{
 const result={...source};
 for(const code of new Set(Object.values(source))){
  const item=index.get(code);
  if(item)for(const target of targets(item))result[target]=code;
 }
 return result;
}
export function sameOutfit(a:Selection,b:Selection){
 return Object.keys(a).length===Object.keys(b).length&&(Object.keys(a) as Slot[]).every(k=>a[k]===b[k]);
}
export function uncoveredParts(outfits:Outfits|undefined,selection:Selection,index:Map<string,Item>,resolve:ReturnType<typeof garmentIndex>){
 const parts:Partial<Record<keyof typeof armor,Piece>>={};
 const missing:string[]=[];
 if(outfits){
  for(const slot of Object.keys(armor) as (keyof typeof armor)[]){
   const code=selection[slot];
   if(code&&index.get(code)?.parts)continue;
   const pair=outfits.body[slot],part=resolve(pair);
   if(part)parts[slot]=part;
   else missing.push(pair.join(" / "));
  }
  for(const code of new Set(Object.values(selection)))if(code.startsWith("#")&&!index.get(code)?.parts)missing.push(code);
 }
 return {parts,missing};
}

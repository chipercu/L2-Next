import test from "node:test";
import assert from "node:assert/strict";
import {outfitSelection,sameOutfit,uncoveredParts,type Equipment,type CharacterData,type HairRows,garmentIndex,hairStyleIndex,underHat,shoulderParts,waistPanels,bodyWing,hairParts,characterFrame,placeWeapon,weaponFit,cloakFit,wardrobe,unequip,equipmentIndex,armorItems,equip,type Item} from "../src/wardrobe.ts";
test("headwear uses the selected zero-based style within the 15 client rows",()=>{
 assert.deepEqual(["000","001","006","014","015"].map(hairStyleIndex),[0,1,6,14,0]);
});
const item:Item={slot:"chest",ids:["a","b"],code:"402"};
test("only compatible drops change current appearance",()=>{
 const state={feet:"802",color:"02"};
 assert.equal(equip(state,item,"feet"),state);
 assert.deepEqual(equip(state,item,"chest"),{...state,chest:"402"});
 assert.equal(equip(state,{...item,slot:"hair"},"hair").color,"00");
});
test("chest requires both sections from the same material family",()=>{
 const refs={0:"Body.Top.T_m015_t802_u",1:"Body.Trim.T_m015_t802_ut"};
 const files=["Top/T_m015_t402_u","Trim/T_m015_t402_ut","Top/T_m015_t502_u","Trim/T_m017_t502_ut"].map((n,i)=>({path:"materials/Body/"+n+".json",name:n,id:String(i)}));
 assert.deepEqual(armorItems("Body",refs,files).map(x=>x.ids),[["0","1"]]);
 assert.deepEqual(armorItems("Other",refs,files),[]);
});

test("appearance lookup respects slot, preserves zeros and picks stable example",()=>{
 const row={slot:"gloves",id:8,icon:"Icon.armor_t004_g_i00",image:null,looks:[[],["F.Gloves"]],name:"Gloves"};
 const index=equipmentIndex([row,{...row,id:2},{...row,id:1,slot:"legs"},{...row,slot:"hairall"},{...row,id:1,looks:[["F.Gloves"],[]]}],[{slot:"hands",code:"004",refs:["f.gloves"],ids:[]}],1);
 assert.equal(index.size,1);
 assert.equal(index.get("hands004")?.id,2);
});

test("suits and headwear release both slots on replacement",()=>{
 const gear={slot:"onepiece",name:"Suit",id:1,icon:"",image:null,looks:[["T.A","T.B"]],meshes:[["M.A","M.B"]]};
 const models=["A","B"].map(id=>({id,path:"skeletal-meshes/M/"+id+".glb",sections:1}));
 const assets=["A","B"].map(id=>({id,name:id,path:"materials/T/G/"+id+".json"}));
 const [suit]=wardrobe([gear],0,models,assets);
 assert.equal(suit.parts?.length,2);
 assert.equal(wardrobe([gear],0,models,assets.slice(1)).length,0);
 const worn=equip({},suit,"legs");
 assert.deepEqual(worn,{chest:"#1",legs:"#1"});
 assert.deepEqual(equip(worn,item,"chest"),{chest:"402"});
 const hat={...suit,slot:"hair1" as const,gear:{...gear,slot:"hairall"}};
 const both=equip({hair:"003",hair2:"#2"},hat,"hair2");
 assert.deepEqual(both,{hair:"003",hair1:"#1",hair2:"#1"});
 assert.deepEqual(unequip(both,"hair1"),{hair:"003"});
 assert.deepEqual(equip(both,{slot:"hair2",code:"#3",ids:[]},"hair2"),{hair:"003",hair2:"#3"});
});

test("dual meshes use separate surface ranges and displace the shield",()=>{
 const dual={id:52,name:"dual",image:null,slot:"lrhand",icon:"",hand:3,counts:[2,1],meshes:[["W.A","W.B"]],looks:[["T.A","T.B","T.C"]]};
 const models=["A","B"].map((id,i)=>({id,path:"skeletal-meshes/W/"+id+".glb",sections:2-i}));
 const maps=["A","B","C"].map(id=>({id,name:id,path:"materials/T/"+id+".json"}));
 const [pair]=wardrobe([dual],0,models,maps);
 assert.deepEqual(pair.parts?.map(x=>x.attachment),["right","left"]);
 assert.equal(pair.parts?.[1].surfaces[0],"C");
 const both=equip({shield:"#18"},pair,"weapon");
 assert.deepEqual(both,{weapon:"#52",shield:"#52"});
 assert.deepEqual(equip(both,{slot:"shield",code:"#19",ids:[]},"shield"),{shield:"#19"});
 assert.deepEqual(equip({shield:"#18"},{slot:"weapon",code:"#1",ids:[]},"weapon"),{shield:"#18",weapon:"#1"});
});

test("cape and body-space back pieces have distinct mounts, standalone UIX is unavailable",()=>{
 const models=["LineageWeapons","BranchDarkElf"].map(id=>({path:"skeletal-meshes/"+id+"/Cape.glb",sections:1,id}));
 const assets=[{name:"Cloth",id:"cloth",path:"materials/Pack/Fabric/Cloth.json"}];
 const rows=["LineageWeapons.Cape","BranchDarkElf.Cape","FDarkElfSimulation.Cape"].map((ref,id)=>({slot:"back",id,name:ref,icon:"",image:null,looks:[["Pack.Fabric.Cloth"]],meshes:[[ref]]}));
 assert.deepEqual(wardrobe(rows,0,models,assets).map(x=>x.parts?.[0]?.attachment),["cape","bodyBack",undefined]);
});

test("cloth uses a separate surface and requires the rigid mount",()=>{
 const rows=[{slot:"back",id:13688,name:"cape",icon:"",image:null,looks:[["Pack.A","Pack.B"]],meshes:[["DarkElf.Base","FDarkElfSimulation.Cloth"]]}];
 const models=[{path:"skeletal-meshes/DarkElf/Base.glb",sections:1,id:"base"}];
 const assets=["A","B"].map(id=>({name:id,id,path:"materials/Pack/Mantle/"+id+".json"}));
 const item=wardrobe(rows,0,models,assets)[0];
 assert.equal(item.parts?.[1].id,"cloth:FDarkElfSimulation.Cloth");
 assert.equal(item.parts?.[1].surfaces[0],"B");
 assert.equal(wardrobe(rows,0,models,assets.slice(0,1))[0].parts,undefined);
 assert.equal(wardrobe(rows,0,[],assets)[0].parts,undefined);
});

test("cloak pairs follow armor type, not the model filename",()=>{
 const names=["A","B","C","D","E","F"];
 const base={slot:"back",id:1,name:"cape",icon:"",image:null,looks:[names.map(n=>"Pack."+n)],meshes:[Array(3).fill(["Elf.M","ElfSimulation.S"]).flat()]};
 const models=[{path:"skeletal-meshes/Elf/M.glb",sections:1,id:"mount"}];
 const assets=names.map(id=>({name:id,id,path:"materials/Pack/"+id+".json"}));
 for(const [i,type] of ["HEAVY","LIGHT","MAGIC"].entries()){
 const fit=cloakFit([{...base,id:2,slot:"chest",armorType:type}],"#2");
 assert.equal(fit,type);
 const parts=wardrobe([base],0,models,assets,fit)[0].parts;
 assert.deepEqual(parts?.map(p=>p.surfaces[0]),names.slice(i*2,i*2+2));
 }
 assert.equal(cloakFit([]),"LIGHT");
 assert.equal(wardrobe([base],0,models,assets.slice(2),"HEAVY")[0].parts,undefined);
 const guild={...base,looks:[[...base.looks[0],"Pack.D","Pack.E","Pack.F"]]};
 for(const [i,fit] of ["HEAVY","LIGHT","MAGIC"].entries()){
 const cloth=wardrobe([guild],0,models,assets,fit)[0].parts?.[1];
 assert.deepEqual(cloth?.sections,[0,1]);
 assert.deepEqual(cloth?.surfaces,{0:names[2*i+1],1:names[3+i]});
 }
 assert.equal(wardrobe([guild],0,models,assets.filter(x=>x.id!=="E"),"LIGHT")[0].parts,undefined);
});

test("profile column selects matching chest while weapons share a single reference",()=>{
 const common={name:"gear",icon:"",image:null};
 const armor={...common,id:1,slot:"chest",meshes:Array.from({length:19},(_,i)=>["Race.body"+i]),looks:Array.from({length:19},(_,i)=>["Race.skin"+i])};
 const weapon={...common,id:2,slot:"rhand",hand:1,meshes:[["Race.sword"]],looks:[["Race.metal"]]};
 const models=["body17","sword"].map(id=>({id,sections:1,path:"skeletal-meshes/Race/"+id+".glb"}));
 const surfaces=["skin17","metal"].map(id=>({id,name:id,path:"materials/Race/"+id+".json"}));
 assert.deepEqual(wardrobe([armor,weapon],17,models,surfaces).map(x=>x.parts?.[0].id),["body17","sword"]);
 assert.deepEqual(wardrobe([armor,weapon],3,models,surfaces).map(x=>x.parts?.[0].id),["sword"]);
});

test("rigid headpieces use the hair placement, skinned ones keep the body joints",()=>{
 const row={name:"mask",id:5808,slot:"hair",icon:"",image:null,meshes:[["A.mask"]],looks:[["A.surface","A.unused"]]};
 const model={id:"mask",sections:1,path:"skeletal-meshes/A/mask.glb"};
 const assets=[{id:"surface",name:"surface",path:"textures/A/surface.png"}];
 const resolve=(bones:string[],looks=row.looks,sections=1)=>wardrobe([{...row,looks}],0,[{...model,bones,sections}],assets)[0].parts?.[0];
 assert.equal(resolve(["single"],[["A.surface"]])?.head_style,0);
 assert.equal(resolve(["single"]),undefined);
 const rig=["Bip01","Bip01 Head"];
 assert.deepEqual(resolve(rig)?.surfaces,{0:"surface"});
 assert.equal(resolve(rig)?.head_style,undefined);
 assert.equal(resolve(rig,row.looks,2),undefined);
 assert.equal(resolve(["unknown","unknown2"]),undefined);
});

test("common frame uses tallest cylinder without changing body dimensions",()=>{
 const d={profiles:{10:{name:"MOrc",radius:11,half:28},4:{name:"MDwarf",radius:9,half:18}},weapons:{},right:{},left:{}};
 assert.equal(characterFrame(d,4,true)?.height,56);
 assert.equal(characterFrame(d,4,false)?.height,36);
 assert.equal(characterFrame(d,4,true)?.radius,9);
 assert.equal(characterFrame(d,undefined,true),undefined);
 assert.equal(characterFrame(null,4,true),undefined);
});
test("sheathing requires bones for each piece and fist scaling is Ertheia-only",()=>{
 const data:CharacterData={profiles:{17:{name:"FErtheia",radius:7,half:19.5}},weapons:{52:[3,1],253:[7,0.7]},right:{3:{bone:"cape_bone"}},left:{3:{bone:"cape_bone"}}};
 const pair:Item={slot:"weapon",code:"#52",ids:[],gear:{id:52,hand:3} as Equipment,parts:[{id:"a",sections:[0],surfaces:{},attachment:"right"},{id:"b",sections:[0],surfaces:{},attachment:"left"}]};
 assert.equal(weaponFit(data,3,[],pair),undefined);
 assert.deepEqual(weaponFit(data,3,["Cape_Bone"],pair),{id:52,scale:1});
 assert.deepEqual(placeWeapon(pair.parts![1],52,true).attachment,{stowedLeft:52});
 const fists={...pair,gear:{id:253,hand:7} as Equipment};
 assert.equal(weaponFit(data,3,[],fists),undefined);
 assert.equal(weaponFit(data,17,[],fists)?.scale,0.7);
 assert.deepEqual(placeWeapon(pair.parts![0],253,false).attachment,{fistRight:253});
});

test("hairall takes both slots and keeps both hair sections unless explicitly masked",()=>{
 const head:Item={slot:"hair1",code:"#7836",ids:[],gear:{id:7836,slot:"hairall",hideMask:0,name:"cap",icon:"",image:null,looks:null}};
 assert.deepEqual(equip({},head,"hair2"),{hair1:"#7836",hair2:"#7836"});
 const style=["ah","bh"].map(id=>({id,sections:[0],surfaces:{0:id}}));
 const dye=["redA","redB"];
 assert.deepEqual(hairParts([6,7],undefined,dye,"auto",head.gear!.hideMask!),{hidden:[],parts:[],surfaces:{6:"redA",7:"redB"}});
 assert.deepEqual(hairParts([6,7],style,dye,"auto",0).parts.map(p=>[p.id,p.surfaces[0]]),[["ah","redA"],["bh","redB"]]);
 assert.deepEqual(hairParts([6,7],style,dye,"auto",32),{hidden:[6,7],parts:[],surfaces:{}});
 assert.deepEqual(hairParts([6],style,undefined,"show",32).parts,style);
 assert.deepEqual(hairParts([6],undefined,undefined,"hide",0).hidden,[6]);
});
test("Kamael wing is sex-specific and requires its own body model and texture",()=>{
 const mesh={id:"wing",path:"skeletal-meshes/Kamael/FKamael_m000_w_ad00.glb",sections:1,boneCount:18};
 const tex={id:"feather",path:"textures/FKamael/Wing/FKamael_m000_t00_w.png",digest:"png"};
 assert.deepEqual(bodyWing("FKamael",[mesh],[tex]),{id:"wing",sections:[0],surfaces:{0:"feather"}});
 assert.equal(bodyWing("MKamael",[mesh],[tex]),null);
 assert.equal(bodyWing("FKamael",[mesh],[]),null);
 assert.equal(bodyWing("FKamael",[{...mesh,boneCount:1}],[tex]),null);
 assert.equal(bodyWing("FElf",[mesh],[tex]),undefined);
});

test("hair under a fitted cap uses both references from Chargrp including a distinct texture model and color",()=>{
 const mesh={id:"cut",path:"skeletal-meshes/Kamael/FKamael_m008_m00_bh.glb",sections:1};
 const tex={name:"hair",id:"black",path:"textures/FKamael/Hair/FKamael_m009_t02_m00_bh.png"};
 const resolve=garmentIndex([mesh],[tex]);
 const rows:HairRows={"3:1":[["Kamael.FKamael_m008_m00_bh","FKamael.FKamael_m009_t00_m00_bh"]]};
 const hat:Equipment={id:1,name:"cap",slot:"hairall",icon:"",image:null,looks:null,meshes:[["LineageAccessory.hat_m003_a"]]};
 assert.deepEqual(underHat(rows,hat,0,"001","02",resolve),[{id:"cut",sections:[0],surfaces:{0:"black"}}]);
 assert.equal(underHat(rows,hat,0,"001","00",resolve),null);
 assert.equal(underHat(rows,{...hat,meshes:[["LineageAccessory.circlet_m001_a"]]},0,"001","02",resolve),undefined);
 assert.equal(underHat(rows,undefined,0,"001","02",resolve),undefined);
});
test("Kamael waist panels follow Armorgrp when the chest changes",()=>{
 const mesh={id:"panels",path:"skeletal-meshes/Kamael/FKamael_m009_l_ad00.glb",sections:1};
 const tex={name:"fabric",id:"ut",path:"materials/FKamael/UpBodyTop/FKamael_m009_t101_ut.json"};
 const resolve=garmentIndex([mesh],[tex]);
 const gear:Equipment={id:21,name:"chest",slot:"chest",icon:"",image:null,looks:null};
 assert.equal(waistPanels("FKamael","FKamael.UpBodyTop.FKamael_m009_t101_ut",undefined,resolve)?.id,"panels");
 assert.equal(waistPanels("FKamael","FKamael.UpBodyTop.FKamael_m009_t101_ut",gear,resolve),undefined);
 assert.equal(waistPanels("FKamael",undefined,{...gear,skirt:["Kamael.FKamael_m009_l_ad00","FKamael.FKamael_m009_t101_ut"]},resolve)?.surfaces[0],"ut");
 assert.equal(waistPanels("FElf",undefined,gear,resolve),undefined);
});

test("Kamael one-piece trim stays on the torso and waist panels",()=>{
 const gear:Equipment={id:356,name:"full",slot:"onepiece",icon:"",image:null,meshes:[["Kamael.FKamael_m003_u","Kamael.FKamael_m003_l"]],looks:[["FKamael.m_u","FKamael.m_l","FKamael.m_ut"]],skirt:["Kamael.FKamael_m003_l_ad00","FKamael.m_ut"]};
 const models=["u","l"].map(id=>({id,path:"skeletal-meshes/Kamael/FKamael_m003_"+id+".glb",sections:id==="u"?2:1}));
 const assets=["u","l","ut"].map(id=>({name:id,id,path:"materials/FKamael/m_"+id+".json"}));
 assert.deepEqual(wardrobe([gear],0,models,assets)[0].parts?.map(p=>p.surfaces),[{0:"u",1:"ut"},{0:"l"}]);
});

test("shoulders follow the chest, preserve side and use the supplied material package",()=>{
 const mesh="Kamael.FKamael_m009_Lrr_ad00",surface="MKamael.MKamael_m005_Lrr_ad00_t101_a";
 const resolve=garmentIndex([{id:"pad",sections:1,path:"skeletal-meshes/Kamael/FKamael_m009_Lrr_ad00.glb"}],
  [{id:"gold",name:"gold",path:"materials/MKamael/Attach/MKamael_m005_Lrr_ad00_t101_a.json"}]);
 const chest:Equipment={id:9416,name:"Dynasty",slot:"chest",looks:null,image:null,icon:"",shoulders:[[mesh,surface,"rr"]]};
 const pieces=shoulderParts(chest,resolve);
 assert.deepEqual(pieces,{parts:[{id:"pad",sections:[0],surfaces:{0:"gold"},attachment:{shoulder:"rr"}}],missing:[]});
 assert.deepEqual(shoulderParts(undefined,resolve),{parts:[],missing:[]});
 assert.deepEqual(shoulderParts({...chest,shoulders:[[mesh,surface,"ar"],[mesh,"missing","rr"]]},resolve),{
  parts:[{...pieces.parts[0],attachment:{shoulder:"ar"}}],missing:[mesh+" / missing"]});
});

test("scene outfits fill both slots for full suits and two-handed weapons",()=>{
 const gear=(slot:string,id:number):Item=>({slot:slot==="onepiece"?"chest":"weapon",ids:[],code:"#"+id,gear:{id,slot,name:"",image:null,icon:"",looks:null},parts:[]});
 const index=new Map([["#401",gear("onepiece",401)],["#266",gear("lrhand",266)]]);
 const initial={chest:"#401",weapon:"#266"};
 const resolved=outfitSelection(initial,index);
 assert.deepEqual(resolved,{...initial,legs:"#401",shield:"#266"});
 assert.ok(sameOutfit(resolved,{shield:"#266",weapon:"#266",legs:"#401",chest:"#401"}));
 assert.ok(!sameOutfit(resolved,initial));
 const pair:[string,string]=["PC.chest","Skin.base"];
 const source={body:{chest:pair,legs:pair,hands:pair,feet:pair},sets:{},adapted:false};
 const resolve=()=>({id:"body",sections:[0],surfaces:{0:"skin"}});
 assert.deepEqual(Object.keys(uncoveredParts(source,resolved,index,resolve).parts),["hands","feet"]);
 assert.equal(Object.keys(uncoveredParts(source,unequip(resolved,"legs"),index,resolve).parts).length,4);
 assert.deepEqual(uncoveredParts(source,{weapon:"#404"},index,resolve).missing,["#404"]);
});

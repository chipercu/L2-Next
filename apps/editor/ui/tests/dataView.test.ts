import test from "node:test";
import assert from "node:assert/strict";
import {destination,orderBy,pageOffset,start,views} from "../src/dataView.ts";

test("whole table sort cycles without losing the linked effect or search",()=>{
 const v={...start("emitters","fx",32),offset:32,query:"light",field:"name"};
 const asc=orderBy(v,"rate");
 assert.deepEqual(asc,{...v,offset:0,sort:"rate"});
 const desc=orderBy(asc,"rate");
 assert.equal(desc.desc,true);
 assert.deepEqual(orderBy(desc,"rate"),{...v,offset:0});
 assert.equal(orderBy(desc,"name").desc,false);
});
test("jump to last partial page and clamp invalid page numbers",()=>{
 assert.equal(pageOffset(99999,64,727577),727552);
 assert.equal(pageOffset(2,64,64),0);
 assert.equal(pageOffset(0,128,0),0);
 assert.equal(pageOffset(3,32,70),64);
});
test("relations have a destination among the visible projections",()=>{
 assert.equal(new Set(views.map(v=>v[0])).size,15);
 for(const [table,column,target] of [
  ["assets","id","dependencies"],["dependencies","target","assets"],
  ["item_names","id","client_equipment_refs"],["client_equipment_refs","item","item_names"],
  ["effects","path","emitters"],["emitters","child","emitters"],
  ["clip_notifications","clip","dependencies"],["mesh_slots","resolved","dependencies"]
 ]){
  assert.equal(destination(table,column),target);
  assert(views.some(v=>v[0]===target));
 }
 assert.equal(destination("config_values","key"),"");
});

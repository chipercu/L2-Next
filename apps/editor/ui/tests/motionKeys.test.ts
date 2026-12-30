import test from "node:test";
import assert from "node:assert/strict";
import {angles,rotation,moveKey} from "../src/motionKeys.ts";
test("Euler controls preserve rotations including vertical poses",()=>{
 for(const a of [[20,-35,57],[40,90,10],[-30,-90,71],[130,150,50]]){
 const q=rotation(a),r=rotation(angles(q));
 assert.ok(Math.abs(Math.abs(q.reduce((s,x,i)=>s+x*r[i],0))-1)<1e-9)
 }
});
test("moving keys preserves ordering, swaps occupied poses and protects origin",()=>{
 const v={t:[0,2,4],p:[[1],[2],[3]],q:[[5],[6],[7]]};
 moveKey(v,1,4);assert.deepEqual(v.p,[[1],[3],[2]]);
 moveKey(v,2,1);assert.deepEqual(v.q,[[5],[6],[7]]);
 moveKey(v,0,3);moveKey(v,1,0);assert.deepEqual(v.t,[0,1,2]);
 v.p=[[1]];moveKey(v,1,3);assert.deepEqual(v.p,[[1]]);
});

import {turnKey} from "../src/motionKeys.ts";
test("local dial preserves source track and rotates around local X",()=>{
 const v={t:[0],q:[rotation([0,0,90])],p:[[0,0,0]]};
 const changed=turnKey(v,0,8,0,Math.PI/2,false);
 assert.deepEqual(angles(changed.q[0]).map(Math.round),[90,0,90]);
 assert.equal(v.q[0][0],0);
 assert.throws(()=>turnKey(v,1,8,0,1,false));
});
test("auto key interpolates position and rotation over the loop boundary",()=>{
 const v={t:[0,4],q:[rotation([0,0,0]),rotation([0,0,90])],p:[[0,0,0],[4,0,0]]};
 for(const f of [2,6]){
 const next=turnKey(v,f,8,2,Math.PI/4,true);
 const i=next.t.indexOf(f);
 assert.equal(Math.round(angles(next.q[i])[2]),90);
 assert.equal(next.p[i][0],2);
 }
 assert.equal(v.t.length,2);
});

import {rangeEdit} from "../src/motionKeys.ts";
test("range edits keep dense keys, fixed root and constant position",()=>{
 const v={t:[0,1,2,3,4],p:[[3]],q:[[0],[1],[2],[3],[4]]};
 const r=rangeEdit(v,1,2,1,5);
 assert.deepEqual(r.q,[[0],[3],[1],[2],[4]]);
 assert.deepEqual(rangeEdit(r,2,3,-1,5),v);
 assert.deepEqual(rangeEdit(v,1,3,null,5).t,[0,4]);
 assert.throws(()=>rangeEdit(v,1,2,-1,5));
 assert.throws(()=>rangeEdit(v,0,2,null,5));
});

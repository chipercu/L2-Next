import {test} from "node:test";
import assert from "node:assert/strict";
import {runPackageQueue} from "../src/importQueue.ts";
const selection=()=>new Map([[4,new Set([5,6])],[3,new Set([8])],[7,new Set([9])]]);
const report=(key,ready,files=1)=>({digest:"plan-"+key,files,report:{ready,skipped:[],issues:[],materials:0,textures:0,levels:0}});
test("each plan uses the project after the previous commit; errors retain the affected package",async()=>{
 const calls=[];
 const r=await runPackageQueue(selection(),async(job,digest)=>{
  calls.push([job.key,digest]);
  if(job.key===3)throw Error("bad package");
  await Promise.resolve();
  return report(job.key,[job.indices[0],123]);
 },()=>true,()=>false,()=>true);
 assert.deepEqual(calls,[[4,undefined],[4,"plan-4"],[3,undefined],[7,undefined],[7,"plan-7"]]);
 assert.deepEqual(r.remaining,new Map([[4,new Set([6])],[3,new Set([8])]]));
 assert.equal(r.imported,2);assert.equal(r.failedPackages,1);
});
test("stop preserves committed package and pending selection",async()=>{
 let stop=false;
 const r=await runPackageQueue(selection(),async(job,digest)=>{
  if(digest)stop=true;
  return report(job.key,job.indices);
 },()=>true,()=>stop,()=>false);
 assert.equal(r.completed,1);assert.deepEqual([...r.remaining.keys()],[3,7]);
});
test("no changes require no write; rejected overwrite never commits",async()=>{
 const calls=[];
 const r=await runPackageQueue(selection(),async(job,digest)=>{
  assert.equal(digest,undefined);
  calls.push(job.key);
  const p=report(job.key,[],job.key===4?0:1);
  if(!p.files)p.report.skipped=job.indices;
  return p;
 },()=>false,()=>false,()=>true);
 assert.deepEqual(calls,[4,3]);assert.equal(r.skipped,2);
 assert.deepEqual([...r.remaining.keys()],[3,7]);
});
test("failed commit does not count as imported",async()=>{
 const r=await runPackageQueue(selection(),async(job,digest)=>{
  if(digest)throw Error("Stale or conflicting plan");
  return report(job.key,job.indices);
 },()=>true,()=>false,()=>false);
 assert.equal(r.imported,0);assert.deepEqual(r.remaining,selection());
});

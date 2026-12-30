import type {Result} from "./importProgress.ts";

export type Selection = Map<number,Set<number>>;
export type PackageJob = {key:number; indices:number[]; position:number; total:number};

// An entire dependency closure is committed before asking for the next plan.
// The next digest must refer to the committed SQLite revision.
export async function runPackageQueue(
 selection:Selection,
 submit:(job:PackageJob,digest?:string)=>Promise<Result>,
 approve:(job:PackageJob,plan:Result)=>boolean,
 stopped:()=>boolean,
 failed:(job:PackageJob,error:unknown)=>boolean,
 checkpoint?:(key:number,left:number[])=>Promise<void>,
){
 const remaining:Selection=new Map(selection);
 const issues:string[][]=[], updates=new Set<string>(),kept=new Set<string>();
 let position=0, completed=0, failedPackages=0, imported=0, skipped=0, clips=0, meshes=0, vertices=0, files=0, levels=0;
 for(const [key,items] of selection){
  if(stopped())break;
  const job={key,indices:[...items],position:++position,total:selection.size};
  try {
   const plan=await submit(job);
   const writes=!!(plan.files||plan.report.meshMetadata);
   if(writes&&!approve(job,plan))break;
   const result=writes?await submit(job,plan.digest):plan;
   const r=result.report;
   const done=new Set([...r.ready,...r.skipped]);
   const left=new Set(job.indices.filter(i=>!done.has(i)));
   if(left.size)remaining.set(key,left);else remaining.delete(key);
   imported+=r.ready.filter(i=>items.has(i)).length;
   skipped+=r.skipped.filter(i=>items.has(i)).length;
   clips+=r.motionFiles??0;meshes+=r.skeletalFiles??0;vertices+=r.vertexFiles??0;
   files+=result.files;levels+=r.lod?.created??0;
   for(const issue of r.issues)issues.push(issue);
   for(const path of r.updates??[])updates.add(path);
   for(const path of r.preserved??[])kept.add(path);
   completed++;
   if(checkpoint)await checkpoint(key,[...left]);
  } catch(e) {
   failedPackages++;
   if(!failed(job,e))break;
  }
 }
 return {remaining,completed,failedPackages,imported,skipped,clips,meshes,vertices,files,levels,issues,updates:[...updates],kept:[...kept]};
}

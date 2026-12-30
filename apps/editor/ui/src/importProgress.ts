export type Progress={step:"objects"|"files"|"finalize";done:number;total:number;name:string};
export type Result={digest:string;files:number;report:{skeletalFiles?:number;vertexFiles?:number;motionFiles?:number;meshMetadata?:number;sounds?:number;lod?:{created:number;skipped:number;bytes:number};updates?:string[];preserved?:string[];materials:number;textures:number;ready:number[];skipped:number[];issues:string[][];levels:number}};

export async function readProgress(response:Response,update:(p:Progress)=>void,translate:(s:string)=>string):Promise<Result>{
 if(!response.body)throw Error(translate("Import interrupted"));
 const reader=response.body.pipeThrough(new TextDecoderStream()).getReader();
 let pending="";
 try{
  for(;;){
   const {done,value}=await reader.read();
   pending+=value??"";
   const lines=pending.split("\n");
   pending=lines.pop()!;
   if(done&&pending)lines.push(pending);
   for(const line of lines){
    if(!line.trim())continue;
    const event=JSON.parse(line);
    if(event.error)throw Error(translate(event.error));
    if(event.step)update(event);
    else if(event.digest&&event.report)return event;
   }
   if(done)throw Error(translate("Import interrupted"));
  }
 }finally{reader.releaseLock()}
}

import {type Progress} from "./importProgress";
import {tr} from "./locale.ts";

export function ImportLoader({file,saving,progress,stop,stopping}:{file:string;saving:boolean;progress?:Progress;stop?:()=>void;stopping?:boolean}){
 const writing=progress?.step==="files";
 const finishing=progress?.step==="finalize";
 const name=progress?.name;
 const label=writing?name?.split("/").at(-1):name?.split(".").at(-1);
 const title=tr(finishing?"Updating library":writing?"Writing files":saving?"Preparing import":"Checking selection");
 const percent=progress?.total?Math.min(100,Math.floor(progress.done*100/progress.total)):0;
 return <div className="import-overlay">
  <section className="import-loader" role="status" aria-live="polite">
   <div><i aria-hidden="true"/><strong>{title}</strong>{progress&&!finishing&&<b>{percent}%</b>}</div>
   <div className="import-file" title={file}>{file}</div>
   <progress aria-label={title} max={progress?.total||1} value={finishing?undefined:progress?.done}/>
   <div>{progress&&<span>{tr(writing||finishing?"Files written":"Objects processed")} {progress.done} / {progress.total}</span>}
    <small title={name}>{label}</small></div>
   {stop&&<button type="button" disabled={stopping} onClick={stop}>{tr(stopping?"Stopping after this package":"Stop after this package")}</button>}
  </section>
 </div>
}

import {Children,type ComponentProps} from "react";
import {tr} from "./locale.ts";

const tips = [
 ["Rescan","Read packages again and rebuild the index"],
 ["Browse…","Select a client folder on the host"],
 ["＋ Add source","Select a client folder on the host"],
 ["Dependencies","Follow links from this object"],
 ["Used by","Find objects referencing this object"],
 ["Remove","Remove the connection without deleting files"],
 ["Save settings","Save connections and open the catalog"],
 ["Settings","Open editor preferences and shortcuts"],
 ["Source Catalog","Browse packages and their dependencies"],
 ["Source settings","Manage original client folders"],
 ["Static Mesh · local","Open a package from disk"],
 ["Import unavailable","Select a readable static mesh to import"],
];

export function Button(props:ComponentProps<"button">){
 const label=props.title || props["aria-label"] || Children.toArray(props.children)
   .filter(item=>typeof item==="string").join(" ").trim();
 const action=tips.find(([name])=>tr(name)===label)?.[1];
 const title=action?tr(action):label||tr("Select an action");
 return <button {...props} title={props.disabled&&!action?title+" · "+tr("Unavailable"):title}/>;
}

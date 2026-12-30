const byName = new Intl.Collator("ru", {numeric:true, sensitivity:"base"});
const name = (path:string) => path.slice(path.lastIndexOf("/")+1);

// Package indices belong to the host. Only sort copies containing the same objects.
export function packageTree<T extends {file:string}>(packages:readonly T[], search:string) {
  const groups = new Map<string,T[]>();
  const query = search.trim().replaceAll("\\","/").toLowerCase();
  for (const item of packages) {
    if (!item.file.toLowerCase().includes(query)) continue;
    const slash = item.file.lastIndexOf("/");
    const folder = slash < 0 ? "." : item.file.slice(0,slash);
    const rows = groups.get(folder);
    if (rows) rows.push(item);
    else groups.set(folder,[item]);
  }
  for (const rows of groups.values())
    rows.sort((a,b)=>byName.compare(name(a.file),name(b.file)));
  return [...groups].sort(([a],[b])=>byName.compare(a,b));
}

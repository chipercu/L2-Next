export const styles=`
dialog.dataBrowser[open]{--db-border:#333c4b;--muted:#a4b2c6;display:flex;flex-direction:column;width:min(96vw,1680px);height:90dvh;max-width:none;max-height:none;overflow:hidden;margin:auto;padding:0;background:var(--panel);color:#e3e9f3;border:1px solid #485468;font:400 13px/1.35 "Segoe UI",sans-serif;box-shadow:0 24px 90px #0009}
dialog.dataBrowser[data-wide=true]{width:100vw;height:100dvh;border-radius:0}
.dataBrowser :is(button,input,select){margin:0;border-radius:4px;min-height:26px}
.dataBrowser button{padding:4px 6px;background:transparent;gap:5px;font-weight:400;flex:none}
.dataBrowser button:disabled{opacity:.35}
.dataBrowser button:enabled:hover{background:#303a4b}
.dataBrowser button[aria-pressed=true],.dataBrowser button.dbTag{color:var(--accent);background:#173936}
.dataBrowser :is(select,input){background:#10141c;border:1px solid var(--edge);padding:5px 8px}
.dataBrowser :is(.dbTop,.dbToolbar,.dbPager,.dbSearch,.dbFilter,.dbGroup,.dbLabel){display:flex;align-items:center;gap:5px;min-width:0}
.dataBrowser :is(.dbTop,.dbToolbar,.dbPager,.dbSearch,.dbFilter){padding:6px 12px;border-bottom:1px solid var(--db-border)}
.dataBrowser .dbTop{height:43px;flex:none;gap:5px;background:#171d28;padding:0 8px}
.dataBrowser .dbTabs{display:flex;align-items:stretch;overflow-x:auto;flex:1;min-width:0;height:100%;scrollbar-width:thin}
.dataBrowser .dbTab{display:flex;flex:none;align-items:center;background:#191f2a;border-right:1px solid var(--db-border);padding:0 3px;border-top:2px solid transparent;color:#bdcadd}
.dataBrowser .dbTab[data-active=true]{background:#273142;border-top-color:var(--accent);color:#f5f7ff}
.dataBrowser .dbTab button:first-child{height:100%;gap:8px;padding-inline:9px}
.dataBrowser .dbTab button:last-child:not(:first-child){padding:4px;color:var(--muted)}
.dataBrowser .dbTab button:last-child:not(:first-child) svg{width:13px}
.dataBrowser .dbTab button:first-child svg,.dataBrowser .dbLeaf svg{color:#84bdf8}
.dataBrowser .dbTab[data-active=true] button:first-child svg{color:var(--accent)}
.dataBrowser .dbLabel,.dataBrowser .dbCode{color:var(--muted);font-size:12px}
.dataBrowser :is(.dbMain,.dbSplit){display:flex;flex:1;min-height:0;position:relative;overflow:hidden}
.dataBrowser :is(.dbWork,.dbFields){display:flex;flex-direction:column;flex:1;min-width:0}
.dataBrowser .dbNav{display:flex;flex-direction:column;position:relative;background:#161c26;flex:none;height:100%;min-height:0;max-width:42%;border-right:1px solid var(--edge)}
.dataBrowser .dbTreeBody{flex:1;min-height:0;overflow:auto;padding:0 8px 14px;scroll-padding-top:36px}
.dataBrowser :is(.dbTreeTitle,.dbRoot,.dbReadOnly,.dbFind){display:flex;align-items:center;gap:9px;flex:none}
.dataBrowser .dbTreeTitle{height:43px;padding:0 10px 0 16px;background:#202734;border-bottom:1px solid var(--db-border);font-size:14px}
.dataBrowser .dbTreeTitle>svg{color:var(--accent)}
.dataBrowser .dbTreeTitle button,.dataBrowser .dbRoot span,.dataBrowser .dbGroup small{margin-left:auto}
.dataBrowser .dbReadOnly{padding:10px 16px;border-top:1px solid var(--db-border);color:var(--muted);font-size:12px}
.dataBrowser .dbFind{margin:11px 12px 8px;padding:0 9px;background:#10141c;border:1px solid var(--edge);border-radius:4px;color:var(--muted)}
.dataBrowser .dbFind:focus-within{border-color:var(--accent)}
.dataBrowser .dbFind input{background:transparent;border:none;outline:none;padding-inline:0;color:#edf1fa;flex:1;user-select:text}
.dataBrowser .dbRoot{height:35px;padding:0 9px;font-weight:600;background:#161c26;position:sticky;top:0;z-index:1}
.dataBrowser .dbRoot span,.dataBrowser .dbGroup small{color:var(--muted);font-size:12px;font-weight:400}
.dataBrowser .dbRoot svg{color:#82cef8}
.dataBrowser :is(.dbGroup,.dbLeaf){width:100%;justify-content:flex-start;text-align:left;min-height:32px;gap:7px}
.dataBrowser .dbGroup,.dataBrowser .dbGroup[aria-expanded=true]{padding:5px 9px 5px 15px;font-weight:600;background:transparent;white-space:normal}
.dataBrowser .dbGroup:disabled{opacity:1}
.dataBrowser .dbGroup svg:nth-child(2){color:#e7bf71}
.dataBrowser .dbBranch{position:relative}
.dataBrowser .dbBranch::before{content:"";position:absolute;left:36px;inset-block:0 15px;border-left:1px solid #394454;pointer-events:none}
.dataBrowser .dbLeaf{position:relative;padding:4px 5px 4px 51px;color:#cbd5e6;white-space:normal}
.dataBrowser .dbLeaf::before{content:"";position:absolute;left:36px;top:50%;width:10px;height:1px;background:#394454}
.dataBrowser .dbLeaf[aria-current=page]{color:#adfff0;background:#193f40;box-shadow:inset 3px 0 var(--accent)}
.dataBrowser .dbLeaf[aria-current=page] svg{color:var(--accent)}
.dataBrowser .dbResizeTree{position:absolute;top:0;height:100%;right:-3px;width:6px;cursor:col-resize;touch-action:none;z-index:5}
.dataBrowser .dbResizeTree:is(:hover,:focus-visible){background:#60f3d088}
.dataBrowser .dbNum{font-size:12px;text-align:right;padding-right:10px;color:#a5b4c9}
.dataBrowser tr[aria-selected=true] .dbNum{color:var(--accent)}
.dataBrowser .dbToolbar{height:43px;flex:none;background:#191f2a}
.dataBrowser .dbToolbar strong{font-size:14px;margin:0 5px}
.dataBrowser :is(.dbCode,.dbTag span,.dbToolbar strong,th button span,td span){white-space:nowrap;text-overflow:ellipsis;overflow:hidden}
.dataBrowser :is(.dbCode){font-family:Consolas,monospace}
.dataBrowser .dbFilter{flex-wrap:wrap}
.dataBrowser .dbTag{max-width:100%}
.dataBrowser .dbFilter button:not(.dbTag),.dataBrowser .dbGo{color:var(--accent);font-size:12px}
.dataBrowser .dbSearch{gap:8px;padding-block:9px;background:#161c26}
.dataBrowser .dbSearch label{background:#10141c;flex:1;display:flex;align-items:center;padding-left:9px;border:1px solid var(--edge);border-radius:4px;color:var(--muted);min-width:0}
.dataBrowser .dbSearch label:focus-within{border-color:var(--accent)}
.dataBrowser .dbSearch input{border:none;outline:none;flex:1;color:#edf1fa;user-select:text}
.dataBrowser .dbSearch select{width:min(32%,205px)}
.dataBrowser .dbGrid{flex:1;min-width:0;overflow:auto;user-select:text;scroll-padding-top:36px;outline-offset:-2px}
.dataBrowser .dbGrid:focus-visible{outline:1px solid #387967}
.dataBrowser table{border-spacing:0;table-layout:fixed;min-width:100%;text-align:left;white-space:nowrap;font-variant-numeric:tabular-nums}
.dataBrowser :is(td,th){padding:0;border-right:1px solid #303845;border-bottom:1px solid #282f3b}
.dataBrowser th{position:sticky;z-index:2;top:0;background:#222a38}
.dataBrowser th button{width:100%;padding:7px 10px;justify-content:flex-start;font-weight:600}
.dataBrowser th:not([aria-sort=none]) button{color:var(--accent)}
.dataBrowser .dbHandle{position:absolute;right:0;top:0;bottom:0;width:6px;cursor:col-resize;touch-action:none}
.dataBrowser .dbHandle:hover{background:#60f3d088}
.dataBrowser td{background:#121823;cursor:pointer}
.dataBrowser tbody tr:nth-child(even) td{background:#171d28}
.dataBrowser tbody tr:hover td{background:#233041}
.dataBrowser tbody tr[aria-selected=true] td{background:#183a3c}
.dataBrowser tbody tr[aria-selected=true] td:first-child{box-shadow:inset 3px 0 var(--accent)}
.dataBrowser tr>:first-child{position:sticky;left:0;z-index:1;box-shadow:1px 0 #455366}
.dataBrowser tr>th:first-child{z-index:3}
.dataBrowser td>div{display:flex;align-items:center;padding:0 9px;height:29px;gap:3px}
.dataBrowser td button{color:var(--accent);margin-left:auto;min-height:22px;padding:2px}
.dataBrowser td[data-num=true]>div{justify-content:flex-end}
.dataBrowser i{color:#8796ab;font-style:normal}
.dataBrowser .dbFields{flex:0 0 clamp(255px,24vw,370px);background:#191f2a;border-left:1px solid var(--edge)}
.dataBrowser .dbValues{flex:1;overflow:auto;user-select:text}
.dataBrowser .dbValues>div{border-bottom:1px solid var(--db-border);padding:6px 13px 10px;overflow-wrap:anywhere;white-space:pre-wrap}
.dataBrowser .dbLabel{justify-content:space-between;min-height:26px}
.dataBrowser .dbGo{margin-top:4px}
.dataBrowser .dbPager{border-top:1px solid var(--db-border);border-bottom:0;background:#191f2a;flex-wrap:wrap;font-variant-numeric:tabular-nums}
.dataBrowser .dbPager span:first-child{margin-right:auto}
.dataBrowser .dbPager input{width:74px;text-align:center;appearance:textfield}
.dataBrowser .dbPager input::-webkit-inner-spin-button{appearance:none}
.dataBrowser .dbMessage{display:flex;flex-direction:column;gap:12px;align-items:center;padding:40px 16px;color:var(--muted);overflow-wrap:anywhere;position:sticky;left:0}
@media(max-width:1050px){
 .dataBrowser .dbFields{position:absolute;inset:0 0 0 auto;width:min(330px,86%);z-index:4;box-shadow:-12px 0 32px #0005}
}
@media(max-width:859px){
 .dataBrowser .dbNav{position:absolute;top:43px;left:0;height:calc(100% - 43px);max-width:90%;z-index:5;box-shadow:10px 0 30px #0006}
 .dataBrowser :is(.dbCode){display:none}
 .dataBrowser .dbPager{gap:2px;padding:5px}
}
@media(max-width:600px){
 .dataBrowser .dbPager span:first-child{width:100%}
 
 .dataBrowser tr>td:first-child{position:static}
 .dataBrowser tr>th:first-child{left:auto}
}
`;

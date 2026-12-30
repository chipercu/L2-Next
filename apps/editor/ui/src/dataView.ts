export type Row=(string|number|null)[];
export type Page={columns:string[];rows:Row[];total:number;offset:number};
export const groups=[
 ["Библиотека","Library",[
  ["assets","Ресурсы","Assets"],["dependencies","Связи","Dependencies"],["mesh_slots","Слоты моделей","Mesh slots"]]],
 ["Эффекты","Effects",[
  ["effects","Определения","Definitions"],["emitters","Эмиттеры","Emitters"],["effect_assets","Ресурсы эффектов","Effect assets"],["clip_notifications","События клипов","Clip events"]]],
 ["Персонажи и предметы","Characters and items",[
  ["character_profiles","Персонажи","Characters"],["item_names","Названия предметов","Item names"],["client_equipment","Экипировка","Equipment"],["client_equipment_refs","Варианты экипировки","Equipment variants"],["weapons","Оружие","Weapons"],["weapon_mounts","Крепления оружия","Weapon mounts"],["hair_locations","Аксессуары","Accessories"]]],
 ["Настройки","Settings",[["config_values","Параметры INI","INI values"]]]
] as const;
export const views=groups.flatMap(group=>[...group[2]] as readonly (readonly string[])[]);
export const fields:Record<string,string>={
 id:"ID",name:"Название",kind:"Тип",path:"Путь",source:"Источник",modified:"Изменён",bytes:"Байты",
 target:"Связанный ID",slot:"Слот",file:"Файл",object:"Объект",reference:"Ссылка",resolved:"Найденный ID",
 package:"Пакет",base:"Родительский класс",effect:"Эффект",texture:"Текстура",mesh:"Модель",child:"Дочерний эффект",
 simple:"Упрощённый эффект",bone:"Кость",max_particles:"Макс. частиц",rate:"Частота",opacity:"Непрозрачность",
 fade_in:"Появление",fade_out:"Затухание",scale:"Масштаб",issue:"Замечание",animation:"Анимация",time:"Время",
 tag:"Метка",attach:"Привязка",pitch:"Тангаж",yaw:"Рыскание",roll:"Крен",draw_scale:"Масштаб отрисовки",
 effect_scale:"Масштаб эффекта",clip:"ID клипа",icon:"Иконка",hand:"Рука",hide_mask:"Маска скрытия",
 profiles:"Профили",item:"ID предмета",variant:"Вариант",pos:"Позиция",ref:"Ссылка",count:"Количество",
 radius:"Радиус",half_height:"Полувысота",grip:"Хват",side:"Сторона",model:"Модель",style:"Стиль",
 section:"Раздел",key:"Ключ",value:"Значение",line:"Строка"
};
export function widthFor(key:string,table:string){
 if(key==="id"&&["assets","mesh_slots","dependencies","effect_assets"].includes(table))return 226;
 if(["source","path","target","resolved","clip","effect","texture","object","mesh","child","simple","animation","value","ref","name","base"].includes(key))return 248;
 if(["id","x","y","z","line","slot","item","pos","grip"].includes(key))return 88;
 return 154;
}
export const start=(table:string,link="",limit=64)=>({table,link,limit,field:"",query:"",offset:0,sort:"",desc:false});
export type View=ReturnType<typeof start>;
export function orderBy(at:View,key:string){
 const same=at.sort===key;
 return {...at,sort:same&&at.desc?"":key,desc:same&&!at.desc,offset:0};
}
export const relatedFx=["emitters","effect_assets","clip_notifications"];
export function destination(table:string,key:string){
 if(["effect","simple","child"].includes(key)||table==="effects"&&key==="path")return "emitters";
 if(key==="id"&&["item_names","client_equipment","weapons"].includes(table))return "client_equipment_refs";
 if(key==="item")return "item_names";
 if(table==="dependencies"&&["id","target"].includes(key))return "assets";
 if(key==="id"&&["assets","effect_assets","mesh_slots"].includes(table)||key==="resolved"||key==="clip")return "dependencies";
 return "";
}
export function pageOffset(page:number,limit:number,total:number){
 return Math.max(0,Math.min(Math.trunc(page)-1,Math.ceil(total/limit)-1))*limit;
}

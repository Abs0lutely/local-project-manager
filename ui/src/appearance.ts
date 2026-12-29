type Look = {skin:number, night:boolean, wall:number, frost:number, shine:number,opacity:number,chroma:number,color:string, photo:string};
const key="pandian.rc2.appearance.v1";
const defaults:Look={skin:0,night:false,wall:0,frost:58,shine:100,opacity:50,chroma:50,color:"#365685",photo:""};
const root=document.documentElement;
const walls=["流光","青屿","暮霞","本地图片","纯色"];
const skins=["水晶玻璃","软糖","鎏金"];
function read():Look {
 try{
  const p=JSON.parse(localStorage.getItem(key)||"null");
  if(p&&[0,1,2].includes(p.skin)&&[0,1,2,3,4].includes(p.wall)&&typeof p.night==="boolean"&&
    typeof p.color==="string"&&/^#[0-9a-f]{6}$/i.test(p.color)&&[p.frost,p.shine,p.opacity,p.chroma].every(x=>Number.isInteger(x)&&x>=0&&x<=100)&&
    typeof p.photo==="string"&&(p.wall===3?/^data:image\/jpeg;base64,[A-Za-z0-9+/=]+$/.test(p.photo):!p.photo))return p;
 }catch{}
 return {...defaults};
}
let saved=read();
function paint(p:Look){
 root.dataset.skin=String(p.skin);
 root.dataset.mode=p.night?"night":"day";
 root.style.setProperty("--scene",p.wall===4?'linear-gradient('+p.color+','+p.color+')':p.wall===3?'url("'+p.photo+'")':'var(--w'+p.wall+')');
 root.style.setProperty("--chroma",String(p.chroma*.026));
 root.style.setProperty("--blur",String(p.frost*.25)+"px");
 root.style.setProperty("--shine",String(p.shine/100));
 root.style.setProperty("--veil",String(.48+p.opacity*.0036));
}
paint(saved);

export function preferences(start="personal"){
 if(document.querySelector(".prefs"))return;
 let draft={...saved},page=start,custom=draft.wall>=3;
 const dialog=document.createElement("dialog");
 dialog.className="prefs";
 document.body.append(dialog);
 const find=(selector:string)=>dialog.querySelector<HTMLElement>(selector)!;
 function discard(){paint(saved);dialog.close();dialog.remove()}
 dialog.oncancel=e=>{e.preventDefault();discard()};
 function update(){
  paint(draft);
  dialog.querySelectorAll<HTMLElement>("[data-choice]").forEach(el=>{
   const [field,value]=el.dataset.choice!.split("-");
   el.setAttribute("aria-pressed",String(Number(draft[field as "wall"|"skin"|"night"])===Number(value)));
  });
  const status=dialog.querySelector(".p-status");
  if(status)status.textContent=(draft.wall>=3?"自定义":"预设")+" · "+walls[draft.wall]+"\n玻璃磨砂 "+draft.frost+"%";
  dialog.querySelector('[role=switch]')?.setAttribute("aria-checked",String(draft.night));
  for(const attr of ["shine","frost","opacity","chroma"] as const){
   const input=dialog.querySelector<HTMLInputElement>("#"+attr);
   if(input){input.value=String(draft[attr]);find("output[for="+attr+"]").textContent=input.value+"%"}
  }
 }
 function render(){
  const settings=page==="settings", wallpaper=page==="wall";
  const title=settings?"设置":wallpaper?"壁纸设置":"个性化";
  dialog.setAttribute("aria-label",title);
  dialog.innerHTML=`
  <div class="p-head">${wallpaper||(!settings&&start==="settings")?'<button data-action="back" aria-label="上一级">←</button>':""}<strong>${title}</strong><button data-action="cancel" aria-label="关闭">×</button></div>
  ${settings?`<h3>外观与显示</h3><div class="p-group">
  <button data-action="personal"><span>个性化<small>主题、显示模式与壁纸</small></span><span>›</span></button>
  <button role="switch" data-action="dark">深色模式<span class="knob"></span></button>
  </div>
  <h3>通用</h3><div class="p-group"><div>语言<span>简体中文 · 暂不支持切换</span></div>
  <div>偏好存储<span>仅本机</span></div></div>
  <p>外观仅保存在本机当前浏览器或应用中，不写入项目库。</p>`:
  wallpaper?`<div class="swatch live wide"><span class="sample">▦</span><span class="sample">◇</span><span class="sample">▤</span></div>
  <div class="segment wall-switch"><button data-action="preset" aria-pressed="${!custom}">预设</button><button data-action="custom" aria-pressed="${custom}">自定义</button></div>
  ${custom?`<div class="p-link local">
  <label>纯色<input type="color" value="${draft.color}"></label>
  <button data-action="photo">选择本地图片</button></div>
  <input type="file" accept="image/jpeg,image/png,image/webp" hidden>
  <small>PNG / JPEG / WebP · 最大 12 MB，仅本地保存缩放副本。</small>`:
  '<div class="p-grid presets">'+walls.slice(0,3).map((name,i)=>'<button data-choice="wall-'+i+'"><span class="swatch w'+i+'"></span>'+name+'</button>').join("")+'</div>'}
  <div class="p-group">
  ${slider("frost","玻璃磨砂")}${slider("opacity","面板不透明度")}${slider("chroma","色彩浓度")}${slider("shine","边缘高光")}
  </div>`:
  `<div class="p-grid">${skins.map((name,i)=>'<button data-choice="skin-'+i+'"><span class="swatch s'+i+'"><span class="sample">▦</span><span class="sample">◇</span></span>'+name+'</button>').join("")}</div>
  <div class="p-link">显示模式<div class="segment"><button data-choice="night-0">浅色</button><button data-choice="night-1">深色</button></div></div>
  <button class="p-link" data-action="wall"><span>壁纸设置<small class="p-status"></small></span><span class="swatch live"><span class="sample">▦</span><span class="sample">◇</span></span>›</button>`}
  <div role="alert"></div>
  ${'<div class="p-foot"><button data-action="reset">恢复默认</button><button data-action="cancel">取消</button><button class="primary" data-action="apply">应用</button></div>'}`;
  update();
  dialog.scrollTop=0;
  if(dialog.open)find("button").focus({preventScroll:true});
  dialog.querySelectorAll<HTMLInputElement>("input[type=range]").forEach(input=>input.oninput=()=>{
   draft[input.id as "shine"|"frost"|"opacity"|"chroma"]=Number(input.value);update()
  });
  const color=dialog.querySelector<HTMLInputElement>("input[type=color]");
  if(color)color.oninput=()=>{draft.wall=4;draft.photo="";draft.color=color.value;update()};
  const file=dialog.querySelector<HTMLInputElement>("input[type=file]");
  if(file)file.onchange=async()=>{
   const source=file.files?.[0];if(!source)return;
   file.value="";
   try{
    if(!["image/jpeg","image/png","image/webp"].includes(source.type)||source.size>12582912)throw Error();
    const image=await createImageBitmap(source);
    if(!file.isConnected){image.close();return}
    const ratio=Math.min(1,1920/Math.max(image.width,image.height));
    const canvas=document.createElement("canvas");
    canvas.width=Math.max(1,Math.round(image.width*ratio));canvas.height=Math.max(1,Math.round(image.height*ratio));
    canvas.getContext("2d")!.drawImage(image,0,0,canvas.width,canvas.height);image.close();
    draft.photo=canvas.toDataURL("image/jpeg",.84);draft.wall=3;find("[role=alert]").textContent="";update()
   }catch{if(file.isConnected)find("[role=alert]").textContent="无法读取，请选择 12 MB 内的 PNG、JPEG 或 WebP。"}
  };
 }
 function slider(id:string,label:string){return '<label class="p-slider">'+label+'<input type="range" min="0" max="100" id="'+id+'"><output for="'+id+'"></output></label>'}
 dialog.onclick=e=>{
  const b=(e.target as Element).closest("button");if(!b)return;
  if(b.dataset.choice){
   const [field,v]=b.dataset.choice.split("-");
   if(field==="night")draft.night=v==="1";
   else if(field==="skin")draft.skin=Number(v);
   else{draft.wall=Number(v);draft.photo=""}
   update();return
  }
  switch(b.dataset.action){
   case "apply":
    try{localStorage.setItem(key,JSON.stringify({...draft,photo:draft.wall===3?draft.photo:""}));saved=read();discard()}
    catch{find("[role=alert]").textContent="本地存储不足或不可用。请使用预设或允许本地存储。"}
    break;
   case "cancel":discard();break;
   case "reset":draft={...defaults};custom=false;render();break;
   case "dark":draft.night=!draft.night;update();break;
   case "preset":case "custom":custom=b.dataset.action==="custom";render();break;
   case "photo":find("input[type=file]").click();break;
   case "back":page=page==="wall"?"personal":"settings";render();break;
   case "personal":case "wall":page=b.dataset.action;custom=draft.wall>=3;render()
  }
 };
 render();dialog.showModal();
}

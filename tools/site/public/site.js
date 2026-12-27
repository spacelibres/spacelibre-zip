"use strict";
const $=s=>document.querySelector(s);
const platforms=[
  ["Windows","Windows-X64","windows","x64 · Intel / AMD","exe"],
  ["macOS","macOS-Universal","mac","Apple Silicon / Intel","app.zip"],
  ["Linux","Linux-X64","linux","x64 · Intel / AMD","run"]
];
const picker=$("#lang"),primary=$("#primary");
let locale,release,portable=false;
const matchLanguage=s=>s&&Object.hasOwn(languages,s)?s:/^zh/i.test(s)?(/Hant|HK|TW|MO/i.test(s)?"zh-TW":"zh-CN"):s?.split("-")[0];
for(const [id,text] of Object.entries(languages)){
  const name=text.split("|")[0];
  picker.add(new Option(name,id));
}
function selectLanguage(preferences){
  locale=preferences.map(matchLanguage).find(id=>Object.hasOwn(languages,id))||"en";
  document.documentElement.lang=picker.value=locale;
  document.documentElement.dir=["ar","fa","he","ur"].includes(locale)?"rtl":"ltr";
  const strings=languages[locale].split("|");
  document.querySelectorAll("[data-t]").forEach(el=>el.textContent=strings[el.dataset.t]);
  document.title="SpaceLibre ZIP · "+strings[6];
  render();
}
function render(){
  const t=languages[locale].split("|");
  const desktop=release && /^0\.1\.(55|56)$/.test(release.version)
    ? ["zh-CN","zh-TW","en","ja"] : Object.keys(languages);
  document.querySelector('[data-t="14"]').textContent=t[14]+" · "+desktop.length+" · "+
    desktop.map(id=>languages[id].split("|")[0]).join(" / ");
  const ua=navigator.userAgent;
  const os=/Android|iPad|iPhone|CrOS/.test(ua)||(/Macintosh/.test(ua)&&navigator.maxTouchPoints>1)?"":/Windows/.test(ua)?"Windows":/Mac/.test(ua)?"macOS":/Linux/.test(ua)?"Linux":"";
  $("#primary span").textContent=t[6];
  $("#device").textContent="";
  primary.href="#downloads";
  primary.removeAttribute("download");
  $("#hint").textContent=release?t[portable?10:9]:t[11];
  $("#setup").setAttribute("aria-pressed",String(!portable));
  $("#portable").setAttribute("aria-pressed",String(portable));
  $("#platforms").replaceChildren();
  if(!release)return;
  const v=release.version;
  const dir="/releases/v"+v+"/";
  $("#version").textContent="v"+v;
  $(".date").textContent=new Date(release.published).toISOString().slice(0,10);
  $("#sha").href=dir+"SHA256SUMS.txt";
  $("#sig").href=dir+"SHA256SUMS.txt.sig";
  for(const [label,key,icon,arch,extension] of platforms){
    const suffix=portable?"zip":extension;
    const filename="spacelibre-zip-"+(portable?"":"Setup-")+key+"-"+v+"."+suffix;
    const file=release.files.find(f=>f.name===filename);
    if(!file)continue;
    const link=document.createElement("a");
    link.href=dir+filename;link.download=filename;link.className="tile";
    link.innerHTML='<svg aria-hidden="true"><use href="#'+icon+'"/></svg><div dir="ltr"><strong>'+label+'</strong><small>'+arch+'</small><code></code></div><svg aria-hidden="true"><use href="#down"/></svg>';
    link.querySelector("code").textContent="."+suffix+"  ·  "+(file.size/1048576).toLocaleString(locale,{maximumFractionDigits:1})+" MiB";
    link.title="SHA-256 "+file.sha256;
    $("#platforms").append(link);
    if(os===label){
      primary.href=link.href;primary.download=filename;
      $("#primary span").textContent=t[4];
      $("#device").textContent=label;
    }
  }
}
picker.onchange=()=>{
  const url=new URL(location.href);url.searchParams.set("lang",picker.value);
  history.replaceState({}, "",url);selectLanguage([picker.value]);
  try{localStorage.setItem("lang",locale)}catch{}
};
$("#setup").onclick=()=>{portable=false;render()};
$("#portable").onclick=()=>{portable=true;render()};
let saved;
try{saved=localStorage.getItem("lang")}catch{}
selectLanguage([new URLSearchParams(location.search).get("lang"),saved,...navigator.languages]);
async function refresh(){
  try{
    const r=await fetch("/releases/latest/index.json",{cache:"no-store"});
    if(!r.ok)return;
    const item=await r.json();
    if(!/^\d+\.\d+\.\d+$/.test(item.version)||!Array.isArray(item.files)||item.files.length!==6||!item.files.every(x=>Number.isSafeInteger(x.size)&&x.size>0&&/^[0-9a-f]{64}$/.test(x.sha256)))return;
    release=item;render();
  }catch{ /* Preserve the last complete index during an outage. */ }finally{setTimeout(refresh,release?300000:20000)}
}
refresh().catch(()=>{});

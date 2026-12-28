"use strict";
const $=s=>document.querySelector(s);
const platforms=[
  ["Windows","Windows-X64","windows","x64 · Intel / AMD","exe"],
  ["macOS","macOS-Universal","mac","Apple Silicon / Intel","app.zip"],
  ["Linux","Linux-X64","linux","x64 · Intel / AMD","run"]
];
const picker=$("#lang"),primary=$("#primary");
let locale,release,portable=false;
function matchLanguage(tag){
  if(!tag)return;
  const s=tag.toLowerCase().replaceAll("_","-");
  if(/^zh(-|$)/.test(s))return /hans/.test(s)?"zh-CN":/hant|hk|tw|mo/.test(s)?"zh-TW":"zh-CN";
  const raw=s.split("-")[0],code=({iw:"he",jw:"jv",fil:"tl",in:"id"})[raw]||raw;
  return Object.keys(languages).find(id=>id.split("-")[0]===code);
}
for(const [id,text] of Object.entries(languages)){
  const name=text.split("|")[0];
  picker.add(new Option(name,id));
}
function selectLanguage(preferences){
  locale=preferences.map(matchLanguage).find(id=>Object.hasOwn(languages,id))||"en";
  document.documentElement.lang=picker.value=locale;
  document.documentElement.dir=["ar","fa","he","ur","yi","ps","sd","ug","bal","ckb"].includes(locale)?"rtl":"ltr";
  const strings=languages[locale].split("|");
  document.querySelectorAll("[data-t]").forEach(el=>el.textContent=strings[el.dataset.t]);
  const guide=guides[locale].split("|");
  document.querySelectorAll("[data-g]").forEach(el=>el.textContent=guide[el.dataset.g]);
  const labels={
    "zh-CN":["可解压的格式","可创建的格式"],
    "zh-TW":["可解壓縮的格式","可建立的格式"],
    en:["Formats to extract","Formats to create"]
  }[locale];
  labels?.forEach((label,i)=>$(".facts [data-g='"+(i+2)+"']").textContent=label);
  $("#search").setAttribute("aria-label",guide[14]);
  document.title="SpaceLibre ZIP · "+strings[1]+" "+strings[2];
  document.querySelector('meta[name="description"]').content=strings[3]+" "+guide[7];
  render();
}
function render(){
  const t=languages[locale].split("|");
  $("#langCount").textContent=new Set(Object.keys(languages).map(s=>s.split("-")[0])).size;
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
for(const [id,text] of Object.entries(languages)){
  const link=document.createElement("a");
  link.lang=id;link.dir="auto";link.textContent=text.split("|")[0];
  link.href="?lang="+id;
  $("#locales").append(link);
}
$(".facts a[href='#languages']").onclick=()=>$("#languages").open=true;
for(const button of document.querySelectorAll(".choices button")){
  button.onclick=()=>{
    for(const item of document.querySelectorAll(".choices button")){
      const active=item===button;
      item.setAttribute("aria-pressed",String(active));
      item.nextElementSibling.hidden=!active;
      document.getElementById(item.getAttribute("aria-controls")).hidden=!active;
    }
  };
}
for(const [name,size,selected] of [["Atlas.pdf",4,true],["Photos/",128,false],["Orbit.mp4",320,false],["Report.xlsx",2,true]]){
  const row=document.createElement("label");
  row.innerHTML='<input type="checkbox"><svg aria-hidden="true"><use href="#'+(name.endsWith("/")?"folder":"file")+'"/></svg><bdi></bdi><small></small>';
  row.querySelector("input").checked=selected;
  row.querySelector("input").value=size;
  row.querySelector("bdi").textContent=name;
  row.querySelector("small").textContent=size+" MiB";
  $("#samples").append(row);
}
function updateSelection(){
  const selected=[...document.querySelectorAll("#samples input:checked")];
  $("#size").textContent=selected.length+" / 4  ·  "+selected.reduce((total,input)=>total+Number(input.value),0)+" MiB";
}
$("#samples").onchange=updateSelection;
updateSelection();
function splitExample(button){
  const max=parseInt(button.textContent,10);
  for(const item of document.querySelectorAll(".division button"))item.setAttribute("aria-pressed",String(item===button));
  $("#segments").replaceChildren();
  $("#volumes").replaceChildren();
  for(let offset=0;offset<920;offset+=max){
    const size=Math.min(max,920-offset);
    const piece=document.createElement("i");
    piece.style.flexGrow=size;
    $("#segments").append(piece);
    const row=document.createElement("div");
    row.textContent="Orbit.7z."+String(offset/max+1).padStart(3,"0");
    const amount=document.createElement("b");
    amount.textContent=size+" MiB";
    row.append(amount);
    $("#volumes").append(row);
  }
}
for(const button of document.querySelectorAll(".division button"))button.onclick=()=>splitExample(button);
splitExample($(".division button:nth-child(2)"));

// Publish the same canonical profiles used in the desktop's compatibility tests.
let profiles=[];
function filterFormats(){
  const query=$("#search").value.trim().toLowerCase().replace(/^\./,"");
  let count=0;
  for(const {row,terms} of profiles){
    row.hidden=!terms.includes(query);
    if(!row.hidden)count++;
  }
  $("#matches").textContent=count+" / "+profiles.length;
  $("#empty").hidden=count>0;
  $(".matrix").scrollTop=0;
}
async function loadFormats(){
  const response=await fetch("/formats.tsv?v=014");
  if(!response.ok)throw Error("formats");
  const records=(await response.text()).trim().split(/\r?\n/).slice(1).map(line=>line.split("\t"));
  if(!records.length||records.some(row=>row.length!==8))throw Error("formats");
  $("#extractCount").textContent=records.filter(row=>row[5]==="yes").length;
  $("#createCount").textContent=records.filter(row=>row[6]==="yes").length;
  profiles=records.map(([name,suffix,,,,extract,create,split])=>{
    const row=$("#rows").insertRow();
    const format=row.insertCell();
    const title=document.createElement("b"),code=document.createElement("code");
    title.textContent=name;code.textContent="."+suffix;
    format.append(title,code);
    for(const value of [extract,create]){
      const cell=row.insertCell();
      cell.className=value;
      cell.textContent=value==="yes"?"✓":"—";
    }
    row.insertCell().textContent=split==="-"?"—":split.split(",").map(mode=>mode==="ZIP64"?mode:"."+mode).join("  ");
    const aliases=({glb:"vrm draco meshopt obj", "tar.gz":"tgz unitypackage"})[suffix]||"";
    return {row,terms:[name,suffix,split,aliases].join(" ").toLowerCase()};
  });
  $("#search").oninput=filterFormats;
  filterFormats();
}
selectLanguage([new URLSearchParams(location.search).get("lang"),saved,...navigator.languages]);
loadFormats().catch(()=>{$(".matrix").hidden=true;$(".search").hidden=true;});
let loading;
function refresh(){
  if(!loading)loading=readIndex().finally(()=>{loading=null});
  return loading;
}
async function readIndex(){
  try{
    const r=await fetch("/releases/latest/index.json",{cache:"no-store"});
    if(!r.ok)return;
    const item=await r.json();
    if(!/^\d+\.\d+\.\d+$/.test(item.version)||!Array.isArray(item.files)||item.files.length!==6||!item.files.every(x=>Number.isSafeInteger(x.size)&&x.size>0&&/^[0-9a-f]{64}$/.test(x.sha256)))return;
    if(!Number.isFinite(Date.parse(item.published)))return;
    release=item;render();
  }catch{ /* Preserve the last complete index during an outage. */ }
}
refresh();
// One initial index, then updates from the same verified mirror as the desktop.
if("EventSource" in window){
  let events;
  function subscribe(){
    if(events||document.hidden)return;
    events=new EventSource("/events/releases");
    events.addEventListener("release",async event=>{
      if(!/^\d+\.\d+\.\d+$/.test(event.data))return;
      await loading;
      if(event.data!==release?.version)refresh();
    });
  }
  function disconnect(){events?.close();events=null}
  document.addEventListener("visibilitychange",()=>document.hidden?disconnect():subscribe());
  window.addEventListener("pagehide",disconnect);
  window.addEventListener("pageshow",subscribe);
  subscribe();
}

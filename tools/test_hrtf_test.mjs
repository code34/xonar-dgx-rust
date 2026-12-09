// Exercise the generated page's own handlers with a minimal DOM/Audio
// shim; independently inspect the PCM payload. No browser or sound needed.
import assert from "node:assert/strict";
import fs from "node:fs";
import vm from "node:vm";
const html=fs.readFileSync(process.argv[2],"utf8");
const manifest=html.match(/<script id="data" type="application\/json">(.*?)<\/script>/s)[1];
const trials=JSON.parse(manifest);
assert.equal(trials.length,28);
const unique=new Set();
let low=Infinity, high=0, maximum=0;
for(const t of trials){
  unique.add(t.profile+"/"+t.position);
  assert.match(t.profile,/^(D1|D2|H3|H4)$/);
  assert.ok([0,1,2,4,5,6,7].includes(t.position));
  const wav=Buffer.from(t.wav,"base64");
  assert.equal(wav.toString("ascii",0,4),"RIFF");
  assert.equal(wav.toString("ascii",8,12),"WAVE");
  assert.equal(wav.readUInt16LE(22),2);
  assert.equal(wav.readUInt32LE(24),48000);
  assert.equal(wav.readUInt16LE(34),16);
  assert.equal(wav.readUInt32LE(40),38400*4);
  assert.equal(wav.length,44+38400*4);
  let squares=0;
  let different=0;
  for(let i=44;i<wav.length;i+=4){
    const l=wav.readInt16LE(i)/32767, r=wav.readInt16LE(i+2)/32767;
    maximum=Math.max(maximum,Math.abs(l),Math.abs(r));
    different += Number(l!==r);
    squares += l*l+r*r;
  }
  assert.ok(different>300,"ears must not be collapsed to mono");
  const level=Math.sqrt(squares/(38400*2));
  low=Math.min(low,level); high=Math.max(high,level);
}
assert.equal(unique.size,28);
assert.ok(maximum<=0.221 && high/low<1.002);
const make=()=>({
  hidden:false, textContent:"", children:[], callback:{}, disabled:false,
  append(x){this.children.push(x);}, replaceChildren(){this.children=[];},
  addEventListener(name,fn){this.callback[name]=fn;}, focus(){},
});
const elements=new Map();
const get=id=>{if(!elements.has(id))elements.set(id,make());return elements.get(id);};
get("data").textContent=manifest;
let fail=false;
class Audio{
 pause(){} load(){} removeAttribute(){}
 async play(){if(fail)throw Error("Playback refused");}
}
const runtime=vm.createContext({document:{getElementById:get,createElement:make},Audio,console});
const code=html.match(/<script>\s*("use strict";.*?)<\/script>/s)[1];
vm.runInContext(code,runtime);
const go=cmd=>vm.runInContext(cmd,runtime);
get("start").callback.click();
assert.match(get("progress").textContent,/1 sur 28/);
assert.ok(get("choices").children.every(b=>b.disabled));
go("answer(0)");
assert.equal(go("attempts.length"),0);
fail=true;
await get("play").callback.click();
assert.match(get("notice").textContent,/lecture a échoué/);
assert.ok(get("choices").children.every(b=>b.disabled));
fail=false;
for(let i=0;i<28;i++){
  await get("play").callback.click();
  const correct=go("order[attempts.length].position");
  const chosen=get("choices").children[go(`Array.from(labels.keys()).indexOf(${correct})`)];
  assert.ok(!chosen.disabled);
  chosen.callback.click();
}
assert.equal(get("trial").hidden,true);
assert.equal(get("result").hidden,false);
assert.match(get("summary").textContent,/Ex æquo/);
assert.ok(get("scores").children.every(li=>li.textContent.includes("7/7 exacts")));
assert.equal(go('score([{profile:"D1",position:0,answer:4}]).find(r=>r.profile==="D1").reversed'),1);
get("restart").callback.click();
assert.match(get("progress").textContent,/1 sur 28/);
assert.equal(go("attempts.length"),0);
console.log("28 stereo WAVs, matched levels, all trials, play failure, scoring and restart: OK");

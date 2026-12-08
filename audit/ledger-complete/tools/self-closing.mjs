import fs from "node:fs";
const C="/Users/thomas/dev/solid-toolchain/packages/compiler/corpus/.cache/";
const all=JSON.parse(fs.readFileSync("rep/keyed.json")).filter(e=>e.pass==="compile"&&e.rule==="solid/self-closing-comp");
let bad=0;
for(const e of all){
  const buf=fs.readFileSync(C+e.path);
  const starts=[0];for(let i=0;i<buf.length;i++)if(buf[i]===10)starts.push(i+1);
  const at=(l,c)=>starts[l-1]+c-1;
  const sp=/^(\d+):(\d+)-(\d+):(\d+)$/.exec(e.span);
  const s0=at(+sp[1],+sp[2]);
  const edits=[];
  for(const f of e.fixes)for(const ed of f.edits){const m=/^(\d+):(\d+)-(\d+):(\d+) (".*")$/.exec(ed);edits.push([at(+m[1],+m[2]),at(+m[3],+m[4]),JSON.parse(m[5])]);}
  const lo=Math.min(...edits.map(x=>x[0])), hi=Math.max(...edits.map(x=>x[1]));
  const removed=edits.map(([a,b,n])=>[buf.subarray(a,b).toString(),n]);
  // the element's full text from span start to the last edit end
  const whole=buf.subarray(s0,hi).toString();
  // after fix
  let fixed=whole; for(const [a,b,n] of [...edits].sort((x,y)=>y[0]-x[0])) fixed=fixed.slice(0,a-s0)+n+fixed.slice(b-s0);
  // check: removed texts only whitespace, '>' or closing tag; and closing tag matches the element's tag
  const tag=/^<([\w.:-]+)/.exec(whole)[1];
  const ok=removed.every(([t])=>new RegExp(`^\\s*>?\\s*(</${tag.replace(/\./g,"\\.")}\\s*>)?\\s*$`).test(t)) && /\/>$/.test(fixed.trimEnd());
  // ensure what lies between the open tag's '>' and '</tag>' is whitespace
  const m=new RegExp(`>([^<>]*)</${tag.replace(/\./g,"\\.")}\\s*>$`).exec(whole);
  const kids=m?m[1]:"??";
  const flag= ok && /^[ \t\r\n]*$/.test(kids) ? "ok":"CHECK";
  if(flag!=="ok")bad++;
  console.log(flag, e.verdict??"-", `${e.path.split('/').slice(1).join('/')}:${e.line}`, tag, JSON.stringify(removed), JSON.stringify(kids));
}
console.log("bad",bad,"of",all.length);

const fs=require('fs'),path=require('path');const parser=require(process.env.BABEL_PARSER);
const root=process.argv[2];const files=[...new Set(fs.readFileSync(process.argv[3],'utf8').split('\n').filter(l=>l.startsWith('signal-tuple\t')).map(l=>l.split('\t')[1]))];
const isFn=n=>n&&/^(ArrowFunctionExpression|FunctionExpression|FunctionDeclaration|ObjectMethod|ClassMethod)$/.test(n.type);
for(const f of files){const src=fs.readFileSync(path.join(root,f),'utf8');let ast;try{ast=parser.parse(src,{sourceType:'module',errorRecovery:true,plugins:['typescript','jsx']})}catch{continue}
 // find functions whose body has const [g,s]=createSignal / createMemo and a later top-level const x = g() ...
 (function w(n,p){if(!n||typeof n.type!=='string')return;
  if(isFn(n)&&n.body&&n.body.type==='BlockStatement'){const sigs=new Map();
   for(const s of n.body.body){if(s.type!=='VariableDeclaration')continue;for(const d of s.declarations){if(!d.init)continue;let i=d.init;
     if(i.type==='CallExpression'&&i.callee.type==='Identifier'&&/^create(Signal|Memo)$/.test(i.callee.name)){
       if(d.id.type==='ArrayPattern'&&d.id.elements[0]&&d.id.elements[0].type==='Identifier'){const setter=d.id.elements[1]&&d.id.elements[1].name;sigs.set(d.id.elements[0].name,setter||null)}
       else if(d.id.type==='Identifier')sigs.set(d.id.name,'memo');continue;}
     // snapshot?
     let hit=null;(function q(x,a){if(!x||typeof x.type!=='string'||hit)return;if(isFn(x))return;if(x.type==='CallExpression'&&x.callee.type==='Identifier'&&x.arguments.length===0&&sigs.has(x.callee.name))hit=x.callee.name;for(const k in x){if(k==='loc')continue;const v=x[k];if(Array.isArray(v))v.forEach(c=>q(c));else if(v&&typeof v.type==='string')q(v);}})(i);
     if(hit&&d.id.type==='Identifier'){const st=sigs.get(hit);const setterUsed=st==='memo'||(st&&(src.match(new RegExp('(?<![\\w.$])'+st+'(?![\\w$])','g'))||[]).length>1);
       const uses=(src.match(new RegExp('(?<![\\w.$])'+d.id.name+'(?![\\w$])','g'))||[]).length;
       if(setterUsed&&uses>1)console.log(f+':'+d.loc.start.line+'\t'+src.slice(d.start,Math.min(d.end,d.start+90)).replace(/\s+/g,' ')+'\t['+hit+(st==='memo'?' memo':'')+']');}}}}
  for(const k in n){if(k==='loc')continue;const v=n[k];if(Array.isArray(v))v.forEach(c=>w(c,n));else if(v&&typeof v.type==='string')w(v,n);}})(ast.program);}

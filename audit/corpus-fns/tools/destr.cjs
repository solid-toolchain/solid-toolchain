const fs=require('fs'),path=require('path');const parser=require(process.env.BABEL_PARSER);
const root=process.argv[2];const files=[...new Set(fs.readFileSync(process.argv[3],'utf8').split('\n').filter(Boolean).map(l=>l.split('\t')[1]))].filter(f=>/x$/.test(f));
const isFn=n=>n&&/^(ArrowFunctionExpression|FunctionExpression|FunctionDeclaration)$/.test(n.type);
const hasJsx=n=>{let f=false;(function w(x){if(!x||typeof x.type!=='string'||f)return;if(x.type==='JSXElement'||x.type==='JSXFragment'){f=true;return}if(isFn(x)&&x!==n)return;for(const k in x){if(k==='loc')continue;const v=x[k];if(Array.isArray(v))v.forEach(w);else if(v&&typeof v.type==='string')w(v)}})(n.body);return f};
for(const f of files){const src=fs.readFileSync(path.join(root,f),'utf8');let ast;try{ast=parser.parse(src,{sourceType:'module',errorRecovery:true,plugins:['typescript','jsx']})}catch{continue}
 (function w(n,p){if(!n||typeof n.type!=='string')return;
  if(isFn(n)&&n.params[0]&&(n.params[0].type==='ObjectPattern'||(n.params[0].type==='AssignmentPattern'&&n.params[0].left.type==='ObjectPattern'))&&hasJsx(n)){
    let ctx=p?p.type:'?'; if(p&&p.type==='ObjectProperty')ctx='prop:'+(p.key.name||p.key.value); if(p&&p.type==='VariableDeclarator')ctx='var:'+(p.id.name||'?'); if(p&&p.type==='CallExpression')ctx='arg:'+(p.callee.name||(p.callee.property&&p.callee.property.name)||'?'); if(n.id)ctx='fn:'+n.id.name;
    console.log(f+':'+n.params[0].loc.start.line+'\t'+ctx);}
  for(const k in n){if(k==='loc')continue;const v=n[k];if(Array.isArray(v))v.forEach(c=>w(c,n));else if(v&&typeof v.type==='string')w(v,n);}})(ast.program,null);}

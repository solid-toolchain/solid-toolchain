const fs=require('fs'),path=require('path');const parser=require(process.env.BABEL_PARSER);
const root=process.argv[2];const files=[...new Set(fs.readFileSync(process.argv[3],'utf8').split('\n').filter(l=>l.startsWith('prefer-for\t')).map(l=>l.split('\t')[1]))];
const isFn=n=>n&&/^(ArrowFunctionExpression|FunctionExpression)$/.test(n.type);
for(const f of files){const src=fs.readFileSync(path.join(root,f),'utf8');let ast;try{ast=parser.parse(src,{sourceType:'module',errorRecovery:true,plugins:['typescript','jsx']})}catch{continue}
 (function w(n,p){if(!n||typeof n.type!=='string')return;
  if(n.type==='JSXExpressionContainer'&&p&&(p.type==='JSXElement'||p.type==='JSXFragment')){let e=n.expression;
    (function d(x,depth,path){if(!x)return;while(x&&/^(TS|Parenthesized)/.test(x.type))x=x.expression;
      if(x.type==='CallExpression'&&x.callee.type==='MemberExpression'&&x.callee.property.name==='map'){console.log(f+':'+x.loc.start.line+'\t'+(path||'direct'));return}
      if(x.type==='ConditionalExpression'){d(x.consequent,depth+1,path+'?:');d(x.alternate,depth+1,path+'?:')}
      if(x.type==='LogicalExpression'){d(x.right,depth+1,path+x.operator);d(x.left,depth+1,path+x.operator)}})(e,0,'');}
  for(const k in n){if(k==='loc')continue;const v=n[k];if(Array.isArray(v))v.forEach(c=>w(c,n));else if(v&&typeof v.type==='string')w(v,n);}})(ast.program,null);}

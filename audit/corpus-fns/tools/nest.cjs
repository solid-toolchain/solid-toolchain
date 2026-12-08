const fs=require('fs'),path=require('path');const parser=require(process.env.BABEL_PARSER);
const root=process.argv[2];const files=[...new Set(fs.readFileSync(process.argv[3],'utf8').split('\n').filter(Boolean).map(l=>l.split('\t')[1]))].filter(f=>/\.(tsx|jsx)$/.test(f));
const BLOCK=new Set(['address','article','aside','blockquote','details','div','dl','fieldset','figcaption','figure','footer','form','h1','h2','h3','h4','h5','h6','header','hgroup','hr','main','menu','nav','ol','p','pre','section','table','ul','dialog','search']);
const tag=e=>e.openingElement.name.type==='JSXIdentifier'?e.openingElement.name.name:null;
for(const f of files){let ast;try{ast=parser.parse(fs.readFileSync(path.join(root,f),'utf8'),{sourceType:'module',errorRecovery:true,plugins:['typescript','jsx']})}catch{continue}
 (function w(n,stack){if(!n||typeof n.type!=='string')return;let st=stack;
  if(n.type==='JSXElement'){const t=tag(n);if(t&&/^[a-z]/.test(t)){
    const anc=stack;const p=anc[anc.length-1];
    if(p==='p'&&BLOCK.has(t))console.log('p>'+t+'\t'+f+':'+n.loc.start.line);
    if(t==='a'&&anc.includes('a'))console.log('a>a\t'+f+':'+n.loc.start.line);
    if(t==='button'&&anc.includes('button'))console.log('button>button\t'+f+':'+n.loc.start.line);
    if(t==='form'&&anc.includes('form'))console.log('form>form\t'+f+':'+n.loc.start.line);
    if(t==='tr'&&p==='table')console.log('table>tr\t'+f+':'+n.loc.start.line);
    if((t==='td'||t==='th')&&(p==='table'||p==='tbody'||p==='thead'))console.log(p+'>'+t+'\t'+f+':'+n.loc.start.line);
    if(['li'].includes(t)&&p&&!['ul','ol','menu'].includes(p))console.log(p+'>li\t'+f+':'+n.loc.start.line);
    if(['input','img','br','hr'].includes(t)&&n.children.some(c=>c.type!=='JSXText'||c.value.trim()))console.log('void-with-children '+t+'\t'+f+':'+n.loc.start.line);
    st=[...stack,t];} else st=[...stack,'#comp'];}
  if(n.type==='JSXExpressionContainer'&&n.expression&&/Function/.test(n.expression.type))st=[...stack,'#fn'];
  for(const k in n){if(k==='loc')continue;const v=n[k];if(Array.isArray(v))v.forEach(c=>w(c,st));else if(v&&typeof v.type==='string')w(v,st);}})(ast.program,[]);}

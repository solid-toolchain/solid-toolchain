import json,glob,os,sys
inc=json.load(open('/Users/thomas/dev/sc-worktrees.noindex/corpus-fns/packages/compiler/corpus/sources.json'))['sources']
pre={}
for s in inc: pre[s['name']]=s['include']
prefix=sys.argv[1]; out=open(sys.argv[2],'w')
for f in sorted(glob.glob(prefix+'*@*.json')):
    src=os.path.basename(f)[len(os.path.basename(prefix)):-5]
    name=src.split('@')[0]
    d=json.load(open(f))
    for fi in d['files']:
        if not any(fi['path'].startswith(p) for p in pre[name]): continue
        if any(seg in ('dist','build','coverage','node_modules') or seg.startswith('.') for seg in fi['path'].split('/')): continue
        for di in fi['diagnostics']:
            out.write('\t'.join([di['rule'],src+'/'+fi['path'],str(di['line']),str(di['column'])])+'\n')

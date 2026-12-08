import sys, re, json
def parse(path):
    out=[]; cur=None
    for line in open(path):
        line=line.rstrip('\n')
        if not line.startswith(' '):
            m=re.match(r'^(.*):(\d+):(\d+) (\S+)$', line)
            cur={'key':m.group(1),'line':int(m.group(2)),'col':int(m.group(3)),'rule':m.group(4),'lines':[],'fixes':[]}
            out.append(cur)
        else:
            s=line.strip()
            if s.startswith('fix '): cur['fixes'].append({'msg':s[4:],'edits':[]})
            elif s.startswith('edit '): cur['fixes'][-1]['edits'].append(s[5:])
            else: cur['lines'].append(s)
    for d in out:
        d['msg']=d['lines'][0] if d['lines'] else ''
        d['src']=d['lines'][1][2:] if len(d['lines'])>1 else ''
    return [d for d in out if 'corpus/' in d['key']]
if __name__=='__main__':
    R=sys.argv[1]
    allp={}
    for p in ['compile','client','hunk','hyd']:
        allp[p]=parse(f'{R}/{p}.txt')
    json.dump(allp, open(f'{R}/all.json','w'))
    from collections import Counter
    for p,ds in allp.items():
        c=Counter(d['rule'] for d in ds); f=Counter(d['rule'] for d in ds if d['fixes'])
        print(p, sorted([(r,c[r],f[r]) for r in c], key=lambda x:-x[1]))
    def sig(d): return (d['key'],d['line'],d['col'],d['rule'],d['msg'],json.dumps(d['fixes']))
    base=set(map(sig,allp['compile']))
    for p in ['client','hunk','hyd']:
        s=set(map(sig,allp[p]))
        print('==',p,'lost',len(base-s),'gained',len(s-base))
        for x in sorted(base-s): print('  -',x[0].split('corpus/.cache/')[-1],x[1],x[3],x[4][:80],'fixes' if x[5]!='[]' else '')
        for x in sorted(s-base): print('  +',x[0].split('corpus/.cache/')[-1],x[1],x[3],x[4][:80],'fixes' if x[5]!='[]' else '')

import json,sys,collections
S='/Users/thomas/dev/scratch-xmod/results'
app=sys.argv[1]; vs=sys.argv[2:]
tab={}
for v in vs:
    try: rows=[json.loads(l) for l in open(f'{S}/{app}/{v}/report.jsonl')]
    except FileNotFoundError: tab[v]=None; continue
    c=collections.Counter(); names=collections.defaultdict(collections.Counter)
    for r in rows:
        if r['environment']!='client': continue
        for s in r['skips']: c[(s['pass'],s['reason'])]+=1; names[(s['pass'],s['reason'])][s['name']]+=1
    tab[v]=(c,names)
keys=sorted({k for t in tab.values() if t for k in t[0]}, key=lambda k:-max(t[0][k] for t in tab.values() if t))
print(f'== {app} client skips   ' + '  '.join(f'{v:>7}' for v in vs))
for k in keys:
    print(f'  {k[0]:8} {k[1]:22}' + '  '.join(f'{(t[0][k] if t else "-"):>7}' for t in tab.values()))
if len(sys.argv)>2:
    last=vs[-1]; c,names=tab[last]
    for k in keys[:6]:
        print('   ', last, k, names[k].most_common(8))

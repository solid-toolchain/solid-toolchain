import json, sys, collections, re
for app in sys.argv[1:]:
    rows = json.load(open(f'/Users/thomas/dev/optexp-scratch/out/rep-{app}.json'))
    envs = collections.Counter(r['env'] for r in rows)
    env = 'client' if 'client' in envs else max(envs, key=envs.get)
    rows = [r for r in rows if r['env'] == env]
    crash = [r for r in rows if any(s.get('reason') == 'report-crash' for s in r['skipped'])]
    rows = [r for r in rows if r not in crash]
    def group(i):
        return 'lib' if re.search(r'/packages/(core|[^/]+)/(dist|src)/', i) and app == 'kobalte' else ('mdx' if i.endswith(('.mdx', '.md')) else 'app')
    print(f'=== {app} (env {env}): modules {len(rows)}, changed {sum(r["changed"] for r in rows)}, report crashes {len(crash)}')
    for g in sorted({group(r['id']) for r in rows}):
        rs = [r for r in rows if group(r['id']) == g]
        c = collections.Counter((s['pass'], s['reason']) for r in rs for s in r['skipped'])
        names = collections.defaultdict(set)
        for r in rs:
            for s in r['skipped']: names[(s['pass'], s['reason'])].add(s['name'])
        print(f'  [{g}] modules {len(rs)}, changed {sum(r["changed"] for r in rs)}')
        for (p, why), n in c.most_common(25):
            print(f'    {p:9} {why:28} {n:5}  e.g. {", ".join(sorted(names[(p, why)])[:4])}')

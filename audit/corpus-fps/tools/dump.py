import json,sys
d=json.load(open('rep/all.json'))['compile']
rules=sys.argv[1].split(',')
for x in d:
    if x['rule'].split('/')[-1] in rules:
        print(f"{x['key'].split('corpus/.cache/')[-1]}:{x['line']}:{x['col']} {x['rule'].split('/')[-1]}\n   {x['msg']}\n   > {x['src'][:150]}")
        for f in x['fixes']:
            print('   FIX',f['msg'],' | '.join(e[:200] for e in f['edits']))

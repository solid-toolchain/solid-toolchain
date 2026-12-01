# python3 -I htmlnorm.py <dirA> <dirB> : compare .html files after normalizing asset hashes and hydration keys
import sys, os, re, difflib
A, B = sys.argv[1], sys.argv[2]
verbose = len(sys.argv) > 3
IGN = os.environ.get('IGNORE')
def norm(s, keys=True):
    if IGN: s = re.sub(IGN, '', s)
    s = re.sub(r'([\w.-]+?)-[A-Za-z0-9_-]{8}\.(js|css|mjs)', r'\1-HASH.\2', s)
    if keys:
        s = re.sub(r'_hk=[0-9a-zA-Z]*', '_hk=K', s)
        s = re.sub(r'data-hk="[^"]*"', 'data-hk="K"', s)
        s = re.sub(r'_\$HY\.r\["[^"]*"\]', '_$HY.r["K"]', s)
        s = re.sub(r'"(?:[0-9a-z]{3,})(_[a-z]+)"', r'"K\1"', s)
        s = re.sub(r'"0[0-9][0-9a-zA-Z]{3,}(-[\w-]+)?"', '"K"', s)
        s = re.sub(r'<!--\$-->\s*<!--/-->', '', s)
    return s
same = diffk = diffo = 0; samples = []
for root, _, files in os.walk(A):
    for f in files:
        if not f.endswith(('.html', '.xml', '.txt')): continue
        pa = os.path.join(root, f); pb = os.path.join(B, os.path.relpath(pa, A))
        if not os.path.exists(pb): print('missing', pb); continue
        a, b = open(pa, encoding='utf8').read(), open(pb, encoding='utf8').read()
        if norm(a, False) == norm(b, False): same += 1
        elif norm(a) == norm(b): diffk += 1
        else:
            diffo += 1
            if len(samples) < 3: samples.append((pa, a, b))
print(f'identical={same} keys-only={diffk} other={diffo}')
for pa, a, b in samples:
    print('===', pa)
    split = lambda t: re.sub(r'([,;>])', r'\1\n', norm(t)).splitlines()
    na, nb = split(a), split(b)
    for l in list(difflib.unified_diff(na, nb, lineterm='', n=1))[:40]: print(l[:300])

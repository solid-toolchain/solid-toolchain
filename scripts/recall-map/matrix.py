"""Rule x position recall matrix (corpus hosts) from score.tsv. The variant per snippet: the
typed one, or the @ts-nocheck one for the rules that stay silent where TypeScript reports the
seed (tsc reports the typed seed: those are TypeScript's catches, not misses).
   python3 matrix.py <out>  -> matrix.md"""
import collections, csv, sys
out = sys.argv[1]
rows = list(csv.DictReader(open(f"{out}/score.tsv"), delimiter="\t"))
tsc_cov = collections.defaultdict(lambda: [0, 0])
for r in rows:
    if r["variant"] == "typed" and r["host"] == "corpus":
        tsc_cov[r["snippet"]][0] += 1; tsc_cov[r["snippet"]][1] += (r["tsc"] == "True" and r["reported"] == "False")
ts_covered = {s for s, (n, t) in tsc_cov.items() if t >= 0.8 * n}
pos_order = ["top", "after-call", "module-await", "helper", "child", "show", "and", "for", "wrapper", "provider", "not-server", "exported-unrendered", "timer", "microtask", "handler"]
cell = collections.defaultdict(lambda: [0, 0]); tot = collections.defaultdict(lambda: [0, 0]); meta = {}
for r in rows:
    if r["host"] != "corpus": continue
    want = "nocheck" if r["snippet"] in ts_covered else "typed"
    if r["variant"] != want: continue
    k = (r["rule"].removeprefix("solid/"), r["snippet"]); meta[k] = want
    cell[(k, r["position"])][0] += 1; cell[(k, r["position"])][1] += r["reported"] == "True"
    tot[k][0] += 1; tot[k][1] += r["reported"] == "True"
lines = ["| rule | seed | variant | " + " | ".join(pos_order) + " | total |", "|" + "---|" * (len(pos_order) + 4)]
for k in sorted(tot):
    cells = []
    for p in pos_order:
        n, x = cell.get((k, p), (0, 0))
        cells.append(f"{x}/{n}" if n else "")
    n, x = tot[k]
    lines.append(f"| {k[0]} | {k[1]} | {meta[k]} | " + " | ".join(cells) + f" | **{x}/{n} ({100*x/n:.0f}%)** |")
open(f"{out}/matrix.md", "w").write("\n".join(lines) + "\n")
print("\n".join(lines)); print("TS-covered seeds (judged @ts-nocheck):", sorted(ts_covered))

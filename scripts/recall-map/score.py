"""The recall map's scorer: joins manifest.json with the passes' reports (report.tsv: dom,
client, ssr; cli.json: the project pass). A seeded file counts as reported in a pass when its
rule reports more there than in the unseeded original (seeds/_orig) in the same pass. Writes
score.tsv (one row per seeded file) and prints tables per rule x snippet x variant x host, and
per rule x position (corpus hosts)."""
import collections, json, os, sys
out = sys.argv[1]
manifest = json.load(open(f"{out}/manifest.json"))
count = collections.Counter()  # (file, pass, rule) -> n
unchecked = collections.defaultdict(set)
for line in open(f"{out}/report.tsv"):
    key, p, rule, *_ = line.rstrip("\n").split("\t")
    if rule == "(unchecked)": unchecked[key].add(p)
    else: count[(key, p, rule)] += 1
try:
    for f in json.load(open(f"{out}/cli.json"))["files"]:
        rel = os.path.relpath(f["path"], f"{out}/project") if os.path.isabs(f["path"]) else f["path"]
        for d in f["diagnostics"]: count[(rel, "cli", d["rule"])] += 1
except Exception as e:
    print("no cli pass:", e, file=sys.stderr)
# tsc: errors per file (seeds/... paths), compared with the original's the same way.
import re
try:
    for line in open(f"{out}/tsc.txt"):
        m = re.match(r"^(seeds(?:-nc)?/[^(]+)\(\d+,\d+\): error TS\d+", line)
        if m: count[(m.group(1), "tsc", "*")] += 1
except FileNotFoundError:
    pass
PASSES = ["dom", "client", "ssr", "cli"]
def orig(e):
    root = e["file"].split("/", 1)[0]
    return f"{root}/_orig/" + e["corpus"].replace("/", "__").removesuffix(".tsx") + ".tsx"
rows = []
for e in manifest:
    o = orig(e)
    passes = [p for p in PASSES if count[(e["file"], p, e["rule"])] > count[(o, p, e["rule"])]]
    e["passes"] = ",".join(passes); e["reported"] = bool(passes)
    e["tsc"] = count[(e["file"], "tsc", "*")] > count[(o, "tsc", "*")]
    e["unchecked"] = ",".join(sorted(unchecked.get(e["file"], ())))
    e["host"] = e["corpus"] if e["corpus"].startswith("min-") else "corpus"
    rows.append(e)
cols = ["rule", "snippet", "variant", "position", "host", "corpus", "component", "exported", "reported", "passes", "tsc", "unchecked", "file"]
with open(f"{out}/score.tsv", "w") as fh:
    fh.write("\t".join(cols) + "\n")
    for r in rows: fh.write("\t".join(str(r.get(c, "")) for c in cols) + "\n")
def table(keyf, title):
    by = collections.defaultdict(lambda: [0, 0])
    for r in rows:
        k = keyf(r)
        if k is None: continue
        by[k][0] += 1; by[k][1] += r["reported"]; by[k].append(r["tsc"] and not r["reported"])
    print(f"\n## {title} | tsc-only\n")
    for k in sorted(by): print(*k, by[k][0], by[k][1], f"{100*by[k][1]/by[k][0]:.0f}%", sum(by[k][2:]), sep="\t")
table(lambda r: (r["rule"], r["snippet"], r["variant"], r["host"]), "rule snippet variant host | seeded reported recall")
table(lambda r: (r["rule"], r["snippet"], r["variant"], r["position"]) if r["host"] == "corpus" else None, "corpus hosts: rule snippet variant position | seeded reported recall")
table(lambda r: (r["rule"], r["snippet"], r["variant"], r["position"]) if r["host"] == "min-rendered" else None, "min-rendered: rule snippet variant position | seeded reported recall")

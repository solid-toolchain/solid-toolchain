"""The recall map's F1 explainer driver: for the seeds of the rules that need `executes`
(research F1), asks F1's answer at the seeded bug node (crates/solid_check/tests/
recall_map_explain.rs) and tabulates the first blocker per rule x position (silent seeds) into
explain.tsv / explain.md.   python3 explain.py <out> <repo root>"""
import collections, csv, os, subprocess, sys
out, root = sys.argv[1], sys.argv[2]
MARKERS = {  # snippet -> (build, marker text)
    "single-arg-effect": ("client", '__createEffect(() => { console.log("seed"); })'),
    "setup-write": ("client", "__setW(1)"),
    "memo-write": ("client", "__setW(2)"),
    "store-write-in-timer": ("client", "__st.n = 1"),
    "module-signal-written-in-render": ("server", "__setG(__g() + 1)"),
    "module-signal-prop-write": ("server", "__setG(props.user)"),
    "string-class": ("client", '"seed " + (__on() ? "on" : "")'),
}
rows = [r for r in csv.DictReader(open(f"{out}/score.tsv"), delimiter="\t")
        if r["snippet"] in MARKERS and r["variant"] == "nocheck"]
with open(f"{out}/explain.in", "w") as fh:
    for r in rows:
        b, m = MARKERS[r["snippet"]]
        fh.write(f"{out}/{r['file']}\t{b}\t{m}\n")
env = dict(os.environ, RECALL_MAP_EXPLAIN=f"{out}/explain.in", RECALL_MAP_EXPLAIN_OUT=f"{out}/explain.out")
subprocess.run(["cargo", "nextest", "run", "--release", "-p", "solid_check", "--test", "recall_map_explain"],
               cwd=root, env=env, check=True, capture_output=True)
answers = {}
for line in open(f"{out}/explain.out"):
    path, *rest = line.rstrip("\n").split("\t", 1)
    answers[os.path.relpath(path, out)] = rest[0] if rest else ""
def bucket(a):
    kind, _, detail = a.partition(" ")
    if kind == "Abrupt":
        return f"Abrupt {detail.split('`')[1][:50] if '`' in detail else detail}"
    if kind == "Invoked":
        return "Invoked " + detail.split(" `")[0]
    return kind
tab = collections.Counter(); ex = {}
with open(f"{out}/explain.tsv", "w") as fh:
    fh.write("rule\tsnippet\tposition\thost\treported\tanswer\tfile\n")
    for r in rows:
        a = answers.get(r["file"], "?")
        fh.write("\t".join([r["rule"], r["snippet"], r["position"], r["host"], r["reported"], a, r["file"]]) + "\n")
        if r["reported"] == "False":
            k = (r["rule"], bucket(a)); tab[k] += 1; ex.setdefault(k, r["file"])
for k, v in sorted(tab.items(), key=lambda kv: (kv[0][0], -kv[1])):
    print(v, *k, ex[k], sep="\t")

# The blocker of each silent seed: the deepest link of F1's chain, classified.
def classify(a):
    chain, _, module = a.partition(" || module ")
    links = [l for l in chain.split(" <- ") if l and not l.startswith("site ")]
    last = links[-1] if links else ""
    if last.startswith("Proven"):
        return "F1 proven; the rule's own gate (build, setter, role) refuses"
    if "Deferred" in last:
        return "deferred JSX branch (`!isServer ? <C/> : …`, a conditional child): renderer defers it"
    if "Reach(Unknown(Data" in last:
        return "a JSX condition reads data F1 does not evaluate (a signal's initial value)"
    if "Reach(Unknown(Component" in last:
        return "children of a component tag not proven rendered (imported wrapper, context provider)"
    if "escape=Some(Passed)" in last and "<App" in last:
        return "mount callback `render(() => <App/>, el)` not an entry"
    if "escape=Some(Passed)" in last and "setTimeout" not in last:
        return "function passed to a call (timer/microtask callback, foreign API) not an entry"
    if "escape=Some(Exposed)" in last:
        return "compute function escapes to Solid (Exposed: external-source bridge / getOwner)"
    if "escape=Some(Other)" in last and "() => <__Seed" in last:
        return "<For>/<Index> row callback not an entry"
    if "escape=Some(Other)" in last:
        return "component handed to a foreign API (router `component:`, object member) not an entry"
    if "escape=Some(Jsx)" in last:
        return "function passed as a JSX prop/handler (escape Jsx) not an entry"
    if "escape=Some(Exported) sites=0" in last or "escape=Some(Exported)" in last:
        m = module.split("`")[0].strip()
        if module.startswith("completes"):
            return "exported entry not invoked although the module completes (?)"
        return f"exported entry: module not proven to complete ({m.removeprefix('stops: ')})"
    if last.startswith("Abrupt"):
        kind = last.split(" ")[1]
        what = last.split("`")[1] if "`" in last else ""
        if kind == "Jsx":
            return "an earlier component tag in the same JSX not proven to complete"
        if kind == "Call":
            return "an earlier call (hook/foreign/Solid) not proven to return"
        return f"an earlier step may throw ({kind})"
    if "rendered=No" in last:
        return "local helper never called on a proven path"
    return last[:80] or "?"

tab = collections.Counter(); ex = {}
for r in csv.DictReader(open(f"{out}/explain.tsv"), delimiter="\t"):
    if r["reported"] != "False":
        continue
    k = (r["rule"], classify(r["answer"]))
    tab[k] += 1; ex.setdefault(k, (r["position"], r["host"], r["file"]))
with open(f"{out}/explain-blockers.tsv", "w") as fh:
    fh.write("rule\tblocker\tsilent\texample position\thost\tfile\n")
    for k, v in sorted(tab.items(), key=lambda kv: (kv[0][0], -kv[1])):
        fh.write("\t".join([k[0], k[1], str(v), *ex[k]]) + "\n")

import fs from "node:fs";
const all = JSON.parse(fs.readFileSync("rep/keyed.json")).filter(e => e.pass === "compile" && !e.verdict);
const SHELL = ["selective-ssr", "serialization-adapters/src/routes/__root", "spa-mode", "start-basic/src", "start-basic-cloudflare", "start-basic-netlify", "start-basic-nitro", "start-bun", "start-i18n-paraglide"];
const LOCAL_ROOT = ["e2e/solid-start/basic-auth/", "virtual-routes/src/routes/root.tsx", "start-basic-auth/", "start-basic-authjs/", "start-basic-solid-query/", "start-basic-static/", "start-large/", "start-streaming-data-from-server-functions/", "start-supabase-basic/", "start-tailwind-v4/"];
const out = [];
const counts = {};
for (const e of all) {
  let v, fix = "", cause = "", note;
  const f = e.file, a = e.anchor;
  if (e.rule === "solid/self-closing-comp") {
    v = "TRUE"; fix = "SAFE"; note = "style: an element with no children; the fix removes `></tag>` only, same compiled output";
  } else if (e.rule === "solid/no-unused-signal") {
    v = "TRUE"; note = "never written: no setter, a primitive seed";
  } else if (e.rule === "solid/no-destructure") {
    const name = (/function (\w+)/.exec(a) || /const (\w+) =/.exec(a) || [])[1];
    if (/RootDocument|RootLayout/.test(a)) {
      if (LOCAL_ROOT.some(s => f.includes(s))) { v = "FALSE"; cause = "R4"; note = "module-local; every site passes static JSX children (`<Outlet />`, `<DefaultCatchBoundary {...props} />`): the getter tracks nothing"; }
      else { v = "TRUE-P"; note = "`shellComponent`: the router renders it with the document's children"; }
    } else if (/errorComponent: \(\{ error \}|ErrorComponent: \(\{ error \}/.test(a)) {
      if (f.endsWith("_authed.tsx")) { v = "FALSE"; cause = "S1"; note = "every read in setup (`error.message` test, `throw error`): `props.error` there reads the same value"; }
      else { v = "TRUE-P"; note = "inline route option: the router passes a fixed `error` per fallback"; }
    } else if (name === "DefaultCatchBoundary") {
      v = "TRUE-P"; note = "the router passes a fixed `error` per fallback (`defaultErrorComponent`, or `{...props}` forwarded)";
    } else if (["PostErrorComponent", "UserErrorComponent", "PhotoErrorComponent", "PhotoModalErrorComponent"].includes(name)) {
      if (f.includes("start-supabase-basic/src/routes/_authed/posts.$postId")) { v = "TRUE-P"; note = "no caller in the project (the route renders `ErrorComponent`)"; }
      else { v = "TRUE-P"; note = "`errorComponent`: the router passes a fixed `error` per fallback"; }
    } else if (name === "NotFound") { v = "TRUE-P"; note = "callers pass no children or static text"; }
    else if (name === "Test") { v = "FALSE"; cause = "R3"; note = "module-local; only site `<Test {...testCase} />` over `Object.entries` of a module `const` literal"; }
    else if (name === "RenderNestedData") { v = "FALSE"; cause = "S1"; note = "`nested` read only in setup (`nested.inner.shout()`, `nested.whisper()` of module classes, after `makeNested()`)"; }
    else if (name === "CustomMessage" || name === "SharedCard" || name === "Header") { v = "TRUE-P"; note = "callers pass a literal"; }
    else if (name === "ScrollBlock") { v = "TRUE-P"; note = "callers pass nothing: the default always applies"; }
    else if (name === "Content") { v = "TRUE-P"; note = "callers pass static JSX children (components)"; }
    else if (name === "Spinner" && f.includes("file-based")) { v = "TRUE-P"; note = "callers pass a fixed accessor (`isLoading`, `() => true`), `!!match` per instance or nothing"; }
    else if (name === "Spinner") { v = "TRUE"; note = "local `Spinner`; `show={isLoading()}`"; }
    else if (name === "Auth") { v = "TRUE"; note = "callers pass `status={mutation.status()}`; `disabled={status === 'pending'}` never updates"; }
    else if (name === "RenderData") { v = "TRUE"; note = "callers pass `data={loaderData()}`, `data={context()}`; read in JSX"; }
    else if (name === "ResponseHeaders") { v = "TRUE"; note = "the site passes `loaderData().testHeaders` (changes on `router.invalidate()`); read in JSX"; }
    else if (name === "InvoiceFields") { v = "TRUE"; note = "a site passes `disabled={updateInvoiceMutation.status === 'pending'}` (a reactive status) and the invoice"; }
    else if (name === "Photo") { v = "TRUE"; note = "local; `photo={photo()}` of a loader: a new photoId keeps the route component"; }
    else if (name === "Users") { v = "TRUE"; note = "callers pass `search={search().search}`; read in `useQuery`'s options accessor"; }
    else if (name === "ErrorComponent") { v = "TRUE"; note = "public (`export { ErrorComponent }`): callers unknown"; }
    else if (name === "ScriptOnce") { v = "TRUE"; note = "public (`export { ScriptOnce }`); `innerHTML={children + …}`"; }
    else if (/router, children, \.\.\.rest|router, \.\.\.rest/.test(a)) { v = "TRUE"; note = "public (`export { RouterProvider, RouterContextProvider }`): callers unknown"; }
  }
  if (!v) { console.error("UNCLASSIFIED", e.rule, f, e.line, a); continue; }
  out.push([e.rule, f, a, v, fix, cause, note]);
  const k = `${e.rule} ${v}${cause ? " " + cause : ""}`; counts[k] = (counts[k] ?? 0) + 1;
}
// dedupe identical keys (same rule, file, anchor): one row per report, as the ledger counts
fs.writeFileSync("newrows.tsv", out.map(r => r.join("\t")).join("\n") + "\n");
console.log(out.length, counts);

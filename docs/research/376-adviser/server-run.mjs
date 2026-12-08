import { pathToFileURL } from "node:url";
import { writeFileSync } from "node:fs";
const [mod, mode, out] = process.argv.slice(2);
const web = await import("@solidjs/web");
const { App } = await import(pathToFileURL(mod).href);
const head = web.generateHydrationScript();
let body;
if (mode === "string") body = web.renderToString(App);
else body = await new Promise((resolve, reject) => {
  let s = ""; web.renderToStream(App).pipe({ write(c) { s += c; }, end() { resolve(s); } });
  setTimeout(() => reject(new Error("timeout")), 3000);
});
writeFileSync(out, `<!doctype html><html><head>${head}</head><body><div id="app">${body}</div></body></html>`);

import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { JSDOM } from "jsdom";
const [mod, htmlFile] = process.argv.slice(2);
const html = readFileSync(htmlFile, "utf8");
const dom = new JSDOM(html, { runScripts: "dangerously", pretendToBeVisual: true });
const w = dom.window;
for (const k of ["window","document","Node","Element","HTMLElement","HTMLTemplateElement","Text","Comment","DocumentFragment","MutationObserver","Event","CustomEvent","navigator","requestAnimationFrame","getComputedStyle","SVGElement","ShadowRoot"]) {
  try { globalThis[k] = k === "window" ? w : w[k]; } catch {}
}
globalThis._$HY = w._$HY;
const read = () => [...w.document.querySelectorAll("[data-probe]")].map(el => [el.dataset.probe, el.getAttribute("draggable"), el.draggable, w.document.getElementById("app").contains(el)]);
console.log("server-html", w.document.getElementById("app").innerHTML.replace(/<script[\s\S]*?<\/script>/g, "<script/>"));
console.log("before", JSON.stringify(read()));
const before = new Set(w.document.querySelectorAll("[data-probe]"));
const web = await import("@solidjs/web");
const { App } = await import(pathToFileURL(mod).href);
web.hydrate(App, w.document.getElementById("app"));
await new Promise(r => setTimeout(r, 200));
console.log("after", JSON.stringify(read()), "same-nodes", JSON.stringify([...w.document.querySelectorAll("[data-probe]")].map(el => before.has(el))));

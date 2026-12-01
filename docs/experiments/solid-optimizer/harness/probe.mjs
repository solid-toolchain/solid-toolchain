// node probe.mjs <base> <routes.json|comma-routes> <out.json>
// per route: console messages, page errors, SSR nodes reused by hydration, final DOM text hash
import { chromium } from '/Users/thomas/dev/solid-toolchain-optexp/node_modules/.pnpm/playwright@1.65.1/node_modules/playwright/index.mjs';
import { writeFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
const [base, routesArg, out] = process.argv.slice(2);
const routes = routesArg.split(',');
const browser = await chromium.launch();
const results = {};
for (const route of routes) {
  const ctx = await browser.newContext();
  const page = await ctx.newPage();
  const consoleMsgs = [], errors = [], failed = [];
  page.on('console', (m) => consoleMsgs.push(`${m.type()}: ${m.text().slice(0, 300)}`));
  page.on('pageerror', (e) => errors.push(String(e).slice(0, 500)));
  page.on('requestfailed', (r) => failed.push(r.url()));
  await page.addInitScript(() => {
    document.addEventListener('readystatechange', () => {
      if (document.readyState === 'interactive') for (const e of document.querySelectorAll('body *')) e.__ssr = 1;
    });
  });
  let status;
  try {
    const resp = await page.goto(base + route, { waitUntil: 'networkidle', timeout: 30000 });
    status = resp?.status();
  } catch (e) { errors.push('goto: ' + e.message.slice(0, 200)); }
  await page.waitForTimeout(500);
  const hyd = await page.evaluate(() => {
    const all = [...document.querySelectorAll('body *')];
    return { total: all.length, reused: all.filter((e) => e.__ssr).length, hydrated: !!(window._$HY && window._$HY.done) };
  }).catch(() => null);
  const html = await page.evaluate(() => document.body.innerHTML.replace(/_hk="?[0-9a-zA-Z]*"?/g, '').replace(/"0[0-9][0-9a-zA-Z]{3,}(-[\w-]+)?"/g, '"K"')).catch(() => '');
  results[route] = { status, hyd, console: consoleMsgs, errors, failed: failed.length, domHash: createHash('sha1').update(html).digest('hex').slice(0, 12), domLen: html.length };
  console.log(route, status, JSON.stringify(hyd), 'console', consoleMsgs.length, 'errors', errors.length, 'hash', results[route].domHash);
  for (const m of [...errors, ...consoleMsgs.filter((m) => /hydrat|mismatch|error/i.test(m))].slice(0, 6)) console.log('   ', m.slice(0, 250));
  await ctx.close();
}
await browser.close();
writeFileSync(out, JSON.stringify(results, null, 1));

import { chromium } from '/Users/thomas/dev/solid-toolchain-optexp/node_modules/.pnpm/playwright@1.65.1/node_modules/playwright/index.mjs';
const b = await chromium.launch();
for (const base of process.argv.slice(2)) {
  const p = await b.newPage(); const con = []; p.on('console', (m) => con.push(m.type() + ': ' + m.text().slice(0, 200))); p.on('pageerror', (e) => con.push('PAGEERROR ' + e));
  await p.addInitScript(() => document.addEventListener('readystatechange', () => { if (document.readyState === 'interactive') for (const e of document.querySelectorAll('body *')) e.__ssr = 1; }));
  await p.goto(base, { waitUntil: 'networkidle' }); await p.waitForTimeout(300);
  const ssrUid = await p.evaluate(() => document.querySelector('#K-after')?.dataset.uid);
  const k = await p.evaluate(() => [...document.querySelectorAll('#K *')].map((e) => (e.id || e.tagName) + (e.__ssr ? '' : '(NEW)')).join(','));
  const before = await p.locator('#K-btn').innerText(); await p.click('#K-btn'); const after = await p.locator('#K-btn').innerText();
  console.log(base, 'K nodes:', k, '| uid', ssrUid, '| btn', before, '->', after, '| count K-btn', await p.locator('#K-btn').count(), '| console', con.join(' || '));
  await p.close();
}
await b.close();

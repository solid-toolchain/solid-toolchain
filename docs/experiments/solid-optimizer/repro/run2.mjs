import { chromium } from '/Users/thomas/dev/solid-toolchain-optexp/node_modules/.pnpm/playwright@1.65.1/node_modules/playwright/index.mjs';
const [base] = process.argv.slice(2);
const b = await chromium.launch(); const out = {};
for (const hash of ['', '#d5fail']) {
  const p = await b.newPage(); const con = [];
  await p.addInitScript(() => document.addEventListener('readystatechange', () => { if (document.readyState === 'interactive') for (const e of document.querySelectorAll('body *')) e.__ssr = 1; }));
  p.on('console', (m) => con.push(m.type() + ': ' + m.text().slice(0, 160))); p.on('pageerror', (e) => con.push('PAGEERROR ' + e));
  await p.goto(base + '/' + hash, { waitUntil: 'networkidle' }); await p.waitForTimeout(300);
  const snap = async (tag) => { const log = await p.evaluate(() => (globalThis.__log ??= []).splice(0)); const txt = await p.evaluate(() => [...document.querySelectorAll('section')].map((s) => s.id + ': ' + s.innerText.replace(/\s+/g, ' ') + (s.id === 'B2' || s.id === 'B' ? ' style=' + s.querySelector('p').getAttribute('style') : '')).join('\n')); console.log(`--- ${hash || 'default'} ${tag}\n` + (log.length ? 'log: ' + log.join(' | ') + '\n' : '') + (tag === 'mount' || tag === 'end' ? txt + '\n' : '')); };
  console.log('hydration reused', await p.evaluate(() => { const a = [...document.querySelectorAll('body *')]; return a.filter((e) => e.__ssr).length + '/' + a.length + ' notReused=' + a.filter((e) => !e.__ssr).map((e) => e.id || e.tagName).slice(0, 12).join(','); }));
  await snap('mount');
  if (!hash) {
    await p.click('#A-toggle'); await snap('A off'); await p.click('#A-toggle'); await snap('A on');
    await p.click('#B-inc'); await snap('B inc'); await p.click('#B2-inc'); await snap('B2 inc'); await p.click('#B2-inc'); await snap('B2 inc');
    for (let i = 0; i < 3; i++) { await p.click('#C-inc'); await snap('C inc'); }
    await p.click('#D-fail'); await p.waitForTimeout(100); await snap('D fail');
    await p.click('#E-set'); await snap('E set');
    await p.click('#H-bob'); await snap('H bob'); await p.click('#H-null'); await snap('H null'); await p.click('#H-mnull'); await snap('H mode null');
    await p.click('#I-set'); await snap('I set'); await p.click('#J-set'); await snap('J set');
    await snap('end');
  }
  console.log('console:', con.join(' || '));
  await p.close();
}
await b.close();

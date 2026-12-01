import { chromium } from '/Users/thomas/dev/solid-toolchain-optexp/node_modules/.pnpm/playwright@1.65.1/node_modules/playwright/index.mjs';
const base = process.argv[2];
const browser = await chromium.launch();
const page = await browser.newPage();
const log = [];
page.on('console', (m) => log.push(`${m.type()}: ${m.text().slice(0, 200)}`));
page.on('pageerror', (e) => log.push('PAGEERROR ' + e));
let navs = 0; page.on('framenavigated', (f) => { if (f === page.mainFrame()) navs++; });
const step = async (name, fn) => { try { const r = await fn(); console.log('OK ', name, r ?? ''); } catch (e) { console.log('ERR', name, e.message.split('\n')[0]); } };
await page.goto(base + '/', { waitUntil: 'networkidle' });
await page.evaluate(() => (window.__marker = 1));
await step('buttons', async () => (await page.locator('button').allInnerTexts()).map((t) => t.trim()).filter(Boolean).slice(0, 12).join(' | '));
await step('generate', async () => { await page.getByRole('button', { name: 'Generate address' }).click(); await page.waitForTimeout(2500); return (await page.locator('main').innerText()).match(/[a-z0-9._-]+@[a-z0-9.-]+/)?.[0]; });
await step('nav about', async () => { await page.click('a[href="/about"]'); await page.waitForURL('**/about'); return (await page.locator('h1').first().innerText()); });
await step('nav blog post', async () => { await page.goto(base + '/blog', { waitUntil: 'networkidle' }); await page.evaluate(() => (window.__marker = 1)); await page.locator('a[href="/blog/is-temporary-email-safe"]:visible').first().click(); await page.waitForURL('**/is-temporary-email-safe', { timeout: 10000 }); return page.url() + ' marker=' + (await page.evaluate(() => window.__marker)); });
await step('back', async () => { await page.goBack(); await page.waitForTimeout(500); return page.url() + ' marker=' + (await page.evaluate(() => window.__marker)); });
await step('language select', async () => { const s = page.locator('select').first(); const opts = await s.locator('option').evaluateAll((o) => o.map((x) => x.value)); await s.selectOption(opts.find((v) => /zh/.test(v)) ?? opts[1]); await page.waitForTimeout(1000); return page.url() + ' ' + (await page.locator('h1').first().innerText()); });
await step('contact form', async () => {
  await page.goto(base + '/contact', { waitUntil: 'networkidle' });
  const fields = page.locator('form input, form textarea');
  const n = await fields.count();
  for (let i = 0; i < n; i++) { const f = fields.nth(i); const t = await f.getAttribute('type'); if (t === 'hidden' || t === 'checkbox') continue; await f.fill(i === 0 ? 'me@example.com' : 'Hello from the optimizer experiment, a message long enough.'); }
  await page.locator('form button[type=submit], form button').last().click();
  await page.waitForTimeout(2000);
  return (await page.locator('form').first().innerText()).replace(/\s+/g, ' ').slice(0, 160) || (await page.locator('main').innerText()).slice(0, 160);
});
console.log('full navigations', navs, 'console', log.length); for (const l of log.slice(0, 10)) console.log('  ', l);
await browser.close();

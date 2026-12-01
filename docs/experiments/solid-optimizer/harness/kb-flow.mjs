// node kb-flow.mjs <base> : Kobalte docs interactions; prints results + console
import { chromium } from '/Users/thomas/dev/solid-toolchain-optexp/node_modules/.pnpm/playwright@1.65.1/node_modules/playwright/index.mjs';
const base = process.argv[2];
const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 1280, height: 900 } });
page.setDefaultTimeout(8000);
const log = [];
page.on('console', (m) => log.push(`${m.type()}: ${m.text().slice(0, 200)}`));
page.on('pageerror', (e) => log.push('PAGEERROR ' + e));
const step = async (name, fn) => { try { console.log('OK ', name, String((await fn()) ?? '').replace(/\s+/g, ' ').slice(0, 140)); } catch (e) { console.log('ERR', name, e.message.split('\n')[0]); } };
const go = async (p) => { await page.goto(base + p, { waitUntil: 'networkidle' }); await page.evaluate(() => (window.__m = 1)); };
const firstExample = () => page.locator('main [data-kb-example], main .example, main').first();

await go('/docs/core/components/select');
await step('select pick', async () => {
  await page.getByRole('button', { name: /select a fruit|fruit/i }).first().click().catch(async () => page.locator('main [aria-haspopup="listbox"]').first().click());
  await page.getByRole('option', { name: 'Banana' }).first().click();
  return await page.locator('main [aria-haspopup="listbox"]').first().innerText();
});
await go('/docs/core/components/dialog');
await step('dialog open/escape', async () => {
  await page.locator('main button[aria-haspopup="dialog"]').first().click();
  const d = page.getByRole('dialog').first(); await d.waitFor(); const t = await d.innerText();
  await page.keyboard.press('Escape'); await d.waitFor({ state: 'detached' }).catch(() => {});
  return t.slice(0, 60) + ' | open after esc: ' + (await page.getByRole('dialog').count());
});
await go('/docs/core/components/switch');
await step('switch toggle', async () => {
  const s = page.getByRole('switch').first(); const before = await s.isChecked(); await s.locator('xpath=ancestor::*[self::label or @data-kb-switch][1]').first().click().catch(() => s.click({ force: true })); return `${before} -> ${await s.isChecked()}`;
});
await go('/docs/core/components/toast');
await step('toast show', async () => {
  await page.locator('main button').filter({ hasText: /show|toast/i }).first().click();
  await page.waitForTimeout(800);
  return (await page.locator('[role=status], li[role=status], [data-kb-toast], ol li').allInnerTexts()).join(' / ').slice(0, 120);
});
await go('/docs/core/components/tabs');
await step('tabs', async () => { const t = page.getByRole('tab').nth(1); await t.click(); return (await t.getAttribute('aria-selected')) + ' ' + (await page.getByRole('tabpanel').first().innerText()).slice(0, 50); });
await go('/docs/core/components/combobox');
await step('combobox type', async () => { const c = page.getByRole('combobox').first(); await c.click(); await c.fill('Ba'); await page.waitForTimeout(500); return (await page.getByRole('option').allInnerTexts()).join(','); });
await go('/docs/core/components/accordion');
await step('accordion', async () => { const b = page.locator('main button[aria-expanded]').first(); const a = await b.getAttribute('aria-expanded'); await b.click(); return `${a} -> ${await b.getAttribute('aria-expanded')}`; });
await go('/docs/core/components/checkbox');
await step('checkbox', async () => { const c = page.getByRole('checkbox').first(); const a = await c.isChecked(); await c.click({ force: true }); return `${a} -> ${await c.isChecked()}`; });
await go('/docs/core/components/text-field');
await step('text field', async () => { const i = page.locator('main input[type=text], main input:not([type])').first(); await i.fill('hello optimizer'); return await i.inputValue(); });
await go('/docs/core/overview/introduction');
await step('sidebar nav + back', async () => {
  await page.locator('a[href="/docs/core/components/button"]').first().click(); await page.waitForURL('**/button');
  const m1 = await page.evaluate(() => window.__m); await page.goBack(); await page.waitForURL('**/introduction');
  return `marker after nav ${m1}, after back ${await page.evaluate(() => window.__m)}`;
});
console.log('console', log.length); for (const l of log.slice(0, 12)) console.log('  ', l);
await browser.close();

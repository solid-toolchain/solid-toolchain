import { renderToString } from '@solidjs/web';
import { App } from './app';
export function render() { (globalThis as any).__D5 = { v: 'ok' }; (globalThis as any).__log = []; return renderToString(() => <App />); }

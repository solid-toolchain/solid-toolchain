import { hydrate } from '@solidjs/web';
import { App } from './app';
if (!location.hash.includes('d5fail')) (globalThis as any).__D5 = { v: 'ok' };
hydrate(() => <App />, document.getElementById('app')!);

import { render } from '@solidjs/web';
import { App } from './app';
if (!location.hash.includes('d5fail')) (globalThis as any).__D5 = { v: 'ok' };
render(() => <App />, document.getElementById('app')!);

import { renderToString } from '@solidjs/web';
import App from './App';

export function render() {
  return renderToString(() => <App />);
}

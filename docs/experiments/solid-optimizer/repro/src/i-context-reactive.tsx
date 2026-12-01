// I: a provider whose value is a signal read; the pass substitutes the expression at each reader.
import { createContext, useContext, createSignal } from 'solid-js';
const Theme = createContext<string>('none');
const [theme, setTheme] = createSignal('dark');
(globalThis as any).__setTheme = setTheme;
export function CaseI() {
  return (
    <section id="I">
      <button id="I-set" onClick={() => setTheme('light')}>light</button>
      <Theme value={theme() || 'dark'}>
        <span id="I-r">{useContext(Theme)}</span>
      </Theme>
    </section>
  );
}

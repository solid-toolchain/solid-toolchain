// Code another module runs: it clicks an element before the first render settles.

// A component that clicks its own element; the click bubbles to its ancestors.
export function Clicker() {
  return <span ref={(el) => queueMicrotask(() => el.click())}>c</span>;
}

// A helper handed an element.
export function clickLater(el: HTMLElement) {
  queueMicrotask(() => el.click());
}

// A component that clicks the element its children render.
export function Presser(props: { children?: any }) {
  const nodes = props.children;
  queueMicrotask(() => (nodes as HTMLElement).click());
  return <div>{nodes}</div>;
}

// A component that clicks a `<b>` inside the element its children render.
export function Finder(props: { children?: any }) {
  const nodes = props.children;
  queueMicrotask(() => (nodes as HTMLElement).querySelector("b")?.click());
  return <div>{nodes}</div>;
}

import { createSignal } from "solid-js";

const [text, setText] = createSignal<string | undefined>("a");

function Child(props: { text: string }) {
  return <i>{props.text.toUpperCase()}</i>;
}

function Guarded(props: { text?: string }) {
  const t = props.text;
  return <b>{t !== undefined && <Child text={t} />}</b>;
}

export function App() {
  return (
    <div>
      <Guarded text={text()} />
      <button onClick={() => setText(undefined)}>clear</button>
    </div>
  );
}

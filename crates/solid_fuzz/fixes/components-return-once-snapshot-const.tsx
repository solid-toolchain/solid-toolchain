import { createSignal } from "solid-js";

const [user, setUser] = createSignal<string | undefined>("ann");

function Avatar(props: { user?: string }) {
  const missing = !props.user;
  if (missing) return <i>nobody</i>;
  return <b>someone</b>;
}

export function App() {
  return (
    <div>
      <Avatar user={user()} />
      <button onClick={() => setUser(undefined)}>clear</button>
    </div>
  );
}

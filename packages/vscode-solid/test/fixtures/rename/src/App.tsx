import { For } from "solid-js";
import { Button, total } from "./index";
import { View } from "./View.tsrx";
export function App() {
  const items = ["a"];
  return (
    <div>
      <Button label="x">inner</Button>
      <For each={items}>{(item) => <span>{item}</span>}</For>
      <p>{total()}</p>
      <View items={items} title="t" as="b" />
    </div>
  );
}

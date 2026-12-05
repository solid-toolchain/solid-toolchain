// @ts-nocheck
import {
  createSignal,
  Dynamic as D,
} from "solid-js";
import { isServer } from "@solidjs/web";

export function App() {
  const [tag, setTag] = createSignal("b");
  return (
    <D component={tag()} onClick={() => setTag(isServer ? "s" : "i")}>
      dynamic
    </D>
  );
}

import { Toggle, Tri } from "./shared/Classes";
import { Marked } from "./shared/Markers";
import { Maybe } from "./shared/Unbound";
import { Card } from "./shared/Markup";
import { Field } from "./shared/Ids";
import { Panel, Menu } from "./shared/Dead";
import { Rows } from "./shared/Keyed";
import { List, Flags } from "./shared/Props";
import { rename, pageTitle } from "./shared/actions";
import { saveTitle, loadCount } from "./shared/server";
import { Counter } from "./no-write-in-pure-computation-exported";

export default function App() {
  return (
    <main>
      <Toggle />
      <Tri />
      <Marked title="t" label="l" />
      <Maybe when name="n" />
      <Card src="/a.png" a="a" b="b" />
      <Field label="name" />
      <Panel />
      <Menu />
      <Rows />
      <Counter />
      <List title="t" src="/b.png" />
      <Flags>
        <button onClick={() => rename("x").then(pageTitle).then(() => saveTitle("y")).then(loadCount)}>save</button>
      </Flags>
    </main>
  );
}

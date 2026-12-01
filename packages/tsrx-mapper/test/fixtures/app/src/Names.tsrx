// Renames TypeScript writes through the projection: a dynamic tag's closing expression, and a
// binding a shorthand attribute reads (declined: solid-lsp spells it, `{count}` → `count={n}`).
import { Badge } from "./Badge.tsrx";
export function Names(props: { as: string; label: string }) @{
  const count = 1;
  <div>
    <{props.as}>text</{props.as}>
    <Badge {count} label={props.label} />
  </div>
}

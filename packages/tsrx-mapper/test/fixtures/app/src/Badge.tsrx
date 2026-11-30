// Non-ASCII before the error, on the same line: columns must count UTF-16 units, not bytes.
export function Badge(props: { label: string; count: number }) @{
  const title = "🚀 é"; const wrong: number = props.label;
  <span title={title}>{props.count}</span>
}

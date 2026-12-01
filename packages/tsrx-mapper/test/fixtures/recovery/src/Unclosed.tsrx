// The compiler rejects this file (the `@if` in `View` is unclosed): the mapper serves the
// parser's editor recovery with the compiler's error, so `Card` keeps its types.
export function Card(props: { title: string; count: number }) @{
  <h1>{props.title}</h1>
}

export function View({ shown }: { shown: boolean }) @{
  @if (shown) {
    <Card title="a" count={1} />
}

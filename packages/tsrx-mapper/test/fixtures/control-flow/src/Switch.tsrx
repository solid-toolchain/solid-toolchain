// @switch / @case / @default: a case that can never match, and errors in the bodies.
export function Switch(props: { kind: "a" | "b"; n: number }) @{
  <section>
    @switch (props.kind) {
      @case "a": {
        <p>{props.n.trim()}</p>
      }
      @case "c": {
        <p>never</p>
      }
      @default: {
        <p>{props.kind.nope}</p>
      }
    }
  </section>
}

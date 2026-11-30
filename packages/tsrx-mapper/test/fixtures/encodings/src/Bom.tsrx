// A byte-order mark before everything, then a type error and a generated-code error.
export function Bom(props: { n: number }) @{
  <div>
    @for (const x of props.n) {
      <i>{x}</i>
    }
    <p>{props.n.trim()}</p>
  </div>
}

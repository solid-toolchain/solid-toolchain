// Event handlers, refs, a dynamic tag and a shorthand prop.
export function Events(props: { n: number; as: number; title: number }) @{
  let input!: HTMLInputElement;
  const title = { nope: true };
  <div>
    <button onClick={(event) => event.nope}>a</button>
    <button onClick={42}>b</button>
    <div ref={input} />
    <{props.as} />
    <input {title} />
  </div>
}

import { Button, total, setCount } from "./index";
export const heading = "h";
export function View(props: { items: string[]; title: string; as: string }) @{
  const title = "x";
  const label = props.title;
  <div>
    <Button {label}>inner</Button>
    @for (const item of props.items; index i) {
      <span>{item}{i()}</span>
    }
    @if (total() > 1) {
      <p onClick={() => setCount(0)}>{total()}</p>
    }
    <data value={total()} />
    @switch (props.title) {
      @case "a": {
        <b>a</b>
      }
      @default: {
        <b {title}>d</b>
      }
    }
    @try {
      <p>{props.title}</p>
    } @catch (err, reset) {
      <p onClick={() => reset()}>{err.message}</p>
    }
    <{props.as}>dyn</{props.as}>
    <input {title} />
    <h1 {heading} />
  </div>
}

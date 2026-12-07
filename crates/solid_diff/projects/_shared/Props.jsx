import { createSignal, createUniqueId } from "solid-js";

export function List(props) {
  const id = createUniqueId();
  return (
    <ul id={id} className="list">
      <li draggable>{/*@once*/ props.title}</li>
      <img src={props.src} draggable={false} />
    </ul>
  );
}

export function Flags(props) {
  const [on, setOn] = createSignal(false);
  return (
    <div class={"flag " + (on() ? "on" : "")} onClick={() => setOn(!on())}>
      {props.children}
    </div>
  );
}

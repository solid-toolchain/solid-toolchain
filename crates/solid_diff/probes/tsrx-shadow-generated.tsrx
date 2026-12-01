// Every built-in the lowering generates next to a module binding of its name: each generated tag
// renders Solid's built-in, imported under an alias; the authored tags keep the user's.
import { For, Show, Switch, Match, Errored, Loading, Dynamic } from "./mine";

export function View({ items, ready, mode, Tag }) @{
  <div>
    @for (const item of items) {
      <p>{item}</p>
    }
    @if (ready) {
      <p>ready</p>
    }
    @if (mode === 1) {
      <p>one</p>
    } @else if (mode === 2) {
      <p>two</p>
    }
    @switch (mode) {
      @case 3: {
        <b>three</b>
      }
    }
    @try {
      <Tag />
    } @pending {
      <p>wait</p>
    } @catch (err) {
      <p>{err().message}</p>
    }
    <{Tag} x={1} />
  </div>
}

export const Authored = () => (
  <Errored fallback="x">
    <Loading>
      <For each={[]}>{() => <Show when={1}><Dynamic component="a" /></Show>}</For>
      <Switch><Match when={1}>m</Match></Switch>
    </Loading>
  </Errored>
);

// A `@for` item named like a built-in, read by a nested `@if`.
export function Items({ rows }) @{
  @for (const Show of rows) {
    @if (Show) {
      <p>row</p>
    }
  }
}

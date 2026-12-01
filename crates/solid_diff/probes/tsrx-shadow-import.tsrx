// An imported `Show` is the authored tag's, not `@if`'s: the generated tag imports Solid's
// `Show` under an alias.
import { Show } from "./mine";

export function View({ ready }) @{
  @if (ready) {
    <p>ready</p>
  } @else {
    <p>not ready</p>
  }
}

export const Other = () => <Show when={true}>authored</Show>;

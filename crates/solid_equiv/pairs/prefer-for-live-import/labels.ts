// An import is a live binding: the module that exports a `let` may write it after it ran.
export let label = "x";
export function relabel(next: string) {
  label = next;
}

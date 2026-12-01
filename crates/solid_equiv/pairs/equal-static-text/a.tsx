// Must come out equal: a static expression child and the same text written as text.
export function Static() {
  return <div class="x">{"hello"} {1 + 1}</div>;
}

// @if / @else if / @else: errors in each test and each branch body.
export function If(props: { count: number; label: string }) @{
  <div>
    @if (props.count.length) {
      <p>{props.label.toFixed()}</p>
    } @else if (props.label > 1) {
      <p>{props.count}</p>
    } @else {
      <p>{props.label.nope}</p>
    }
  </div>
}

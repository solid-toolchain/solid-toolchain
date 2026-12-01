const é = "✓✓✓";
export function Mark() @{
  <b>{é}</b>
}
export function View() @{
  @if (é {
    <div />
  }
}

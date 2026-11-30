// A component with a scoped <style>: class values and refs go through generated setup.
export function Styled(props: { tone: number; count: number }) @{
  <>
    <div class={props.tone.trim()} ref={props.count}>
      <span class="x">{props.count.nope}</span>
    </div>
    <style>
      div { color: red; }
      .x { color: blue; }
    </style>
  </>
}

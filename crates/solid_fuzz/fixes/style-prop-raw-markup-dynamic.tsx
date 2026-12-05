import { Dynamic } from "@solidjs/web";

// C8, #69 item 4: `<Dynamic>` makes the module's server markup raw (`MARKUP_RAW`), which no
// longer refuses the style string's object form: both forms print the same bytes. Here the
// raw element comes first in the element's own root, as a tag that swallows what follows
// (`plaintext`) or one that does not.
export function Swallowed(props: { open?: boolean }) {
  return (
    <div>
      <Dynamic component={props.open ? "b" : "plaintext"} />
      <p style="color: red; width: 1px">x</p>
    </div>
  );
}

export function Elsewhere() {
  return (
    <>
      <p style="color: red">y</p>
      <Dynamic component="i">z</Dynamic>
    </>
  );
}

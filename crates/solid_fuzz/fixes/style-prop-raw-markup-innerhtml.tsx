// C8, #69 item 4: raw server HTML before the element in its own root (an `innerHTML` that
// opens a `<textarea>`, which reads the rest of the markup as text) parses alike around both
// forms of the style: the string's object form is offered.
export function Opened() {
  return (
    <section>
      <i innerHTML={"<textarea>"} />
      <p style="color: red">x</p>
    </section>
  );
}

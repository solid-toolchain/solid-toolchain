// Rules whose answer depends on the hydratable/server-render posture the host attests.
export function Card(props: { src: string; a: string; b: string }) {
  return (
    <section>
      <p>
        <div>block in a paragraph</div>
      </p>
      <li draggable>Item</li>
      <img src={props.src} draggable={false} />
      <textarea>{props.a}{props.b}</textarea>
      <a href="javascript:void(0)">nothing</a>
    </section>
  );
}

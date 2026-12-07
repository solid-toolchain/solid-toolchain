import { createUniqueId } from "solid-js";

// createUniqueId: needs `hydratable: false` attested to be a plain counter on the client.
export function Field(props: { label: string }) {
  const id = createUniqueId();
  return (
    <>
      <label for={id}>{props.label}</label>
      <input id={id} />
    </>
  );
}

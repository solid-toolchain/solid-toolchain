// Contract-excluded (no-boolean-enumerated-attribute: spellcheck is never reported, an ancestor may
// decide), and the host may hydrate: corvu docs Search.tsx:185, list/search.tsx:29 and :80,
// solid-primitives listState.stories.tsx:69 and :268, selection.stories.tsx:158. `false` prints no
// attribute, so the input keeps the inherited/UA spellcheck state (on for a text input) unless an
// ancestor outside the component writes `spellcheck="false"`.
export function Search() {
  return <input type="search" spellcheck={false} />;
}

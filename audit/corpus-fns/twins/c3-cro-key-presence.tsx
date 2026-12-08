// Contract-excluded (components-return-once: key presence is no "condition that changes" under
// the props premise). tanstack solid-router awaited.tsx:34 (`'fallback' in props`), kobalte
// menubar-trigger.tsx:22 (`Object.hasOwn(props, "href")`). A key appears or disappears only through
// a spread whose source changes its keys.
export function Await(props: { fallback?: string; children?: string }) {
  if (!("fallback" in props)) {
    return <span>{props.children}</span>;
  }
  return <b>{props.fallback}</b>;
}

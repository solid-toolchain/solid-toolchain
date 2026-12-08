// Contract-excluded (reactivity: "not a member of a value"), TRUE-P only: a prop's member read once
// in setup and shown later. Corpus: solid-start error-viewer/index.tsx:92 (`props.frame.file`,
// whose every site passes a `<For>`/keyed value anyway), solid-devtools dgraph.tsx:142 and
// structure.tsx:926 (destructured: no-destructure reports those), todomvc routes/index.tsx:38
// (`const location = props.location`, used through members).
export function FrameFile(props: { frame: { file?: string } }) {
  const fileName = props.frame.file;
  return <span>{fileName ?? "<anonymous>"}</span>;
}

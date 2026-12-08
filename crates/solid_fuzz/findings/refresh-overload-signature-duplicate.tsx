// Fuzz gate #1185 (found when #359's probes shifted the seeds; reproduces on origin/main
// 07d777751 with those probes added): `refresh/vite` turns the overloaded `Overloaded` into
// `const Overloaded = _$$component(…)` but keeps its overload signature
// `export function Overloaded(): JSX.Element;`, so the TypeScript output declares `Overloaded`
// twice (oxc's semantic checker: "Identifier `Overloaded` has already been declared"). esbuild
// strips the signature, so the JavaScript runs. A pre-existing refresh-pass bug, not #359's: a
// follow-up. The input is `solid_diff/probes/refresh-hoisting.tsx` with a comment mutated.
// 1185 (refresh-hoisting.tsx)
// Hoisting order with an exported first component, a default exp...ort, and functions that are
// not components (async, generator, two parameters, lowercase, unnamed, overloads).
import { helper } from "./helper";

const before = helper();

export function First(props: { a: number }) {
  return <div>{props.a}</div>;
}

function Second() {
  return <Third />;
}

async function Loading() {
  return <div />;
}

function* Steps() {
  yield <div />;
}

function Pair(a, b) {
  return <div>{a}{b}</div>;
}

function lower() {
  return <div />;
}

export function Overloaded(): JSX.Element;
export function Overloaded(props?: { x: number }) {
  return <div>{props?.x}</div>;
}

declare function Ambient(): JSX.Element;

export default function Third({ children, ...rest }: any = {}) {
  return <section {...rest}>{children}</section>;
}

function Rest(...args) {
  return <div>{args.length}</div>;
}


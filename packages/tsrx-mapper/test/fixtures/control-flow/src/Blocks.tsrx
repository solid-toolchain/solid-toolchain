// Code blocks: a declared return type, setup in an expression-position block.
export function Blocks(props: { n: number }): number @{
  const doubled: string = props.n * 2;
  <p>{doubled}</p>
}

export const Inline = (props: { n: number }) => <div>{@{ const s: string = props.n; <b>{s}</b> }}</div>;


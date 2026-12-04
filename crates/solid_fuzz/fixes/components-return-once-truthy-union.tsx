type Result = { ok: true; value: string } | { ok: false; error: string };

export function Outcome(props: Result) {
  return props.ok ? <b>{props.value}</b> : <i>{props.error}</i>;
}

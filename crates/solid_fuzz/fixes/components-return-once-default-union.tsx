type Result = { ok: true; value: string } | { ok: false; error: string };
const DEFAULT: Result = { ok: false, error: "none" };

export function Outcome(props = DEFAULT) {
  return props.ok ? <b>{props.value}</b> : <i>{props.error}</i>;
}

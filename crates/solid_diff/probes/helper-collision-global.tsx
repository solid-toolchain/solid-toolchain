// Issue #359: the module reads globals that spell helpers' locals. The helpers are imported
// under fresh locals, so the reads still reach the globals; official 2.0.3's imports capture
// them (`typeof _$insert.name` reads the runtime's `insert`: a string, not a stub).
declare const _$insert: unknown, _$template: unknown, _$escape: unknown, a: () => string;
export const Global = () => (
  <div title={a()}>
    {a()}
    {typeof (_$insert as { name: unknown }).name}
    {typeof (_$template as { name: unknown }).name}
    {typeof (_$escape as { name: unknown }).name}
  </div>
);

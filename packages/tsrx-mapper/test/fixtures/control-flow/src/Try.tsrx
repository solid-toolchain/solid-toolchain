// @try / @pending / @catch: the error binding is an accessor, reset takes no argument.
export function Try(props: { n: number }) @{
  <main>
    @try {
      <p>{props.n.trim()}</p>
    } @pending {
      <p>{props.n.nope}</p>
    } @catch (err, reset) {
      <p onClick={() => reset(1)}>{err.message}</p>
    }
  </main>
}

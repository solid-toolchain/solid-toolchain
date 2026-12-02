// The directive written with an escape is not "use server": its literal text is what counts
// (as for the Vite plugin's gate), so the function is neither extracted nor validated, and runs
// where it is, reading `local` as written.
function outer() {
  const local = 1;
  return async () => {
    "use\x20server";
    return local;
  };
}

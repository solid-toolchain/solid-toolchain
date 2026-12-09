// The same write in an exported component an importer calls as a plain function
// (`index.tsx`, at module level, with no owner): Solid's guard does not run, so no report.
import { createSignal } from "solid-js";

export function Plain() {
  const [count, setCount] = createSignal(0);
  setCount(1);
  return count();
}

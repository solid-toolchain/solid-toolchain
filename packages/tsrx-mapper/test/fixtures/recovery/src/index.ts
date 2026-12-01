import { Card } from "./Unclosed.tsrx";
import { Badge } from "./Union.tsrx";

// The recovered `Card` keeps its props: the language server reports `count` (TS2322); the CLI
// stops at the mapper diagnostics, as tsc after a syntax error.
export const card = Card({ title: "t", count: "1" });
export const badge = Badge;

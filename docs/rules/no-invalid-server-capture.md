# `no-invalid-server-capture`

`solid/no-invalid-server-capture` (eslint-plugin-solid 0.20.1's rule, `v2-strict`: error)
exposes the server-function pass's capture check (`transformDirectives`' error, which carries no
location and stops at the first capture) in every check host, each capture at its reference
(`crates/solid_check/src/rules/no_invalid_server_capture.rs`).

- **codeimage, smail, the corpus:** 0 reports from either tool (no capturing server function).
- **Agreement with the compiler, not ground truth.** Every number below compares the rule with
  the server-function pass, and both call the same validator (`server::captures`): they show
  that the rule exposes the pass's verdict, not that the verdict is right. Where the pass was
  wrong, the rule was wrong with it (the reviews of PR #29 found false positives, a bubbled
  declaration's recursion, unreachable references, an arrow's module `this`, and false
  negatives, a class's heritage or computed key, `new.target`, `super`, private names; fixed in
  the shared validator, checked by running the extracted output). The rule reads the directive
  the host's pass extracts (`serverDirective`; nothing where no pass runs), and leaves an untyped
  `this` (TS2683) and a module-level `arguments` (TS2304) TypeScript rejects to TypeScript. The
  gate review's round-2 false positives (literal-constant loops and `if (true) return`, regexp
  and object literals, a template's cooked value, a nested declaration nothing references) and
  false negatives (a template line continuation's `|| x`, a direct `eval`) were fixed in the
  shared validator on `main`; `arguments` in a class field or static block and a misplaced
  `super` (TS2662, TS2660) are parse errors there, not captures.
- **The pass's dead-code proof, not the project's** (audit 3, item 12). The validator skips a
  reference the mode facts prove never runs in the server build. The pass finds those facts from
  the module alone; the check hosts' facts also fold a project's exported constants (#115, #125),
  so the rule used to skip `if (ON) return 1; return x;` (an imported `ON = true`), which the
  pass rejects, and to report `if (false) return x;` inside a server function an imported `false`
  rules out, which the pass accepts. The rule now hands the validator the pass's own view
  (`CheckCx::pass_modes`). On the probe project (imported constants through `./c.js`, a package
  `imports` map and tsconfig `paths`), it reports exactly the captures `transformDirectives`
  rejects; on the corpus, nothing changes (398 reports before and after).
- **The shortcut, pinned** (#169). Where the host proves no import of the module a constant,
  the check reuses the module's mode facts instead of walking them again from the module alone
  (`Values::answered_outside`). Debug builds assert the two views equal wherever a host could
  have answered; `crates/solid_project/tests/checks.rs`
  (`server_captures_match_the_pass_on_generated_modules`) generates 4,000 modules (captures under
  conditions on proven and unproven imports, `isServer`, a namespace member, an unresolved
  module, literals, `typeof window`, before and around the server function's creation) and
  requires the project's reports to equal a single-file check's and the pass's verdict
  (`transform_directives`, server build) on each: about 1,500 rejected and 500 accepted modules
  on each side of the shortcut. With the check reading the project's mode facts (before #167),
  453 of them disagree.
- **Silent on `.tsrx`** (#169). Authored TSRX does not parse as JavaScript, so Vite's
  server-function step runs on it after Solid's compile, on each build's DOM or SSR output,
  while the rules read the lowered module before that compile. The output depends on the
  compile's options: the compile drops an attribute whose value folds to `false`, so
  `data-a={false && (async () => { "use server"; return x; })}` holds no server function in
  either build and the pass accepts it (the rule reported `x`); an SSR build drops event
  handlers; `lowerShow` turns a `<Show>` into a conditional the mode facts fold (a capture the
  pass rejects there and the rule did not see). The check cannot see that output, so it reports
  nothing on a `.tsrx` module, nor does `solid/valid-use-server`'s method check, which reads the
  same slot (a method directive under `false &&` was the same false positive).
- **The pass's verdict** (`crates/solid_diff/tests/checks.rs`, every input holding the directive):
  14 rejected and 116 accepted modules agree, the rule's first report where the pass's error
  points (a module the pass rejects for another reason counts only when that is the method
  directive, the same validator's earlier error). Real-code injection, before the review fixes
  (1,223 corpus async functions given the directive): 291 rejected, 929 accepted, all agreeing
  (3 other errors), 786 captures reported.
- **Generated cases**, before the review fixes (2,300: 11 capture kinds x 11 function shapes x
  10 bodies x 5 directive spellings, `.ts`/`.tsx`/`.js`/`.jsx`, module-level files; each report
  checked by renaming the earlier ones to a global and finding it as the pass's next error): the
  rule and the pass agreed on every case. The plugin: 52 reports the pass does not make (`typeof
  v` in a type, which the output erases), and it misses a marked arrow's `this`/`arguments` (69,
  the pass's error too).
- **Cost:** a substring search per module, a walk only where the directive's text appears (58
  corpus files): within the noise in process (0.4–0.9 ms on codeimage, under 3 ms on the corpus).

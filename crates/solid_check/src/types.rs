//! Type questions (ARCHITECTURE.md D12): what a check asks the type layer where the compiler's
//! facts and the module summaries cannot decide, and the diagnostics that hang on the answer.
//!
//! A check that declares [`crate::Needs::TYPES`] reports such a case with [`CheckCx::ask`]
//! instead of [`CheckCx::report`]: one [`Pending`] holding the [`Question`]s (each at an
//! identifier's span, where the type layer types the token) and the diagnostic to report for
//! each outcome. The host answers the questions when it has a type oracle (the tsrs sidecar,
//! `solid_tsrs`), batched per file, and resolves each pending case with [`Pending::resolve`];
//! without one every answer is [`Answer::Unknown`], which gives the fast-facts result: what
//! the rule reported before it asked anything. So a run with no type layer reports exactly
//! what the rules reported without one, and answers only refine it (a fix added, a case
//! dropped as proven wrong, a case reported as proven right).
//!
//! [`CheckCx::ask`]: crate::CheckCx::ask
//! [`CheckCx::report`]: crate::CheckCx::report

use std::sync::OnceLock;

use solid_kernel::{Diagnostic, Span, Suggestion};
use solid_semantic::host::Build;

/// What a check wants to know about the token at a span.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Ask {
    /// Whether the identifier's type is one of Solid's accessor types: the alias `Accessor`
    /// or `SourceAccessor` (or `Resource`, `InitializedResource`) declared in `solid-js` or
    /// `@solidjs/signals`, checked by the alias declaration's module, not by name alone. A
    /// custom primitive or a library that returns `Accessor<T>` answers yes; `() => T` written
    /// out, or an alias of one's own, answers no.
    Accessor,
    /// Whether the member name at the span (`map` in `items.map(...)`) is the `map` method of
    /// the standard library's `Array` or `ReadonlyArray`: the receiver is an array.
    ArrayMap,
    /// Whether TypeScript accepts a function as the value of the JSX attribute whose name is
    /// at the span (an identifier name, not a namespaced one): the attribute's contextual
    /// type is absent (a hyphenated name the element's attributes do not declare, or no JSX
    /// types), `any` or `unknown`, or it (or a member of its union) has a call signature. A
    /// type that rejects a function answers no, and so does a hyphenated name typed only by
    /// an index signature (TypeScript does not check those in JSX: a miss, never a false
    /// report). It is a **gate** ([`Ask::is_gate`]): a case holding one is reported only when
    /// it answers yes, so a run without a type layer reports nothing there. This keeps a rule
    /// out of what TypeScript's own check reports (D12), asked only where the attribute's
    /// name cannot tell.
    AcceptsFunction,
    /// Whether TypeScript reports one of `codes` on the span (rule: no-invalid-server-capture):
    /// a diagnostic of TypeScript's semantic check of the file (`getSemanticDiagnostics`, in
    /// every program that holds it) whose code is one of `codes` and whose start lies in the
    /// span (at its start, for an empty span). TypeScript reports a node's error at the node's
    /// first token, after its trivia: ask at the token. Yes: reported there; no: the file's
    /// diagnostics came back and none is (a file TypeScript does not check reports none,
    /// under `// @ts-nocheck`, `noCheck` or JavaScript without `checkJs`, so it answers no;
    /// so does a diagnostic `// @ts-ignore` or `// @ts-expect-error` suppresses, which
    /// TypeScript does not report). Unknown: no type layer, no program holds the file, or the
    /// request failed. A file no config holds is answered from the inferred project TypeScript
    /// gives it (strict by default in TypeScript 7), where no `tsc` run of a config has a
    /// program: yes there means an editor reports it (fable-pr50 N1). Only the top-level code is read (not a chained message's), and only the
    /// semantic diagnostics: a parse error (`getSyntacticDiagnostics`, TS1xxx from the
    /// parser) or an options or global diagnostic (no file, no span) is never matched. Not a
    /// gate by itself; a rule picks the form by what it proved (FACTS2 T2): the non-gate
    /// `CheckCx::report_unless_rejected` (reports on no and unknown: a value form the rule
    /// proved accepted) or the gate `CheckCx::report_where_accepted` (reports only on no, and
    /// unasked in a file TypeScript does not check: any other form).
    Rejected(Codes),
    /// Whether TypeScript reports anything on the span (research T2): [`Ask::Rejected`] with
    /// no code filter, answered the same way (a semantic diagnostic of any code starting in the
    /// span, in any program holding the file; no only when every such program was asked).
    /// **Silence tier only**: a rule may drop a report on yes, never add one on no that it would
    /// not make without a type layer, unless it reports only on no
    /// ([`crate::CheckCx::report_where_unreported`], a gate form that never duplicates a
    /// TypeScript error whatever its code).
    Reported,
    /// Whether the file, with a suggestion's edits applied, type-checks as the original does
    /// (research 2.3, T1), asked by the context for a [`Suggestion::verified`] suggestion in a
    /// file TypeScript may check ([`Question::verify`]: the key hashes the edits, the span covers
    /// them). Yes (*clean*): in every program holding the file, the semantic diagnostics of the
    /// edited text are, as a multiset of (code, message, anchor), among the original's, where
    /// the anchor is a diagnostic's start outside the edits (the original's moved by the edits'
    /// lengths) or the edit it starts in. No (*breaks*): a program reports one the original
    /// lacks. Unknown: no type layer, a program not asked, a request failed, a `.tsrx` file, or
    /// the case that holds the suggestion does not report it under the other answers (the host
    /// does not pay for an overlay nobody sees). Only a **fix gate** ([`Gated`]): it never
    /// decides whether the case reports. It proves the fix type-checks under TypeScript 7 (the
    /// type layer), never that it behaves the same.
    ///
    /// [`Suggestion::verified`]: solid_kernel::Suggestion::verified
    Verify(u64),
    /// Whether TypeScript checks the file (the span is not read: ask at
    /// [`Question::checked`]): a TypeScript program of the workspace holds it and checks it.
    /// Yes: a project of a `tsconfig*`/`jsconfig*` (or any config whose `extends` chain sets
    /// `checkJs`, as `tsc -p` opens any) has the file among its source files, with an
    /// effective `checkJs` for JavaScript and no `noCheck`, and the file is its own (a root of
    /// a program with project references). No: every config of the workspace whose chain may
    /// set `checkJs` was opened, the search for them was complete and certain (the coverage
    /// fact's conditions, [`TypeScope`]), and none of their programs holds the file. Unknown
    /// otherwise: no type layer, a doubt anywhere (a config with errors, a program holding the
    /// file through a project reference or as an external library, `noCheck`, a file in a
    /// skipped cache or under `node_modules`). The file's own leading pragmas, as TypeScript
    /// reads them, count: a canonical `// @ts-check` is an effective `checkJs` for that file in
    /// the programs holding it (it is then never proven unchecked: an editor's inferred project
    /// checks it too), and a `// @ts-nocheck` or a spelling TypeScript versions read apart is
    /// unknown (#188). A rule reads [`TypeScope::of_file`] first, which decides a file with
    /// such a pragma without asking.
    Checked,
    /// Whether the symbol at the token (an identifier or a member's name) is declared only
    /// where TypeScript checks the declaration against what runs (research T3's declaration
    /// form, #171): the symbol, through its aliases (`import`, `export … from`, `import * as`),
    /// has declarations, and each is TypeScript's own standard library (`lib.*.d.ts`, the
    /// built-ins as the standard describes them) or in a file [`Ask::Checked`] answers yes for,
    /// that is not a declaration file and holds no `declare` (an ambient declaration: nothing
    /// runs what it states). No: a declaration in a declaration file (`.d.ts`, a package's
    /// types), or in a file proven unchecked (JavaScript no checking program holds: its JSDoc
    /// `@type` states what TypeScript never checked). Unknown otherwise: no type layer, no
    /// symbol (`any`, an index signature), a declaring file holding `declare`, a doubt about
    /// its programs. **Silence tier**: a rule asks it beside the
    /// question whose answer it reports on, so a type stated where nothing checks it grants
    /// nothing. It reads the declaration, not the producer: a binding declared in a checked
    /// file whose value came from elsewhere (a callback's parameter, a cast) answers yes.
    Declared,
    /// Whether the value at the token, a property key F4 cannot tell (R4b,
    /// `solid_semantic::intrinsics::TypedKey`), names no route, as TypeScript proves it: the
    /// file is checked ([`Ask::Checked`] yes) and TypeScript reports nothing anywhere in it
    /// ([`Ask::Unreported`] over the whole file), and the type at the token (a binding's
    /// declaration, whose type no control flow narrows) is not `any` or `unknown`, and it, or
    /// each member of its union, is `number`, `bigint`, `boolean`, `null`, `undefined`, a
    /// number, bigint or boolean literal (an enum's included), or a string literal (an enum's
    /// included) whose value [`inert_key_name`] accepts. Anything else is no: `string`, a
    /// template literal, `keyof` of a type with a string index, a type parameter (whatever its
    /// constraint), an intersection (a branded number), `symbol`, `void`, `never`, an object,
    /// an enum type that is not a union of literals. Unknown: no type at the token, a doubt
    /// about the file's programs, or a request failed. A **gate** ([`Ask::is_gate`]) of F4's
    /// grant (`Shared::told`): what only the told keys make a rule report is reported only
    /// where every one answers yes.
    KeyNames,
    /// [`Ask::KeyNames`] of a member (`type` in `m[seg.type]`, asked at its name) as declared
    /// (its symbol's type, never the type an `===` narrows the read to: a callback or a getter
    /// may change it after the test), whose declaration must also be checked
    /// ([`Ask::Declared`] yes: no package's declaration file states it).
    KeyNamesMember,
    /// [`Ask::KeyNamesMember`] of what a call returns: every call signature of the type at the
    /// token (a callee's name) has a return type [`Ask::KeyNames`] accepts. No signature: no.
    KeyNamesCalled,
    /// Whether the type at the token is `any`. Asked at a spread on a native element (`{...rest}`,
    /// the identifier or the member's name): TypeScript checks none of the element's attributes
    /// when a spread is `any`. A **gate** ([`Ask::is_gate`]): `unknown` (no type there) and any
    /// other type report nothing.
    Any,
    /// Whether TypeScript proves that the value at the token is never `0`, `-0`, `0n`, `""` or
    /// `NaN` (the falsy values a JSX child renders as text): the type at the token (an
    /// identifier, or a member's name) is decided by the checker, never by its name. No when
    /// `number`, `string` or `bigint` is assignable to it (`{}`, `Object`, `{ toFixed(): string
    /// }`, a numeric enum, a template literal), when it is `any` or `unknown`, or when a member
    /// of it is a literal `0`, `""`, `0n` or `NaN`, a primitive, an intersection, or anything
    /// but a boolean, `null`, `undefined`, `never`, a symbol, another literal or an
    /// object type; a type parameter (or another instantiable type) answers by its base
    /// constraint (none: no). Yes otherwise (`boolean`, `true | undefined`, `"a" | "b"`, `1n`, an
    /// object type no primitive is assignable to). Unknown: no type at the token, or a request
    /// failed. Read in the file's default project. Only a **fix gate** of a grant
    /// ([`crate::CheckCx::never_blank_renders`]: the T-gates, adviser rulings 2026-12-07 §4),
    /// never a report on its own.
    NeverBlank,
    /// [`Ask::NeverBlank`] of what a call returns: every call signature of the type at the token
    /// (a callee's identifier, `open` in `open()`) has a return type [`Ask::NeverBlank`] answers
    /// yes for. No signature: no.
    NeverBlankCalled,
    /// [`Ask::NeverBlank`] of a property as its object's type declares it, never as narrowed
    /// where it is read: the span runs from a parameter's binding identifier (the type of the
    /// parameter's declaration, which no control flow narrows) to the end of the property's name
    /// (`open` in `props.open`, an identifier with no escape), and the question is of that
    /// property of the parameter's type (`getTypeOfPropertyOfType`; none: no). A component's
    /// props are read again whenever they change, so a narrowing that holds where the read is
    /// written (`if (props.open === 0) return null;`) says nothing of the later reads.
    NeverBlankMember,
    /// Whether every item of the array a property holds is a primitive, as the property's
    /// object type declares it (rule: prefer-for, #232 (b)): asked as [`Ask::NeverBlankMember`]
    /// is (the span runs from a parameter's binding identifier, whose declaration's type no
    /// control flow narrows, to the end of the property's name), of that property of the
    /// parameter's type (`getTypeOfPropertyOfType`; none: no). Yes when that type is not `any`
    /// or `unknown` and it, or each member of its union, is an array type (`Array<T>` or
    /// `ReadonlyArray<T>`, `isArrayType`; not a tuple, `null` or `undefined`) whose element type
    /// is not `any` or `unknown` and is, or is a union only of, `string`, `number`, `bigint`,
    /// `boolean`, `null`, `undefined`, or a string, number, bigint or boolean literal. No for
    /// anything else: a type parameter (whatever its constraint), an intersection (a branded
    /// `string & { … }`), an enum or an enum's literal, `symbol`, `void`, `never`, a template
    /// literal, `object`, `{}`, `String`. Unknown: no type at the token, or a request failed.
    /// Only a **fix gate** of a grant ([`crate::CheckCx::primitive_items_grant`]).
    PrimitiveItemsMember,
    /// The negation of [`Ask::Reported`], answered from the same diagnostics: yes when the file's
    /// diagnostics came back from every program that can hold it and none starts in the span; no
    /// when one does; unknown otherwise. For a fix gate, which offers on yes only (T2 of the
    /// T-gates: no error where a grant reads). A suppressed error (`// @ts-ignore`,
    /// `// @ts-expect-error`) is not reported, so it answers yes there: a grant scans the
    /// comments itself.
    Unreported,
    // imports:begin
    /// Whether the import of a name (an [`ImportedToken`]: `import { X } from M`, asked at
    /// `X`) is proven not to link when the module runs: no file M can load for the importer,
    /// from any installed copy and under any `exports` condition set, exports the name, and the
    /// importer runs as written (JavaScript no TypeScript program can emit). The project host
    /// answers it from its resolver's runtime link fact
    /// (`solid_project::Resolver::runtime_export`, read from the installed packages' own
    /// modules), never the type layer (it answers unknown); no, when every such file exports
    /// the name; unknown otherwise. A **gate** (rule: imports).
    MissingExport,
    /// Whether `import { X }` from the module named, written in the same file, is proven to
    /// link (as [`Ask::MissingExport`] is answered: every file it can load exports the name as
    /// a value). The rule names the module ([`SolidModule`]: the one it moves the import to);
    /// the host derives nothing (rule: imports, for its fix).
    ExportedBy(SolidModule),
    // imports:end
    // removed-api:begin
    /// Whether the module an import names (the [`ImportedToken`] at the module's string
    /// literal, whose `imported` is empty) is proven to load nowhere when the importer runs:
    /// every installed copy of the package has an `exports` field that names no such subpath
    /// and no pattern that could (Node's `ERR_PACKAGE_PATH_NOT_EXPORTED`, a bundler's resolve
    /// error), and the importer runs as written, as [`Ask::MissingExport`] requires. The
    /// project host answers it from its resolver's runtime module fact
    /// (`solid_project::Resolver::runtime_module`), never the type layer; unknown otherwise.
    /// A **gate** (rule: removed-api).
    MissingModule,
    /// Whether `import { R }` from the module the token's import names, written in the same
    /// file, is proven to link, where `R` is the Solid 2 name [`Rename`] gives (as
    /// [`Ask::ExportedBy`] is answered). The rule names the name; the host derives nothing
    /// (rule: removed-api, for its rename fix).
    Renamed(Rename),
    // removed-api:end
    /// Whether the build named loads the module (the span is not read: ask at
    /// [`Question::loaded`]): some entry of that build reaches it through imports every
    /// bundler resolves alike, whose bindings the module that imports them uses (so no
    /// TypeScript elision or tree-shaking drops them). For [`Build::Server`], also that this
    /// server build renders on the server (its entry calls `@solidjs/web`'s `renderToString` or
    /// `renderToStream`). The project host answers it from its module graph (`solid_project`'s
    /// build fact, from a Vite app's entries: its `index.html`'s module scripts, the SSR entries
    /// its config names), never the type layer (it answers unknown): yes
    /// when proven; unknown otherwise. Asked only where the host's own build is unknown for
    /// want of that graph ([`solid_semantic::host::Host::asks_loaded`]). A **gate**.
    Loaded(Build),
    /// Whether a server build renders, for each request, the function the module exports at
    /// the span (the function's node, as `solid_semantic::calls::FnInfo::span` spells it): an
    /// SSR entry a [`Ask::Loaded`] yes reads exports a function whose own body calls
    /// `renderToString` or `renderToStream` (the server calls it per request: the premise),
    /// and the tree its render callback returns renders the function's tag, or that of an
    /// exported function that renders it the same way, through imports the build keeps (each
    /// tag one a run evaluates: not a branch, not a component's children). A top-level render
    /// call runs once per process: no request renders through it. The project host answers it
    /// from its module graph (`solid_project`'s build fact, `Builds::rendered`): yes when
    /// proven, unknown otherwise. Asked where [`Ask::Loaded`] would be. A **gate**.
    Rendered,
    /// Whether every render site of the exported component whose function spans the question's
    /// span (as `solid_semantic::calls::FnInfo::span` spells it) in another module of the
    /// project passes, at the prop whose key hashes to the value held ([`Ask::props_key`]: the
    /// key's xxh3-128), a value that never changes for the instance: absent, a constant the
    /// site's syntax shows, or one the compiler writes as a plain data property (PR2 X1). The
    /// project host answers it (`solid_project`'s foreign-props fact): yes only when the world
    /// is closed (every way a module could reach the component is one the host reads, its
    /// importers' tags the only ones) and every importer's every use of the binding is such a
    /// tag; unknown otherwise, never the type layer. Asked by a rule that would report on the
    /// props premise, for a component this module renders alone but for its export
    /// (`solid_semantic::prop_constancy::PropConstancy::foreign`): yes drops the report.
    PropsConstant(u128),
    /// [`Ask::PropsConstant`]'s companion for a method of the props called on them
    /// (`props.key(…)` hands the props object on as `this`): whether every such importer's
    /// tag passes, at the key hashed, nothing a call could hand `this` to (absent, a
    /// primitive, an arrow, a function naming no `this`, `super` or `arguments`, or the
    /// importer's binding of one of those). The project host's, as `PropsConstant`.
    PropsThisFree(u128),
}

/// A key hash as [`Ask::as_str`] spells it: 32 lowercase hexadecimal digits.
fn props_key_of(key: &str) -> Option<u128> {
    (key.len() == 32
        && key
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')))
    .then(|| u128::from_str_radix(key, 16).ok())
    .flatten()
}

impl Ask {
    /// [`Ask::PropsConstant`]'s key hash: xxh3-128 of the key's UTF-8 bytes.
    pub fn props_key(key: &str) -> u128 {
        xxhash_rust::xxh3::xxh3_128(key.as_bytes())
    }

    /// A stable spelling, for caches and logs: `rejected:2304,2683` for [`Ask::Rejected`].
    pub fn as_str(self) -> std::borrow::Cow<'static, str> {
        std::borrow::Cow::Borrowed(match self {
            Ask::Accessor => "accessor",
            Ask::ArrayMap => "array-map",
            Ask::AcceptsFunction => "accepts-function",
            Ask::Any => "any",
            Ask::Checked => "checked",
            Ask::Declared => "declared",
            // imports:begin
            Ask::MissingExport => "missing-export",
            Ask::ExportedBy(SolidModule::Solid) => "exported-by:solid-js",
            Ask::ExportedBy(SolidModule::Web) => "exported-by:@solidjs/web",
            // imports:end
            // removed-api:begin
            Ask::MissingModule => "missing-module",
            Ask::Renamed(Rename::IsEqual) => "renamed:isEqual",
            // removed-api:end
            Ask::Loaded(Build::Client) => "loaded:client",
            Ask::Loaded(Build::Server) => "loaded:server",
            Ask::Rendered => "rendered",
            Ask::PropsConstant(key) => {
                return std::borrow::Cow::Owned(format!("props-constant:{key:032x}"));
            }
            Ask::PropsThisFree(key) => {
                return std::borrow::Cow::Owned(format!("props-this-free:{key:032x}"));
            }
            Ask::Reported => "reported",
            Ask::NeverBlank => "never-blank",
            Ask::NeverBlankCalled => "never-blank-called",
            Ask::NeverBlankMember => "never-blank-member",
            Ask::PrimitiveItemsMember => "primitive-items-member",
            Ask::Unreported => "unreported",
            Ask::KeyNames => "key-names",
            Ask::KeyNamesMember => "key-names-member",
            Ask::KeyNamesCalled => "key-names-called",
            Ask::Verify(key) => return std::borrow::Cow::Owned(format!("verify:{key:016x}")),
            Ask::Rejected(codes) => {
                let codes: Vec<String> = codes.iter().map(|code| code.to_string()).collect();
                return std::borrow::Cow::Owned(format!("rejected:{}", codes.join(",")));
            }
        })
    }

    /// [`Ask::Rejected`] with `codes` (see [`Codes::new`]).
    pub fn rejected(codes: &[u32]) -> Option<Ask> {
        Codes::new(codes).map(Ask::Rejected)
    }

    /// The codes an [`Ask::Rejected`] asks about; `None` for another question.
    pub fn rejected_codes(self) -> Option<Codes> {
        match self {
            Ask::Rejected(codes) => Some(codes),
            _ => None,
        }
    }

    /// Whether the question gates its case ([`Pending`]): unless it answers yes, the case
    /// reports nothing, whatever its other answers.
    pub fn is_gate(self) -> bool {
        matches!(
            self,
            Ask::AcceptsFunction
                | Ask::Any
                | Ask::MissingExport
                | Ask::MissingModule
                | Ask::Loaded(_)
                | Ask::Rendered
                | Ask::KeyNames
                | Ask::KeyNamesMember
                | Ask::KeyNamesCalled
        )
    }

    /// Whether the question is one of F4's told keys ([`Ask::KeyNames`] and its forms): the
    /// type layer answers it from the file's programs and diagnostics and the declaring
    /// file's text too ([`Ask::Checked`], [`Ask::Unreported`], [`Ask::Declared`]).
    pub fn is_key_names(self) -> bool {
        matches!(
            self,
            Ask::KeyNames | Ask::KeyNamesMember | Ask::KeyNamesCalled
        )
    }

    /// Whether TypeScript's semantic diagnostics of the file answer the question
    /// ([`Ask::Rejected`], [`Ask::Reported`], [`Ask::Unreported`], [`Ask::Verify`]): read in
    /// every program holding the file.
    pub fn reads_diagnostics(self) -> bool {
        matches!(
            self,
            Ask::Rejected(_) | Ask::Reported | Ask::Unreported | Ask::Verify(_)
        )
    }

    /// Whether the project's build fact answers the question ([`Ask::Loaded`],
    /// [`Ask::Rendered`]), never the type layer.
    pub fn reads_builds(self) -> bool {
        matches!(
            self,
            Ask::Loaded(_) | Ask::Rendered | Ask::PropsConstant(_) | Ask::PropsThisFree(_)
        )
    }

    pub fn parse(name: &str) -> Option<Ask> {
        match name {
            "accessor" => Some(Ask::Accessor),
            "array-map" => Some(Ask::ArrayMap),
            "accepts-function" => Some(Ask::AcceptsFunction),
            "any" => Some(Ask::Any),
            "checked" => Some(Ask::Checked),
            "declared" => Some(Ask::Declared),
            // imports:begin
            "missing-export" => Some(Ask::MissingExport),
            "exported-by:solid-js" => Some(Ask::ExportedBy(SolidModule::Solid)),
            "exported-by:@solidjs/web" => Some(Ask::ExportedBy(SolidModule::Web)),
            // imports:end
            // removed-api:begin
            "missing-module" => Some(Ask::MissingModule),
            "renamed:isEqual" => Some(Ask::Renamed(Rename::IsEqual)),
            // removed-api:end
            "loaded:client" => Some(Ask::Loaded(Build::Client)),
            "loaded:server" => Some(Ask::Loaded(Build::Server)),
            "rendered" => Some(Ask::Rendered),
            "reported" => Some(Ask::Reported),
            "never-blank" => Some(Ask::NeverBlank),
            "never-blank-called" => Some(Ask::NeverBlankCalled),
            "never-blank-member" => Some(Ask::NeverBlankMember),
            "primitive-items-member" => Some(Ask::PrimitiveItemsMember),
            "unreported" => Some(Ask::Unreported),
            "key-names" => Some(Ask::KeyNames),
            "key-names-member" => Some(Ask::KeyNamesMember),
            "key-names-called" => Some(Ask::KeyNamesCalled),
            _ if name.starts_with("props-constant:") => {
                props_key_of(&name["props-constant:".len()..]).map(Ask::PropsConstant)
            }
            _ if name.starts_with("props-this-free:") => {
                props_key_of(&name["props-this-free:".len()..]).map(Ask::PropsThisFree)
            }
            _ if name.starts_with("verify:") => {
                let key = &name["verify:".len()..];
                (key.len() == 16
                    && key
                        .bytes()
                        .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')))
                .then(|| u64::from_str_radix(key, 16).ok().map(Ask::Verify))
                .flatten()
            }
            _ => {
                let codes = name.strip_prefix("rejected:")?;
                let codes: Vec<u32> = codes
                    .split(',')
                    .map(|code| code.parse().ok().filter(|_| !code.starts_with(['+', '0'])))
                    .collect::<Option<_>>()?;
                let ask = Ask::rejected(&codes)?;
                // One spelling per question: sorted, no duplicates.
                (ask.as_str() == name).then_some(ask)
            }
        }
    }
}

// imports:begin
/// One of Solid 2's two modules a component imports from ([`Ask::ExportedBy`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SolidModule {
    /// `solid-js`.
    Solid,
    /// `@solidjs/web`.
    Web,
}

impl SolidModule {
    pub fn as_str(self) -> &'static str {
        match self {
            SolidModule::Solid => "solid-js",
            SolidModule::Web => "@solidjs/web",
        }
    }

    /// The module written `source`, when it is one of the two.
    pub fn of(source: &str) -> Option<SolidModule> {
        match source {
            "solid-js" => Some(SolidModule::Solid),
            "@solidjs/web" => Some(SolidModule::Web),
            _ => None,
        }
    }
}
// imports:end

// removed-api:begin
/// A Solid 2 export a Solid 1.x name was renamed to, with the same behaviour
/// ([`Ask::Renamed`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Rename {
    /// `isEqual`, 1.x's `equalFn` (`a === b`).
    IsEqual,
}

impl Rename {
    /// The Solid 2 name.
    pub fn as_str(self) -> &'static str {
        match self {
            Rename::IsEqual => "isEqual",
        }
    }
}
// removed-api:end

/// The diagnostic codes an [`Ask::Rejected`] asks about: one to [`Codes::MAX`] of them, sorted,
/// without duplicates (so a question has one spelling and one hash).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Codes {
    len: u8,
    codes: [u32; Codes::MAX],
}

impl Codes {
    /// The most codes one question asks about.
    pub const MAX: usize = 8;

    /// The set of `codes`; `None` when it is empty, holds more than [`Codes::MAX`] distinct
    /// codes, or a 0.
    pub fn new(codes: &[u32]) -> Option<Codes> {
        let mut sorted = codes.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        if sorted.is_empty() || sorted.len() > Codes::MAX || sorted[0] == 0 {
            return None;
        }
        let mut out = Codes {
            len: sorted.len() as u8,
            codes: [0; Codes::MAX],
        };
        out.codes[..sorted.len()].copy_from_slice(&sorted);
        Some(out)
    }

    /// The codes, sorted.
    pub fn as_slice(&self) -> &[u32] {
        &self.codes[..usize::from(self.len)]
    }

    pub fn iter(&self) -> impl Iterator<Item = u32> + '_ {
        self.as_slice().iter().copied()
    }

    pub fn contains(&self, code: u32) -> bool {
        self.as_slice().binary_search(&code).is_ok()
    }
}

/// One question: what to ask about the token at `span` (byte offsets of the checked source).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Question {
    pub ask: Ask,
    pub span: Span,
}

impl Question {
    pub fn new(ask: Ask, span: Span) -> Self {
        Self { ask, span }
    }

    /// [`Ask::Checked`]: one question per file, whose span is not read (at the file's start).
    pub fn checked() -> Self {
        Self::new(Ask::Checked, Span::new(0, 0))
    }

    /// [`Ask::Loaded`] for `build`: one question per file and build, whose span is not read.
    pub fn loaded(build: Build) -> Self {
        Self::new(Ask::Loaded(build), Span::new(0, 0))
    }

    /// [`Ask::Rendered`] for the exported function whose node spans `function`.
    pub fn rendered(function: Span) -> Self {
        Self::new(Ask::Rendered, function)
    }

    /// [`Ask::Rejected`] for `codes` at `span`; `None` when `codes` is no [`Codes`] set.
    pub fn rejected(codes: &[u32], span: Span) -> Option<Self> {
        Some(Self::new(Ask::rejected(codes)?, span))
    }

    /// [`Ask::Verify`] for `suggestion`'s edits: the key hashes each edit's span and
    /// replacement, the span covers them (from the first edit's start to the last one's end).
    /// `None` for a suggestion with no edit.
    pub fn verify(suggestion: &Suggestion) -> Option<Self> {
        let first = suggestion.edits.first()?;
        let last = suggestion.edits.last()?;
        let mut hasher = xxhash_rust::xxh3::Xxh3::new();
        for edit in &suggestion.edits {
            hasher.update(&edit.span.start.to_le_bytes());
            hasher.update(&edit.span.end.to_le_bytes());
            hasher.update(&(edit.replacement.len() as u64).to_le_bytes());
            hasher.update(edit.replacement.as_bytes());
        }
        Some(Self::new(
            Ask::Verify(hasher.digest()),
            Span::new(first.span.start, last.span.end.max(first.span.start)),
        ))
    }
}

/// The type layer's answer to a [`Question`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Answer {
    /// Proven.
    Yes,
    /// Typed, and not what was asked (including `any` or an unresolved type: not proven).
    No,
    /// Not typed: no type layer, it failed, or the file is in no program it could build.
    #[default]
    Unknown,
}

impl Answer {
    pub fn as_char(self) -> char {
        match self {
            Answer::Yes => 'y',
            Answer::No => 'n',
            Answer::Unknown => '?',
        }
    }

    pub fn from_char(c: char) -> Option<Answer> {
        match c {
            'y' => Some(Answer::Yes),
            'n' => Some(Answer::No),
            '?' => Some(Answer::Unknown),
            _ => None,
        }
    }
}

/// A case a check reported pending type answers: the diagnostics for each outcome of its
/// questions taken together. `yes` when every answer is [`Answer::Yes`], `no` when any is
/// [`Answer::No`], `unknown` otherwise (some unknown, none no). `unknown` is the rule's
/// fast-facts result, what it reports with no type layer. A gate question ([`Ask::is_gate`])
/// stands apart: unless every gate answers yes the case reports nothing (so its fast-facts
/// result is nothing), and the outcome is that of the other questions (`yes` when there are
/// none). An outcome usually holds one diagnostic or none; several diagnostics that hang on
/// the same questions share one case ([`CheckCx::ask_shared`]), so the questions are asked,
/// stored and settled once, not once per diagnostic.
///
/// **Fix gates** (research T4): a suggestion of the case's diagnostics may have questions of
/// its own ([`Gated`]), apart from the case's: it is offered only when each of them answers
/// yes, whatever the case's outcome, and withheld otherwise (with no type layer, too). The
/// diagnostic keeps its own outcome. [`Ask::Verify`] is one ([`CheckCx`] adds it for a
/// [`Suggestion::verified`] suggestion); a rule can gate a suggestion on any question.
/// `questions` lists every question the case asks, its own first ([`Pending::own`]) then those
/// only its fixes ask, so a host asks them all as one list.
///
/// [`CheckCx::ask_shared`]: crate::CheckCx::ask_shared
/// [`CheckCx`]: crate::CheckCx
/// [`Suggestion::verified`]: solid_kernel::Suggestion::verified
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    /// Every question asked: the case's own ([`Pending::own`]), then the fixes' others.
    pub questions: Vec<Question>,
    pub yes: Vec<Diagnostic>,
    pub no: Vec<Diagnostic>,
    pub unknown: Vec<Diagnostic>,
    /// The suggestions gated on questions of their own (at most [`Pending::MAX_GATED`]).
    pub fixes: Vec<Gated>,
    /// How many of `questions` are the case's own.
    own: usize,
    /// Each outcome's diagnostics without the suggestions a set of fix gates withholds, made
    /// on first use (after a host's filters of the outcomes), so [`Pending::resolve`] lends
    /// them as it lends an outcome.
    withheld: Withheld,
}

/// A suggestion offered only where every one of `questions` answers yes ([`Pending`]'s fix
/// gates).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gated {
    /// The suggestion, as the case's diagnostics hold it.
    pub suggestion: Suggestion,
    pub questions: Vec<Question>,
}

/// [`Pending`]'s variants of its outcomes, by outcome and set of withheld fixes (`3 *
/// 2^fixes` slots, none without fixes: an empty slice, no allocation). Invisible to the case's
/// value: a clone starts empty, and any two compare equal. Behind the box, so the case stays
/// `Freeze`: with a cell inline, std's stable sort sorts a host's cases by its insertion-sort
/// fallback instead of its general small sort (the scaling gate's counters saw it on every
/// check).
#[derive(Default)]
struct Withheld(Box<[OnceLock<Vec<Diagnostic>>]>);

impl Withheld {
    fn new(fixes: usize) -> Self {
        if fixes == 0 {
            return Withheld::default();
        }
        Withheld((0..3usize << fixes).map(|_| OnceLock::new()).collect())
    }
}

impl Clone for Withheld {
    fn clone(&self) -> Self {
        // `3 << fixes` slots: the fixes are the length's trailing zeros (none: no slot).
        match self.0.len() {
            0 => Withheld::default(),
            slots => Withheld::new(slots.trailing_zeros() as usize),
        }
    }
}

impl PartialEq for Withheld {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for Withheld {}

impl std::fmt::Debug for Withheld {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Withheld")
    }
}

impl Pending {
    /// The most suggestions of one case gated on questions of their own: a further one is
    /// withheld outright ([`Pending::gate`]), so each outcome has at most `2^MAX_GATED`
    /// variants.
    pub const MAX_GATED: usize = 6;

    /// A case asking `questions`, reporting `yes`, `no` or `unknown` by their answers.
    pub fn new(
        questions: Vec<Question>,
        yes: Vec<Diagnostic>,
        no: Vec<Diagnostic>,
        unknown: Vec<Diagnostic>,
    ) -> Self {
        Self {
            own: questions.len(),
            questions,
            yes,
            no,
            unknown,
            fixes: Vec::new(),
            withheld: Withheld::default(),
        }
    }

    /// The case's own questions: those that decide what it reports.
    pub fn own(&self) -> &[Question] {
        &self.questions[..self.own]
    }

    /// Gates `suggestion` (as the case's diagnostics hold it) on `questions`: offered only when
    /// each answers yes. Past [`Pending::MAX_GATED`] gates, or with no question, it is withheld
    /// outright.
    pub fn gate(&mut self, suggestion: Suggestion, questions: Vec<Question>) {
        if questions.is_empty() || self.fixes.len() == Self::MAX_GATED {
            self.withheld = Withheld::new(self.fixes.len());
            for diagnostic in self
                .yes
                .iter_mut()
                .chain(&mut self.no)
                .chain(&mut self.unknown)
            {
                diagnostic.suggestions.retain(|held| *held != suggestion);
            }
            return;
        }
        for question in &questions {
            if !self.questions.contains(question) {
                self.questions.push(*question);
            }
        }
        self.fixes.push(Gated {
            suggestion,
            questions,
        });
        self.withheld = Withheld::new(self.fixes.len());
    }

    /// The outcome of the questions under `answer`.
    pub fn outcome(&self, mut answer: impl FnMut(&Question) -> Answer) -> Answer {
        let mut all_yes = true;
        for question in self.own().iter().filter(|question| !question.ask.is_gate()) {
            match answer(question) {
                Answer::No => return Answer::No,
                Answer::Unknown => all_yes = false,
                Answer::Yes => {}
            }
        }
        if all_yes && self.own != 0 {
            Answer::Yes
        } else {
            Answer::Unknown
        }
    }

    /// What the case reports under `answer`, its fixes' gates aside: the index of the outcome
    /// (`yes`, `no`, `unknown`), `None` when a gate holds it back.
    fn case(&self, answer: &mut impl FnMut(&Question) -> Answer) -> Option<usize> {
        let gated = self
            .own()
            .iter()
            .filter(|question| question.ask.is_gate())
            .any(|question| answer(question) != Answer::Yes);
        if gated {
            return None;
        }
        Some(match self.outcome(&mut *answer) {
            Answer::Yes => 0,
            Answer::No => 1,
            Answer::Unknown => 2,
        })
    }

    fn list(&self, outcome: usize) -> &[Diagnostic] {
        match outcome {
            0 => &self.yes,
            1 => &self.no,
            _ => &self.unknown,
        }
    }

    /// The diagnostics to report under `answer` (see [`Pending`]): the outcome's, without the
    /// suggestions whose fix gate a question does not answer yes.
    pub fn resolve(&self, mut answer: impl FnMut(&Question) -> Answer) -> &[Diagnostic] {
        let Some(outcome) = self.case(&mut answer) else {
            return &[];
        };
        let list = self.list(outcome);
        if self.fixes.is_empty() || list.is_empty() {
            return list;
        }
        let mut mask = 0usize;
        for (index, gate) in self.fixes.iter().enumerate() {
            if gate
                .questions
                .iter()
                .any(|question| answer(question) != Answer::Yes)
            {
                mask |= 1 << index;
            }
        }
        if mask == 0 {
            return list;
        }
        let variants = 1usize << self.fixes.len();
        self.withheld.0[outcome * variants + mask].get_or_init(|| {
            let withheld: Vec<&Suggestion> = self
                .fixes
                .iter()
                .enumerate()
                .filter(|(index, _)| mask & (1 << index) != 0)
                .map(|(_, gate)| &gate.suggestion)
                .collect();
            list.iter()
                .map(|diagnostic| {
                    let mut diagnostic = diagnostic.clone();
                    diagnostic
                        .suggestions
                        .retain(|suggestion| !withheld.contains(&suggestion));
                    diagnostic
                })
                .collect()
        })
    }

    /// Whether the case, under `answer` for its own questions, reports a diagnostic holding a
    /// suggestion gated on `fix`: only then is `fix` worth asking (a host answers an
    /// [`Ask::Verify`] it is not, unknown, without building the edited text).
    pub fn offers(&self, fix: &Question, mut answer: impl FnMut(&Question) -> Answer) -> bool {
        let gated: Vec<&Suggestion> = self
            .fixes
            .iter()
            .filter(|gate| gate.questions.contains(fix))
            .map(|gate| &gate.suggestion)
            .collect();
        if gated.is_empty() {
            return false;
        }
        self.case(&mut answer).is_some_and(|outcome| {
            self.list(outcome).iter().any(|diagnostic| {
                diagnostic
                    .suggestions
                    .iter()
                    .any(|suggestion| gated.contains(&suggestion))
            })
        })
    }

    /// The fast-facts result: every answer unknown.
    pub fn unknown(&self) -> &[Diagnostic] {
        // Nothing to report whatever the questions: none read.
        if self.unknown.is_empty() {
            return &[];
        }
        self.resolve(|_| Answer::Unknown)
    }

    /// Whether no outcome reports anything.
    pub fn is_empty(&self) -> bool {
        self.yes.is_empty() && self.no.is_empty() && self.unknown.is_empty()
    }

    /// The case under the answers `known` gives where it knows one (the facts', the module
    /// summaries'), before any type layer: [`Settled::Decided`] with what it reports when they
    /// settle it, [`Settled::Open`] with the case holding only the questions left to ask
    /// otherwise. Resolving the open case with any answers to those gives what resolving
    /// `self` with the known answers and the same others gives. A fix gate is settled alike:
    /// its suggestion withheld once a question is known not to answer yes, offered outright
    /// once every one is known to, and open with its unknown questions otherwise.
    pub fn settle(&self, mut known: impl FnMut(&Question) -> Option<Answer>) -> Settled {
        // The fix gates first: what they withhold leaves every outcome.
        let mut withheld: Vec<&Suggestion> = Vec::new();
        let mut open: Vec<Gated> = Vec::new();
        for gate in &self.fixes {
            let mut left = Vec::new();
            let mut refused = false;
            for question in &gate.questions {
                match known(question) {
                    Some(Answer::Yes) => {}
                    Some(_) => refused = true,
                    None => left.push(*question),
                }
            }
            if refused {
                withheld.push(&gate.suggestion);
            } else if !left.is_empty() {
                open.push(Gated {
                    suggestion: gate.suggestion.clone(),
                    questions: left,
                });
            }
        }
        let strip = |list: &[Diagnostic]| -> Vec<Diagnostic> {
            list.iter()
                .map(|diagnostic| {
                    let mut diagnostic = diagnostic.clone();
                    diagnostic
                        .suggestions
                        .retain(|suggestion| !withheld.contains(&suggestion));
                    diagnostic
                })
                .collect()
        };
        let case = Pending::new(
            self.own().to_vec(),
            strip(&self.yes),
            strip(&self.no),
            strip(&self.unknown),
        );
        let settled = case.settle_own(known);
        if open.is_empty() {
            return settled;
        }
        let mut case = match settled {
            Settled::Open(case) => case,
            Settled::Decided(reported) => {
                let offers = reported.iter().any(|diagnostic| {
                    diagnostic
                        .suggestions
                        .iter()
                        .any(|suggestion| open.iter().any(|gate| gate.suggestion == *suggestion))
                });
                if !offers {
                    return Settled::Decided(reported);
                }
                // No question of its own: it reports `unknown` (and every outcome holds the
                // same, whatever reads it).
                Pending::new(Vec::new(), reported.clone(), reported.clone(), reported)
            }
        };
        for gate in open {
            case.gate(gate.suggestion, gate.questions);
        }
        Settled::Open(case)
    }

    /// [`Pending::settle`] for a case with no fix gate.
    fn settle_own(&self, mut known: impl FnMut(&Question) -> Option<Answer>) -> Settled {
        debug_assert!(self.fixes.is_empty());
        let answers: Vec<Option<Answer>> = self.questions.iter().map(&mut known).collect();
        if answers.iter().all(Option::is_some) {
            return Settled::Decided(
                self.resolve(|question| known(question).unwrap_or_default())
                    .to_vec(),
            );
        }
        let questions = self.questions.iter().zip(&answers);
        // A gate known to answer anything but yes: nothing, whatever the rest.
        if questions.clone().any(|(question, answer)| {
            question.ask.is_gate() && answer.is_some_and(|a| a != Answer::Yes)
        }) {
            return Settled::Decided(Vec::new());
        }
        let disproven = questions
            .clone()
            .any(|(question, answer)| !question.ask.is_gate() && *answer == Some(Answer::No));
        if disproven {
            if self.no.is_empty() {
                return Settled::Decided(Vec::new());
            }
            // The outcome is `no`: only the unknown gates are left to decide whether it shows.
            let gates: Vec<Question> = questions
                .filter(|(question, answer)| question.ask.is_gate() && answer.is_none())
                .map(|(question, _)| *question)
                .collect();
            if gates.is_empty() {
                return Settled::Decided(self.no.clone());
            }
            return Settled::Open(Pending::new(gates, self.no.clone(), Vec::new(), Vec::new()));
        }
        // Known answers are yes or unknown here; a known unknown keeps the outcome from being
        // yes: what the rest answer yes then reports what unknown does.
        let unproven = questions
            .clone()
            .any(|(question, answer)| !question.ask.is_gate() && *answer == Some(Answer::Unknown));
        Settled::Open(Pending::new(
            questions
                .filter(|(_, answer)| answer.is_none())
                .map(|(question, _)| *question)
                .collect(),
            if unproven {
                self.unknown.clone()
            } else {
                self.yes.clone()
            },
            self.no.clone(),
            self.unknown.clone(),
        ))
    }

    /// Where the case is reported, for ordering: the first diagnostic of its first outcome
    /// that reports one.
    pub fn span(&self) -> Span {
        self.yes
            .iter()
            .chain(&self.unknown)
            .chain(&self.no)
            .next()
            .map_or_else(|| self.questions[0].span, |diagnostic| diagnostic.span)
    }
}

/// A question's token that names an import: the callee of `useThing()` imported from
/// `./thing` (`specifier` as written, `imported` the name taken there; a namespace's member by
/// its name). The project host decides an [`Ask::Accessor`] there from the module summaries
/// first (ARCHITECTURE.md D8: a function or value of its own type is no accessor), and asks the
/// type layer only what they cannot settle.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ImportedToken {
    pub token: Span,
    pub specifier: String,
    /// Empty for a token that names the module alone ([`Ask::MissingModule`], at its string
    /// literal).
    pub imported: String,
}

/// What [`Pending::settle`] leaves of a case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Settled {
    /// The known answers decide it: what it reports.
    Decided(Vec<Diagnostic>),
    /// Still open: the case with only the questions left to ask.
    Open(Pending),
}

/// `pending` resolved with no type layer, merged into `diagnostics` in source order.
pub fn resolve_unknown(diagnostics: &mut Vec<Diagnostic>, pending: &[Pending]) {
    diagnostics.extend(pending.iter().flat_map(|case| case.unknown()).cloned());
    diagnostics.sort_by_key(|diagnostic| (diagnostic.span.start, diagnostic.span.end));
}

/// Whether a string a type tells as a property key names no route F4 reads ([`Ask::KeyNames`]).
pub use solid_semantic::intrinsics::inert_key_name;

/// Whether TypeScript checks the file (D12: a rule reports only what TypeScript accepts): the
/// shared fact, three-valued ([`solid_semantic::host`]). A rule treats
/// [`TypeScope::Unknown`] as [`TypeScope::Checked`] ([`TypeScope::may_be_checked`]).
pub use solid_semantic::host::TypeScope;

#[cfg(test)]
mod tests {
    use super::{Ask, Codes};

    /// Every question's spelling reads back as the question (caches store it).
    #[test]
    fn spellings_round_trip() {
        for ask in [
            Ask::Accessor,
            Ask::ArrayMap,
            Ask::AcceptsFunction,
            Ask::Any,
            Ask::Checked,
            Ask::Declared,
            Ask::MissingExport,
            Ask::ExportedBy(super::SolidModule::Solid),
            Ask::ExportedBy(super::SolidModule::Web),
            Ask::MissingModule,
            Ask::Renamed(super::Rename::IsEqual),
            Ask::Reported,
            Ask::NeverBlank,
            Ask::NeverBlankCalled,
            Ask::NeverBlankMember,
            Ask::PrimitiveItemsMember,
            Ask::Unreported,
            Ask::KeyNames,
            Ask::KeyNamesMember,
            Ask::KeyNamesCalled,
            Ask::Verify(0),
            Ask::Verify(0x0123_4567_89ab_cdef),
            Ask::Verify(u64::MAX),
            Ask::rejected(&[2683]).unwrap(),
            Ask::rejected(&[7005, 2454, 2454, 18048]).unwrap(),
            Ask::rejected(&[1, 2, 3, 4, 5, 6, 7, 80_001]).unwrap(),
        ] {
            assert_eq!(Ask::parse(&ask.as_str()), Some(ask), "{ask:?}");
        }
        assert_eq!(
            Ask::rejected(&[7005, 2454]).unwrap().as_str(),
            "rejected:2454,7005"
        );
        // One spelling per question, and only sets that are one.
        for spelling in [
            "rejected:",
            "rejected:7005,2454",
            "rejected:2454,2454",
            "rejected:02454",
            "rejected:+2454",
            "rejected:0",
            "rejected:1,2,3,4,5,6,7,8,9",
            "rejected:2454,",
            "rejected 2454",
            "this-accepted",
            "verify:",
            "verify:0",
            "verify:0123456789ABCDEF",
            "verify:+123456789abcdef",
            "verify:00123456789abcdef",
        ] {
            assert_eq!(Ask::parse(spelling), None, "{spelling}");
        }
        assert_eq!(Ask::rejected(&[]), None);
        assert_eq!(Ask::rejected(&[1, 2, 3, 4, 5, 6, 7, 8, 9]), None);
        assert_eq!(
            Ask::rejected(&[1, 1, 2, 3, 4, 5, 6, 7, 8]).map(|ask| ask.as_str().into_owned()),
            Some("rejected:1,2,3,4,5,6,7,8".to_owned())
        );
        let codes = Codes::new(&[7005, 2454]).unwrap();
        assert!(codes.contains(2454) && codes.contains(7005) && !codes.contains(2683));
    }
}

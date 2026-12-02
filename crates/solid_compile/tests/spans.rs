//! Nothing in the JSX transform finds a node by its span or decides by span order: a module
//! whose every span is cleared (as a generated TSRX node's is), or whose spans are dealt out to
//! its nodes in reverse or random order, compiles to the same code in every mode. The
//! traversal's pruning and root keys, the DOM splicer's nested roots, SSR's `<Show>` callback
//! bodies, the `this` prefilter, `hoistProps` (its sites, capture arrows and `declared_before`)
//! and coverage pragmas all go by node ids, walk order and build-time trivia.

use oxc_allocator::Allocator;
use oxc_ast_visit::VisitMut;
use oxc_span::{SPAN, Span};
use solid_compile::{
    DomOptions, DynamicOptions, Generate, SsrOptions, TransformOptions, UniversalOptions,
    transform_module,
};
use solid_kernel::Document;

/// How a test rewrites the parsed tree's spans before compiling it.
#[derive(Clone, Copy, Debug)]
enum Spans {
    /// As parsed.
    Kept,
    /// Every span empty at offset 0, as a generated TSRX node's.
    Cleared,
    /// Every node's span is the span of the node at the mirrored place in visit order: order
    /// and containment are reversed.
    Reversed,
    /// The parsed spans dealt out to the nodes in a random order (xorshift, seeded).
    Shuffled(u64),
}

/// Collects every span in visit order, then deals them back out by `Spans`. Comments are placed
/// by position, so a node that starts where a comment does or is attached keeps its span (the
/// spans dealt out never land there either).
struct Rewrite {
    spans: Vec<Span>,
    next: usize,
    collecting: bool,
    commented: Vec<u32>,
}

impl<'a> VisitMut<'a> for Rewrite {
    fn visit_span(&mut self, span: &mut Span) {
        if self.commented.contains(&span.start) {
            return;
        }
        if self.collecting {
            self.spans.push(*span);
        } else {
            *span = self.spans[self.next];
            self.next += 1;
        }
    }
}

fn rewrite(program: &mut oxc_ast::ast::Program<'_>, spans: Spans) {
    let mut rewrite = Rewrite {
        spans: Vec::new(),
        next: 0,
        collecting: true,
        commented: program
            .comments
            .iter()
            .flat_map(|comment| [comment.span.start, comment.attached_to])
            .collect(),
    };
    rewrite.visit_program(program);
    match spans {
        Spans::Kept => return,
        Spans::Cleared => rewrite.spans.fill(SPAN),
        Spans::Reversed => rewrite.spans.reverse(),
        Spans::Shuffled(mut seed) => {
            let mut next = || {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                seed
            };
            for index in (1..rewrite.spans.len()).rev() {
                let other = (next() % (index as u64 + 1)) as usize;
                rewrite.spans.swap(index, other);
            }
        }
    }
    rewrite.collecting = false;
    rewrite.visit_program(program);
}

fn compile(source: &str, generate: Generate<'_>, spans: Spans) -> String {
    let allocator = Allocator::default();
    let document = Document::new(source, "input.tsx");
    let mut module = solid_syntax::parse(&allocator, &document).expect("parses");
    rewrite(&mut module.program, spans);
    let built_ins = solid_compile::default_built_ins();
    let options = TransformOptions {
        host: Default::default(),
        server_directive: Some("use server"),
        filename: Some("input.tsx"),
        require_import_source: None,
        tsrx: false,
        source_map: false,
        static_marker: "@static",
        built_ins: &built_ins,
        lower_show: true,
        generate,
        passes: Default::default(),
    };
    match transform_module(&allocator, module, &options) {
        Ok(output) => output.code,
        Err(error) => panic!("error: {}", error.message),
    }
}

fn dom() -> DomOptions<'static> {
    DomOptions {
        module_name: "@solidjs/web",
        hydratable: false,
        context_to_custom_elements: true,
        omit_quotes: true,
        omit_attribute_spacing: true,
        inline_styles: true,
        omit_nested_closing_tags: false,
        omit_last_closing_tag: true,
        validate: true,
        wrap_conditionals: true,
        effect_wrapper: Some("effect"),
        dev: false,
        delegate_events: true,
        delegated_events: &[],
        memo_wrapper: Some("memo"),
        binding_names: false,
        location_base: None,
        component_names: false,
    }
}

fn modes(elements: &[String]) -> Vec<(&'static str, Generate<'_>)> {
    let universal = UniversalOptions {
        module_name: "r-custom",
        effect_wrapper: Some("effect"),
        memo_wrapper: Some("memo"),
        wrap_conditionals: true,
    };
    vec![
        ("dom", Generate::Dom(dom())),
        (
            "ssr",
            Generate::Ssr(SsrOptions {
                module_name: "@solidjs/web",
                hydratable: false,
                validate: true,
                wrap_conditionals: true,
                memo_wrapper: Some("memo"),
                component_names: false,
                location_base: None,
                hoist_props: true,
                dev: false,
            }),
        ),
        ("universal", Generate::Universal(universal)),
        (
            "dynamic",
            Generate::Dynamic(DynamicOptions {
                dom: dom(),
                module_name: "r-custom",
                elements,
            }),
        ),
    ]
}

/// Nested roots in holes, attributes, components, callbacks, functions and statements, a
/// lowered `<Show>` with a callback child, a `this` capture, a universal element a DOM
/// component child leaves raw, and a bound `<select value>` (SSR leaves out that attribute
/// alone).
const SOURCE: &str = r#"
import { Show, For, createSignal } from "solid-js";
import { store } from "./s";

const [user] = createSignal();
export const callback = (
  <main>
    <Show when={user()}>{u => <em>{u().name}</em>}</Show>
  </main>
);

export class View {
  render() {
    return (
      <div title={store.t} onClick={() => this.go()}>
        {store.on ? <span>{store.a}</span> : <b />}
        <Comp header={<i>{store.h}</i>}>
          <p>{store.p}</p>
          <mesh scale={store.s} />
        </Comp>
        <For each={store.list}>{item => <li>{item.name}</li>}</For>
        <Show when={user()}>{v => <em>{v().name}</em>}</Show>
        <Show when={store.on} fallback={<s />}>
          <u>{store.u}</u>
        </Show>
      </div>
    );
  }
}

export function List() {
  const header = <header>{store.title}</header>;
  return (
    <section>
      {header}
      {store.items.map(item => <article>{item}</article>)}
      <select title="t" disabled value={store.v}>
        <option value="a">a</option>
      </select>
    </section>
  );
}
"#;

/// `hoistProps` sites inside functions: a binding declared before the site, one declared after
/// it, one whose declaration holds the site, parameters, a hoisted function, a `catch`
/// parameter, a class, and a site in a capture arrow around a module-level root.
const HOIST: &str = r#"
import { store } from "./s";

export function Page(props) {
  const before = store.a;
  const view = <Comp label={before.x} other={props.y} later={after.z} self={view.w} />;
  const after = store.b;
  try {
    run();
  } catch (error) {
    return <Comp message={error.message} fn={helper()} />;
  }
  class Local {}
  return (
    <section>
      {view}
      <Comp kind={Local.name} value={store.v}>
        <Comp nested={before.n} />
      </Comp>
    </section>
  );
  function helper() {
    return props.h;
  }
}

export const top = <div onClick={() => this.go()}><Comp value={store.t} /></div>;
"#;

/// Coverage pragmas (the module's only comments): a run before a component's first child, one
/// handed to a nested component that writes its own `children` getter, and one in a native
/// element.
const COVERAGE: &str = r#"
import { store } from "./s";

export function Guarded() {
  return (
    <Outer>
      {/* istanbul ignore next */}
      {/* c8 ignore next */}
      <span>{store.a}</span>
      <Inner>
        {/* c8 ignore next */}
        <Leaf>{store.b}</Leaf>
      </Inner>
      <div>
        {/* istanbul ignore next */}
        <b>{store.c}</b>
      </div>
    </Outer>
  );
}
"#;

const REWRITES: [Spans; 5] = [
    Spans::Cleared,
    Spans::Reversed,
    Spans::Shuffled(0x5eed),
    Spans::Shuffled(0xdead_beef),
    Spans::Shuffled(7),
];

#[test]
fn rewritten_spans_compile_the_same() {
    let elements: Vec<String> = [
        "div", "span", "b", "i", "p", "li", "em", "header", "section", "article", "main", "s", "u",
        "select", "option",
    ]
    .iter()
    .map(|tag| (*tag).to_owned())
    .collect();
    for (source_name, source) in [("jsx", SOURCE), ("hoist", HOIST), ("coverage", COVERAGE)] {
        for (name, generate) in modes(&elements) {
            let kept = compile(source, clone(&generate), Spans::Kept);
            if source_name == "jsx" {
                // Every `<Show>` is lowered to its ternary.
                assert!(!kept.contains("_$createComponent(Show"), "{name}: {kept}");
            }
            for spans in REWRITES {
                let rewritten = compile(source, clone(&generate), spans);
                if let Some((line, (a, b))) = kept
                    .lines()
                    .zip(rewritten.lines())
                    .enumerate()
                    .find(|(_, (a, b))| a != b)
                {
                    panic!(
                        "{source_name}/{name}: {spans:?}: line {}:\n  {a}\n  {b}\n{kept}",
                        line + 1
                    );
                }
                assert_eq!(kept, rewritten, "{source_name}/{name}: {spans:?}");
            }
        }
    }
}

/// The fixtures exercise what they claim: SSR hoists the sites declared before them and keeps
/// the others' literals, and the pragmas print ahead of `children` getters.
#[test]
fn the_fixtures_reach_hoisting_and_pragmas() {
    let elements = Vec::new();
    let modes = modes(&elements);
    let ssr = compile(HOIST, clone(&modes[1].1), Spans::Kept);
    assert!(ssr.contains("new _P$"), "{ssr}");
    assert!(ssr.contains("get later()"), "{ssr}");
    let dom = compile(COVERAGE, clone(&modes[0].1), Spans::Kept);
    assert!(dom.contains("c8 ignore next */ get children"), "{dom}");
}

fn clone<'o>(generate: &Generate<'o>) -> Generate<'o> {
    match generate {
        Generate::Dom(dom) => Generate::Dom(DomOptions { ..*dom }),
        Generate::Ssr(ssr) => Generate::Ssr(SsrOptions { ..*ssr }),
        Generate::Universal(universal) => Generate::Universal(*universal),
        Generate::Dynamic(dynamic) => Generate::Dynamic(DynamicOptions {
            dom: DomOptions { ..dynamic.dom },
            ..*dynamic
        }),
    }
}

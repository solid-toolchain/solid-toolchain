//! What the hover says: the compiler's decisions about a JSX expression or element (D4's facts)
//! and what an imported binding is (D8's summary kind, resolved through re-exports).

use solid_compile::facts::{
    ElementFact, ElementKind, Evaluation, ExpressionFact, ExpressionRole, Layout, ReadKind, Value,
};
use solid_project::{ExportKind, Imported, Resolved};

/// A JSX expression: where it sits, whether it is reactive and why, how the compiled code
/// evaluates it, and what it folds to.
pub fn expression(fact: &ExpressionFact, text: &str, element: Option<&ElementFact>) -> String {
    let tag = element
        .filter(|element| !element.tag.is_empty())
        .map(|element| format!(" of `<{}>`", element.tag))
        .unwrap_or_default();
    let role = match &fact.role {
        ExpressionRole::Attribute(name)
            if element.is_some_and(|element| element.kind != ElementKind::Native) =>
        {
            format!("`{name}` prop{tag}")
        }
        ExpressionRole::Attribute(name) => format!("`{name}` attribute{tag}"),
        ExpressionRole::Child => format!("child{tag}"),
        ExpressionRole::Spread => format!("spread{tag}"),
        ExpressionRole::Event(name) => format!("`{name}` handler{tag}"),
        ExpressionRole::Ref => format!("ref{tag}"),
        _ => format!("expression{tag}"),
    };
    let verdict = if fact.marked {
        "read **once**: the static marker comment precedes it".to_owned()
    } else {
        match (fact.reactive, fact.evaluation) {
            (_, Evaluation::Static) => "**static**: folded at compile time".to_owned(),
            (_, Evaluation::Handler) => "event handler: called on events, never tracked".to_owned(),
            (_, Evaluation::Ref) => "ref: applied once to the element".to_owned(),
            (true, Evaluation::Once) => {
                "**reactive, but evaluated once** (untracked): a later change of what it reads is \
                 not seen here"
                    .to_owned()
            }
            (true, evaluation) => format!("**reactive**: {}", evaluation_text(evaluation)),
            (false, evaluation) => format!(
                "**not reactive**: it reads nothing that can change; {}",
                evaluation_text(evaluation)
            ),
        }
    };
    let mut out = format!(
        "**Solid** · {role}: {verdict}\n\nEvaluation: `{}`",
        evaluation_name(fact.evaluation)
    );
    if !fact.reads.is_empty() {
        let reads: Vec<String> = fact
            .reads
            .iter()
            .map(|read| {
                let source = text
                    .get(read.range.start as usize..read.range.end as usize)
                    .unwrap_or("");
                format!("`{}` ({})", shorten(source), read_kind(read.kind))
            })
            .collect();
        out.push_str(&format!("\n\nReads: {}", reads.join(", ")));
    } else if !fact.reactive && !matches!(fact.evaluation, Evaluation::Static) {
        out.push_str("\n\nReads: none (no call, member access or other read outside a function)");
    }
    if let Some(value) = &fact.value {
        out.push_str(&format!("\n\nFolded value: `{}`", value_text(value)));
    }
    out
}

/// A JSX tag: what kind of element and what the render plan decided for it.
pub fn element(fact: &ElementFact) -> String {
    let kind = match fact.kind {
        ElementKind::Native => "native element",
        ElementKind::Component if fact.shadows_built_in => {
            "component (a local binding shadows the built-in of that name)"
        }
        ElementKind::Component => "component",
        ElementKind::BuiltIn => "built-in, imported from the runtime",
        ElementKind::Fragment => "fragment",
        _ => "element",
    };
    let layout = match fact.plan.layout {
        Some(Layout::Template) => Some("part of a cloned HTML template"),
        Some(Layout::Universal) => Some("created node by node through the universal renderer"),
        Some(Layout::Component) => Some("a component call (`createComponent`)"),
        Some(Layout::Fragment) => Some("an array of its children"),
        Some(Layout::Lowered) => Some("compiled away to the conditional it renders"),
        _ => None,
    };
    let plan = fact.plan;
    let mut out = format!("**Solid** · `<{}>`: {kind}", fact.tag);
    if let Some(layout) = layout {
        out.push_str(&format!(", {layout}"));
    }
    let mut parts = Vec::new();
    let attributes = [
        (plan.static_attributes, "static"),
        (plan.once_attributes, "once"),
        (plan.tracked_attributes, "tracked"),
    ];
    let attributes: Vec<String> = attributes
        .iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, name)| format!("{count} {name}"))
        .collect();
    if !attributes.is_empty() {
        parts.push(format!("attributes: {}", attributes.join(", ")));
    }
    for (count, name) in [
        (plan.events, "events"),
        (plan.refs, "refs"),
        (plan.spreads, "spreads"),
    ] {
        if count > 0 {
            parts.push(format!("{name}: {count}"));
        }
    }
    if plan.static_children > 0 || plan.child_expressions > 0 {
        parts.push(format!(
            "children: {} static, {} inserted ({} tracked)",
            plan.static_children, plan.child_expressions, plan.tracked_children
        ));
    }
    if !parts.is_empty() {
        out.push_str(&format!("\n\n{}", parts.join(" · ")));
    }
    out
}

/// An imported binding: what D8 says it is at the end of its re-export chain.
pub fn import(
    local: &str,
    specifier: &str,
    imported: &Imported,
    resolved: &Resolved,
    origin: Option<(&str, &str)>,
    via: &[String],
) -> String {
    let name = match imported {
        Imported::Name(name) => name.as_str(),
        Imported::Namespace => "*",
    };
    let head = format!("**Solid** · `{local}`");
    let through = if via.is_empty() {
        String::new()
    } else {
        format!(
            ", through {}",
            via.iter()
                .map(|step| format!("`{step}`"))
                .collect::<Vec<_>>()
                .join(" → ")
        )
    };
    match resolved {
        Resolved::Export { kind, name, .. } => {
            let (path, link) = origin.unwrap_or(("?", ""));
            let location = if link.is_empty() {
                format!("`{path}`")
            } else {
                format!("[`{path}`]({link})")
            };
            format!(
                "{head}: **{}** — {}\n\nExported as `{name}` by {location}{through}",
                kind.as_str(),
                kind_text(*kind)
            )
        }
        Resolved::Namespace(_) => format!("{head}: the namespace of `{specifier}`{through}"),
        Resolved::External { specifier, .. } => format!(
            "{head}: from `{specifier}`, outside the project (no summary is read for packages)"
        ),
        Resolved::Unresolved { specifier } => {
            format!("{head}: `{specifier}` resolves to no project file")
        }
        Resolved::Opaque(_) => format!(
            "{head}: `{name}` of `{specifier}`, a file with no summary (it does not parse){through}"
        ),
        Resolved::Missing => format!("{head}: `{specifier}` exports no `{name}`{through}"),
        Resolved::Ambiguous => format!(
            "{head}: two `export *` provide `{name}` from different modules, so neither is exported"
        ),
        Resolved::Cycle => format!("{head}: the re-exports of `{name}` lead back to themselves"),
        _ => head,
    }
}

/// A top-level binding the module exports under its own name.
pub fn local_export(local: &str, kind: ExportKind) -> String {
    format!(
        "**Solid** · `{local}`: exported as **{}** — {}",
        kind.as_str(),
        kind_text(kind)
    )
}

pub fn evaluation_name(evaluation: Evaluation) -> &'static str {
    match evaluation {
        Evaluation::Static => "Static",
        Evaluation::Once => "Once",
        Evaluation::Effect => "Effect",
        Evaluation::Getter => "Getter",
        Evaluation::Memo => "Memo",
        Evaluation::Handler => "Handler",
        Evaluation::Ref => "Ref",
        _ => "Unknown",
    }
}

fn evaluation_text(evaluation: Evaluation) -> &'static str {
    match evaluation {
        Evaluation::Static => "folded at compile time",
        Evaluation::Once => "evaluated once",
        Evaluation::Effect => "re-evaluated in a render effect when what it reads changes",
        Evaluation::Getter => "passed as a getter, tracked wherever the receiver reads it",
        Evaluation::Memo => "behind a memo, re-evaluated when what it reads changes",
        Evaluation::Handler => "called on events, never tracked",
        Evaluation::Ref => "applied once",
        _ => "evaluated as the compiler decided",
    }
}

fn read_kind(kind: ReadKind) -> &'static str {
    match kind {
        ReadKind::Call => "call",
        ReadKind::Member => "member",
        ReadKind::TaggedTemplate => "tagged template",
        ReadKind::Import => "import()",
        ReadKind::Spread => "spread",
        ReadKind::In => "`in` test",
        _ => "read",
    }
}

fn kind_text(kind: ExportKind) -> &'static str {
    match kind {
        ExportKind::Component => "a component",
        ExportKind::Context => "a context (`createContext`)",
        ExportKind::Signal => {
            "a signal (an accessor or a signal tuple): call the accessor to read and track it"
        }
        ExportKind::SignalFunction => "a function returning a signal or an accessor",
        ExportKind::Store => "a store: reading its properties tracks them",
        ExportKind::StoreFunction => "a function returning a store",
        ExportKind::ServerFunction => "a server function (`\"use server\"`)",
        ExportKind::Function => "a plain function",
        ExportKind::Value => "a plain value",
        ExportKind::Type => "a type, erased from the output",
        _ => "a value the module's syntax does not settle",
    }
}

fn value_text(value: &Value) -> String {
    match value {
        Value::String(text) => format!("{text:?}"),
        Value::Number(number) => number.to_string(),
        Value::Boolean(boolean) => boolean.to_string(),
        _ => "?".to_owned(),
    }
}

fn shorten(source: &str) -> String {
    let single: String = source.split_whitespace().collect::<Vec<_>>().join(" ");
    if single.chars().count() > 48 {
        format!("{}…", single.chars().take(47).collect::<String>())
    } else {
        single
    }
}

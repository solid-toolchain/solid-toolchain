//! The napi `analyze`'s result: the facts (`solid_compile::facts`) as one JSON string that
//! `index.js` parses, with every byte offset of the source rendered as a UTF-16 offset once,
//! here at the boundary. `types.d.ts` (`Facts`) is the contract.

use std::fmt::Write as _;

use solid_compile::Diagnostic;
use solid_compile::facts::{
    Analysis, Binding, ComponentDeclaration, ElementKind, Evaluation, ExpressionRole, Layout,
    Range, ReadKind, Refresh, RefreshSignature, Value,
};

use crate::diagnostics::string;

/// Byte offsets of a source as UTF-16 offsets: the identity for ASCII, a table otherwise.
struct Utf16 {
    table: Option<Vec<u32>>,
}

impl Utf16 {
    fn new(source: &str) -> Self {
        if source.is_ascii() {
            return Self { table: None };
        }
        let mut table = vec![0; source.len() + 1];
        let mut units = 0u32;
        for (offset, ch) in source.char_indices() {
            // A byte inside a character maps to the character's start.
            for slot in &mut table[offset..offset + ch.len_utf8()] {
                *slot = units;
            }
            units += ch.len_utf16() as u32;
        }
        table[source.len()] = units;
        Self { table: Some(table) }
    }

    fn at(&self, offset: u32) -> u32 {
        match &self.table {
            None => offset,
            Some(table) => table[(offset as usize).min(table.len() - 1)],
        }
    }
}

/// `{ "error": message, "diagnostics": [...] }`: the compile error `index.js` throws.
pub(crate) fn error(source: &str, error: &Diagnostic) -> String {
    error_with(source, error, &[])
}

/// [`error`] with `rest` after the error in its diagnostics (the configuration's warnings,
/// which a failed call would otherwise lose).
pub(crate) fn error_with(source: &str, error: &Diagnostic, rest: &[Diagnostic]) -> String {
    let mut json = String::from("{\"error\":");
    string(&mut json, &error.message);
    json.push_str(",\"diagnostics\":");
    let diagnostics: Vec<Diagnostic> = std::iter::once(error.clone())
        .chain(rest.iter().cloned())
        .collect();
    json.push_str(
        &crate::diagnostics::to_json(source, &diagnostics).unwrap_or_else(|| "[]".into()),
    );
    json.push('}');
    json
}

/// The facts of `source` as `types.d.ts`'s `Facts`.
pub(crate) fn analysis(source: &str, analysis: &Analysis) -> String {
    let utf16 = Utf16::new(source);
    let mut json = String::with_capacity(256 + analysis.expressions.len() * 160);
    json.push_str("{\"version\":");
    string(&mut json, solid_compile::FACTS_API_VERSION);
    let _ = write!(json, ",\"skipped\":{}", analysis.skipped);

    json.push_str(",\"expressions\":[");
    for (index, fact) in analysis.expressions.iter().enumerate() {
        comma(&mut json, index);
        json.push('{');
        range(&mut json, &utf16, fact.range);
        let (role, name) = match &fact.role {
            ExpressionRole::Attribute(name) => ("attribute", Some(name)),
            ExpressionRole::Child => ("child", None),
            ExpressionRole::Spread => ("spread", None),
            ExpressionRole::Event(name) => ("event", Some(name)),
            ExpressionRole::Ref => ("ref", None),
            _ => ("other", None),
        };
        let _ = write!(json, ",\"role\":\"{role}\",\"name\":");
        optional_string(&mut json, name.map(String::as_str));
        let _ = write!(
            json,
            ",\"element\":{},\"reactive\":{},\"marked\":{},\"hasJsx\":{},\"evaluation\":\"{}\",\"tracked\":{},\"value\":",
            fact.element,
            fact.reactive,
            fact.marked,
            fact.has_jsx,
            evaluation(fact.evaluation),
            fact.is_tracked(),
        );
        value(&mut json, fact.value.as_ref());
        json.push_str(",\"reads\":[");
        for (index, read) in fact.reads.iter().enumerate() {
            comma(&mut json, index);
            json.push('{');
            range(&mut json, &utf16, read.range);
            let kind = match read.kind {
                ReadKind::Call => "call",
                ReadKind::Member => "member",
                ReadKind::TaggedTemplate => "tagged-template",
                ReadKind::Import => "import",
                ReadKind::Spread => "spread",
                ReadKind::In => "in",
                _ => "other",
            };
            let _ = write!(json, ",\"kind\":\"{kind}\",\"root\":");
            optional_string(&mut json, read.root.as_deref());
            json.push('}');
        }
        json.push_str("]}");
    }

    json.push_str("],\"elements\":[");
    for (index, fact) in analysis.elements.iter().enumerate() {
        comma(&mut json, index);
        json.push('{');
        range(&mut json, &utf16, fact.range);
        json.push_str(",\"tag\":");
        string(&mut json, &fact.tag);
        match fact.tag_range {
            Some(tag) => {
                let _ = write!(
                    json,
                    ",\"tagStart\":{},\"tagEnd\":{}",
                    utf16.at(tag.start),
                    utf16.at(tag.end)
                );
            }
            None => json.push_str(",\"tagStart\":null,\"tagEnd\":null"),
        }
        let kind = match fact.kind {
            ElementKind::Native => "native",
            ElementKind::Component => "component",
            ElementKind::BuiltIn => "built-in",
            ElementKind::Fragment => "fragment",
            _ => "other",
        };
        let _ = write!(
            json,
            ",\"kind\":\"{kind}\",\"shadowsBuiltIn\":{},\"root\":{},\"parent\":",
            fact.shadows_built_in, fact.root
        );
        match fact.parent {
            Some(parent) => {
                let _ = write!(json, "{parent}");
            }
            None => json.push_str("null"),
        }
        let plan = &fact.plan;
        let layout = match plan.layout {
            Some(Layout::Template) => "template",
            Some(Layout::Universal) => "universal",
            Some(Layout::Component) => "component",
            Some(Layout::Fragment) => "fragment",
            Some(Layout::Lowered) => "lowered",
            _ => "other",
        };
        let _ = write!(
            json,
            ",\"plan\":{{\"layout\":\"{layout}\",\"staticAttributes\":{},\"onceAttributes\":{},\"trackedAttributes\":{},\"events\":{},\"refs\":{},\"spreads\":{},\"staticChildren\":{},\"childExpressions\":{},\"trackedChildren\":{}}}}}",
            plan.static_attributes,
            plan.once_attributes,
            plan.tracked_attributes,
            plan.events,
            plan.refs,
            plan.spreads,
            plan.static_children,
            plan.child_expressions,
            plan.tracked_children,
        );
    }

    json.push_str("],\"identifiers\":[");
    for (index, fact) in analysis.identifiers.iter().enumerate() {
        comma(&mut json, index);
        json.push('{');
        range(&mut json, &utf16, fact.range);
        json.push_str(",\"name\":");
        string(&mut json, &fact.name);
        let (declared, constant, function) = match fact.binding {
            Binding::Declared { constant, function } => (true, constant, function),
            _ => (false, false, false),
        };
        let _ = write!(
            json,
            ",\"declared\":{declared},\"constant\":{constant},\"function\":{function},\"value\":"
        );
        value(&mut json, fact.value.as_ref());
        json.push('}');
    }

    json.push_str("],\"components\":[");
    for (index, fact) in analysis.components.iter().enumerate() {
        comma(&mut json, index);
        json.push('{');
        range(&mut json, &utf16, fact.range);
        json.push_str(",\"name\":");
        string(&mut json, &fact.name);
        let declaration = match fact.declaration {
            ComponentDeclaration::Function => "function",
            ComponentDeclaration::Declarator => "declarator",
            ComponentDeclaration::Context => "context",
            _ => "other",
        };
        let _ = write!(json, ",\"declaration\":\"{declaration}\",\"signature\":");
        match fact.signature {
            Some(RefreshSignature::Hash(hash)) => {
                let _ = write!(json, "\"{hash:x}\"");
            }
            Some(RefreshSignature::AfterRenderFix) => json.push_str("\"after-render-fix\""),
            _ => json.push_str("null"),
        }
        json.push_str(",\"dependencies\":[");
        for (index, dependency) in fact.dependencies.iter().enumerate() {
            comma(&mut json, index);
            string(&mut json, dependency);
        }
        json.push_str("]}");
    }

    json.push_str("],\"refresh\":");
    match analysis.refresh {
        Some(Refresh::Skip) => json.push_str("\"skip\""),
        Some(Refresh::Reload) => json.push_str("\"reload\""),
        Some(Refresh::Register) => json.push_str("\"register\""),
        _ => json.push_str("null"),
    }
    json.push_str(",\"componentShapes\":[");
    for (index, shape) in analysis.component_shapes.iter().enumerate() {
        comma(&mut json, index);
        json.push('{');
        range(&mut json, &utf16, shape.range);
        json.push('}');
    }
    json.push(']');
    json.push_str(",\"diagnostics\":");
    json.push_str(
        &crate::diagnostics::to_json(source, &analysis.diagnostics).unwrap_or_else(|| "[]".into()),
    );
    json.push('}');
    json
}

fn comma(json: &mut String, index: usize) {
    if index > 0 {
        json.push(',');
    }
}

fn range(json: &mut String, utf16: &Utf16, range: Range) {
    let _ = write!(
        json,
        "\"start\":{},\"end\":{}",
        utf16.at(range.start),
        utf16.at(range.end)
    );
}

fn optional_string(json: &mut String, value: Option<&str>) {
    match value {
        Some(value) => string(json, value),
        None => json.push_str("null"),
    }
}

/// A string, a finite number or a boolean; `null` for none (and for the non-finite numbers
/// JSON cannot carry).
fn value(json: &mut String, value: Option<&Value>) {
    match value {
        Some(Value::String(text)) => string(json, text),
        Some(Value::Number(number)) if number.is_finite() => {
            let _ = write!(json, "{number}");
        }
        Some(Value::Boolean(flag)) => {
            let _ = write!(json, "{flag}");
        }
        _ => json.push_str("null"),
    }
}

fn evaluation(evaluation: Evaluation) -> &'static str {
    match evaluation {
        Evaluation::Static => "static",
        Evaluation::Once => "once",
        Evaluation::Effect => "effect",
        Evaluation::Getter => "getter",
        Evaluation::Memo => "memo",
        Evaluation::Handler => "handler",
        Evaluation::Ref => "ref",
        _ => "other",
    }
}

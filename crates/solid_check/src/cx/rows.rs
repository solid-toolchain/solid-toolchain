//! The module's literal lists ([`CheckCx::literal_list`]): a `const` array literal only `.map`
//! callbacks reach, whose iteration runs no getter; their rows ([`CheckCx::literal_row`]): the
//! item parameter of those callbacks over a list of plain primitive records, a member read of
//! which reads a primitive the literal wrote, the same at every read, subscribing to nothing and
//! running no code (`solid/prefer-for`, recall-map §3: `Array.from({ length: item.lines })`
//! inside a constant `items.map`); and the module's `const` snapshots of a call of a name with
//! no argument ([`CheckCx::call_snapshot`]: `const inv = list()`), which the rule asks about a
//! signal's accessor.

use std::cell::OnceCell;

use oxc_ast::ast::{
    Argument, BindingPattern, CallExpression, Declaration, ExportDeclaration, Expression,
    IdentifierReference, NewExpression, ObjectPropertyKind, TSImportEqualsDeclaration,
    TSModuleBlock, TaggedTemplateExpression, UnaryExpression, UnaryOperator, VariableDeclaration,
    VariableDeclarationKind,
};
use oxc_ast_visit::{Visit, walk};
use oxc_syntax::reference::ReferenceId;
use oxc_syntax::scope::ScopeId;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::CheckCx;
use crate::rules::{static_key, unwrap_ts};

pub(crate) type Cells = OnceCell<Found>;

/// What the walk finds.
#[derive(Default)]
pub(crate) struct Found {
    lists: FxHashSet<SymbolId>,
    rows: FxHashSet<SymbolId>,
    snapshots: FxHashMap<SymbolId, SymbolId>,
}

impl CheckCx<'_, '_> {
    /// Whether `symbol` is a literal list: a `const` of this module (not exported, not
    /// `declare`, not in a TypeScript namespace, never written or redeclared) initialized with
    /// an array literal (through TypeScript's wrappers, `as const` included, which `Origins`
    /// does not see through), every reference of which is the receiver of `list.map(…)` (not
    /// optional) given one function written in place, with at most two parameters (the third is
    /// the list itself) and no rest, that does not read `arguments`. Nothing else holds the
    /// array: no code can write an index, change its length or define a getter on it, so
    /// iterating it reads the own data elements the literal made, running no code and
    /// subscribing to nothing, whatever the elements are. Not in an opaque module
    /// (`Calls::opaque`: `with` may resolve a name to a getter) nor past the depth gate. One walk
    /// of the module on first use; a lookup after.
    pub(crate) fn literal_list(&self, symbol: SymbolId) -> bool {
        self.found_rows().lists.contains(&symbol)
    }

    /// Whether `symbol` is a row of a literal list ([`CheckCx::literal_list`]) of plain
    /// primitive records: every element an object literal of static data keys (no getter,
    /// setter, method, spread, computed or shorthand key, nor `__proto__`, `toString` or
    /// `valueOf`) holding primitive literals (a number, a string, a boolean, `null`, a template
    /// without substitutions); `symbol` the item parameter (one name, no default) of one of the
    /// list's `.map` callbacks, every callback's item being one such name (or absent), and every
    /// reference of each a plain member read (`row.key`: not optional, not called, constructed,
    /// tagged or deleted, never written; `row` never written itself). Nothing else then holds a
    /// record: no code can write a member, swap a record or give one a getter, so `row.key`
    /// reads the primitive the literal wrote, or what the intact `Object.prototype` gives for a
    /// key it does not hold.
    pub(crate) fn literal_row(&self, symbol: SymbolId) -> bool {
        self.found_rows().rows.contains(&symbol)
    }

    /// The name `symbol` holds one call of, when it is a `const` of this module (as
    /// [`CheckCx::literal_list`]'s lists: not exported, not `declare`, not in a TypeScript
    /// namespace, never written or redeclared) initialized with a call of a name with no
    /// argument, not optional, through TypeScript's wrappers (`const inv = list()`): the value
    /// that call returned when the declaration ran, whatever the name returns later.
    pub(crate) fn call_snapshot(&self, symbol: SymbolId) -> Option<SymbolId> {
        self.found_rows().snapshots.get(&symbol).copied()
    }

    fn found_rows(&self) -> &Found {
        self.shared.rows.get_or_init(|| {
            if self.depth().is_err() || self.calls().opaque() {
                return Found::default();
            }
            let mut walk = Rows::default();
            walk.visit_program(&self.module.program);
            walk.finish(self)
        })
    }
}

/// A `.map` callback, as a list's ([`CheckCx::literal_list`]) and its rows'.
#[derive(Clone, Copy)]
struct Mapped {
    /// At most two parameters (the third is the list), no rest.
    list: bool,
    /// The item parameter as a row: `Some(None)` without one, `Some(Some(item))` for one name
    /// without a default, `None` for any other.
    row: Option<Option<SymbolId>>,
    /// A `function`'s scope (it may read `arguments`, whose third is the list).
    function: Option<ScopeId>,
}

#[derive(Default)]
struct Rows {
    /// `import x = name` (TypeScript): compiled to `var x = name`, whose `name` oxc leaves
    /// unresolved, so a list could be held by an alias no reference shows (ATTACKS.md, #260).
    /// The module then proves nothing.
    import_equals: bool,
    /// The `export` statement's variable declaration being walked.
    export: Option<oxc_span::Span>,
    namespaces: usize,
    /// The candidate lists, and whether their elements are primitive records.
    lists: Vec<(SymbolId, bool)>,
    /// The candidate snapshots, with their callee's reference.
    snapshots: Vec<(SymbolId, ReferenceId)>,
    /// Each receiver of a `.map` call given one function written in place: its shape.
    maps: FxHashMap<ReferenceId, Mapped>,
    /// References read as the object of a plain member read.
    reads: FxHashSet<ReferenceId>,
    /// References whose member is called, constructed, tagged or deleted.
    used: FxHashSet<ReferenceId>,
}

impl Rows {
    fn finish(self, cx: &CheckCx<'_, '_>) -> Found {
        if self.import_equals {
            return Found::default();
        }
        let scoping = &cx.facts.scoping;
        let mut rows = FxHashSet::default();
        let mut lists = FxHashSet::default();
        let plain = |symbol: SymbolId| {
            scoping.symbol_redeclarations(symbol).is_empty()
                && scoping.get_resolved_references(symbol).all(|reference| {
                    solid_kernel::work::tick();
                    !reference.is_write()
                })
        };
        'lists: for (list, records) in self.lists {
            if !plain(list) {
                continue;
            }
            let mut params = Some(Vec::new());
            for &reference in scoping.get_resolved_reference_ids(list) {
                solid_kernel::work::tick();
                let Some(mapped) = self.maps.get(&reference) else {
                    continue 'lists;
                };
                if !mapped.list
                    || mapped
                        .function
                        .is_some_and(|scope| cx.reads_arguments().contains(&scope))
                {
                    continue 'lists;
                }
                match (mapped.row, params.as_mut()) {
                    (Some(param), Some(params)) => params.extend(param),
                    _ => params = None,
                }
            }
            lists.insert(list);
            // Rows: the records primitive, and every row read only as `row.key`.
            let Some(params) = params.filter(|_| records) else {
                continue;
            };
            let read_only = |param: &SymbolId| {
                plain(*param)
                    && scoping
                        .get_resolved_reference_ids(*param)
                        .iter()
                        .all(|reference| {
                            self.reads.contains(reference) && !self.used.contains(reference)
                        })
            };
            if params.iter().all(read_only) {
                rows.extend(params);
            }
        }
        let snapshots = self
            .snapshots
            .iter()
            .filter(|(symbol, _)| plain(*symbol))
            .filter_map(|&(symbol, callee)| {
                Some((symbol, scoping.get_reference(callee).symbol_id()?))
            })
            .collect();
        Found {
            lists,
            rows,
            snapshots,
        }
    }

    /// The reference a member's object is, when the member is `name.key` (through
    /// parentheses), not optional.
    fn member_object(expression: &Expression<'_>) -> Option<ReferenceId> {
        // Through TypeScript's wrappers too: `(row.valueOf as F)()` is `row.valueOf()`.
        match unwrap_ts(expression) {
            Expression::StaticMemberExpression(member) if !member.optional => {
                match &member.object {
                    Expression::Identifier(identifier) => identifier.reference_id.get(),
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

/// Whether `list` is an array literal (through TypeScript's wrappers), and whether its every
/// element is a plain primitive record (see [`CheckCx::literal_row`]).
fn literal_list(list: &Expression<'_>) -> Option<bool> {
    let Expression::ArrayExpression(array) = unwrap_ts(list) else {
        return None;
    };
    Some(array.elements.iter().all(|element| {
        solid_kernel::work::tick();
        let Some(Expression::ObjectExpression(record)) = element.as_expression().map(unwrap_ts)
        else {
            return false;
        };
        record.properties.iter().all(|property| match property {
            ObjectPropertyKind::ObjectProperty(property) => {
                !property.shorthand
                    && static_key(&property.key)
                        .is_some_and(|key| !matches!(key, "__proto__" | "toString" | "valueOf"))
                    && match unwrap_ts(&property.value) {
                        Expression::NumericLiteral(_)
                        | Expression::StringLiteral(_)
                        | Expression::BooleanLiteral(_)
                        | Expression::NullLiteral(_) => true,
                        Expression::TemplateLiteral(template) => template.expressions.is_empty(),
                        _ => false,
                    }
            }
            ObjectPropertyKind::MethodProperty(_) | ObjectPropertyKind::SpreadProperty(_) => false,
        })
    }))
}

impl<'a> Visit<'a> for Rows {
    fn visit_export_declaration(&mut self, export: &ExportDeclaration<'a>) {
        let declaration = match &export.declaration {
            Declaration::VariableDeclaration(declaration) => Some(declaration.span),
            _ => None,
        };
        let outer = std::mem::replace(&mut self.export, declaration);
        walk::walk_export_declaration(self, export);
        self.export = outer;
    }

    fn visit_ts_module_block(&mut self, block: &TSModuleBlock<'a>) {
        self.namespaces += 1;
        walk::walk_ts_module_block(self, block);
        self.namespaces -= 1;
    }

    fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
        let exported = self.export.take() == Some(declaration.span);
        if declaration.kind == VariableDeclarationKind::Const
            && !declaration.declare
            && !exported
            && self.namespaces == 0
        {
            for declarator in &declaration.declarations {
                solid_kernel::work::tick();
                let (BindingPattern::BindingIdentifier(id), Some(init)) =
                    (&declarator.id, &declarator.init)
                else {
                    continue;
                };
                let Some(symbol) = id.symbol_id.get() else {
                    continue;
                };
                if let Some(records) = literal_list(init) {
                    self.lists.push((symbol, records));
                } else if let Expression::CallExpression(call) = unwrap_ts(init)
                    && !call.optional
                    && call.arguments.is_empty()
                    && call.type_arguments.is_none()
                    && let Expression::Identifier(callee) = &call.callee
                    && let Some(reference) = callee.reference_id.get()
                {
                    self.snapshots.push((symbol, reference));
                }
            }
        }
        walk::walk_variable_declaration(self, declaration);
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        if let Expression::StaticMemberExpression(member) = expression
            && let Some(reference) = Rows::member_object(expression)
        {
            self.reads.insert(reference);
            // A member `Object.prototype` gives hands on the record (`valueOf`), its prototype
            // (`__proto__`, a getter installed there shows through a key the record lacks) or
            // `Object` (`constructor`): not a read of what the literal wrote.
            if PROTOTYPE.contains(&member.property.name.as_str()) {
                self.used.insert(reference);
            }
        }
        walk::walk_expression(self, expression);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if let Some(reference) = Rows::member_object(&call.callee) {
            let map = match call.callee.without_parentheses() {
                Expression::StaticMemberExpression(member) => {
                    member.property.name == "map" && !call.optional
                }
                _ => false,
            };
            let callback = match (map, call.arguments.as_slice()) {
                (true, [Argument::ArrowFunctionExpression(arrow)]) => Some((&arrow.params, None)),
                (true, [Argument::FunctionExpression(function)]) => function
                    .scope_id
                    .get()
                    .map(|scope| (&function.params, Some(scope))),
                _ => None,
            };
            match callback {
                Some((params, function)) => {
                    self.maps.insert(
                        reference,
                        Mapped {
                            list: params.rest.is_none() && params.items.len() <= 2,
                            row: row(params),
                            function,
                        },
                    );
                }
                None => {
                    self.used.insert(reference);
                }
            }
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_new_expression(&mut self, new: &NewExpression<'a>) {
        if let Some(reference) = Rows::member_object(&new.callee) {
            self.used.insert(reference);
        }
        walk::walk_new_expression(self, new);
    }

    fn visit_tagged_template_expression(&mut self, tagged: &TaggedTemplateExpression<'a>) {
        if let Some(reference) = Rows::member_object(&tagged.tag) {
            self.used.insert(reference);
        }
        walk::walk_tagged_template_expression(self, tagged);
    }

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        if unary.operator == UnaryOperator::Delete
            && let Some(reference) = Rows::member_object(&unary.argument)
        {
            self.used.insert(reference);
        }
        walk::walk_unary_expression(self, unary);
    }

    fn visit_identifier_reference(&mut self, _: &IdentifierReference<'a>) {}

    fn visit_ts_import_equals_declaration(&mut self, declaration: &TSImportEqualsDeclaration<'a>) {
        self.import_equals = true;
        walk::walk_ts_import_equals_declaration(self, declaration);
    }
}

/// `Object.prototype`'s members.
const PROTOTYPE: [&str; 12] = [
    "__proto__",
    "__defineGetter__",
    "__defineSetter__",
    "__lookupGetter__",
    "__lookupSetter__",
    "constructor",
    "hasOwnProperty",
    "isPrototypeOf",
    "propertyIsEnumerable",
    "toLocaleString",
    "toString",
    "valueOf",
];

/// A `.map` callback's item parameter as a row ([`Mapped::row`]).
fn row(params: &oxc_ast::ast::FormalParameters<'_>) -> Option<Option<SymbolId>> {
    let Some(item) = params.items.first() else {
        return Some(None);
    };
    match &item.pattern {
        BindingPattern::BindingIdentifier(id) if item.initializer.is_none() => {
            id.symbol_id.get().map(Some)
        }
        _ => None,
    }
}

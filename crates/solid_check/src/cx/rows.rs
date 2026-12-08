//! The module's literal lists ([`CheckCx::literal_list`]): a `const` array literal only `.map`
//! callbacks reach, whose iteration runs no getter; their rows ([`CheckCx::literal_row`]): the
//! item parameter of those callbacks over a list of plain primitive records, a member read of
//! which reads a primitive the literal wrote, the same at every read, subscribing to nothing and
//! running no code (`solid/prefer-for`, recall-map §3: `Array.from({ length: item.lines })`
//! inside a constant `items.map`); and the module's `const` snapshots of a call of a name with
//! no argument ([`CheckCx::call_snapshot`]: `const inv = list()`), which the rule asks about a
//! signal's accessor.
//!
//! And, for the rule's silence only (never a fix, never a grant: `literal_row` stays the fix's
//! proof), the module's own data ([`CheckCx::module_data`]: a `const` holding a literal of
//! primitives, or a row of one) and its plain objects ([`CheckCx::plain_object`]), under the
//! premise that no code makes the module's own literals reactive (#386).

use std::cell::OnceCell;

use oxc_ast::ast::{
    Argument, ArrayExpressionElement, AssignmentExpression, AssignmentOperator, BindingPattern,
    CallExpression, Declaration, ExportDeclaration, ExportDefaultDeclaration, ExportSpecifier,
    Expression, ForOfStatement, ForStatementLeft, IdentifierReference, ModuleExportName,
    NewExpression, ObjectPropertyKind, SimpleAssignmentTarget, TSExportAssignment,
    TSImportEqualsDeclaration, TSModuleBlock, TaggedTemplateExpression, UnaryExpression,
    UnaryOperator, UpdateExpression, VariableDeclaration, VariableDeclarationKind,
};
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_span::GetSpan;
use oxc_syntax::reference::ReferenceId;
use oxc_syntax::scope::ScopeId;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_semantic::origins::Origins;

use crate::CheckCx;
use crate::rules::{static_key, unwrap_ts};

pub(crate) type Cells = OnceCell<Found>;

/// What the walk finds.
#[derive(Default)]
pub(crate) struct Found {
    lists: FxHashSet<SymbolId>,
    rows: FxHashSet<SymbolId>,
    snapshots: FxHashMap<SymbolId, SymbolId>,
    data: FxHashSet<SymbolId>,
    plain_objects: FxHashSet<SymbolId>,
}

impl CheckCx<'_, '_> {
    /// Whether `symbol` is a literal list: a `const` of this module (not exported, not
    /// `declare`, not in a TypeScript namespace, never written or redeclared) initialized with
    /// an array literal (through TypeScript's wrappers, `as const` included, which `Origins`
    /// does not see through) or another fresh array the realm's built-ins make there
    /// (`Origins::dense_array`: `["a", "b"].map((label) => ({ label, state: f() }))`,
    /// `Array.from(…)`, #386: an ordinary array no other code holds, whatever its elements
    /// are), every reference of which is the receiver of `list.map(…)` (not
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

    /// Whether `symbol` holds the module's own data, for `solid/prefer-for`'s silence only
    /// (#386; never a fix, never a grant): a `const` of this module (not exported in any form,
    /// not `declare`, not in a TypeScript namespace, never written or redeclared) initialized
    /// with a data literal of primitives ([`deep_literal`]: object and array literals, holding
    /// primitive literals, templates without substitutions, `undefined` or such literals again;
    /// static keys, none `__proto__`, `toString` or `valueOf`; no hole, spread, getter, setter,
    /// method or function), or the item parameter (one name, no default, never written) of a
    /// callback written in place for an array method ([`CALLBACK_METHODS`]) called on a member
    /// chain of static keys rooted at such data (`items.map((item) => …)`,
    /// `section.children?.map((child) => …)`): the element the literal made.
    ///
    /// Every member chain of it then reads a data property of an ordinary object the literal
    /// made (or, for a key it lacks, the intact `Object.prototype`'s or `Array.prototype`'s),
    /// holding a primitive or another such object: no getter runs, no proxy is read, nothing
    /// converts by user code, nothing subscribes. **Premise** (silence only): no code makes
    /// the module's own literals reactive, by installing an accessor on one, changing its
    /// prototype, or storing in it a reactive value (a store, an object with a getter or a
    /// conversion of its own) or one that is not a primitive. Code the data is handed to (a
    /// component's prop, `<Toc.Root items={items}>`, a call's argument, a returned value) is
    /// the premise's; a violation written through the names this walk follows (the binding,
    /// its rows) is seen, and the whole literal declines: a member written with a value not
    /// proven primitive (`item.lines = t()`), at a computed key or at `__proto__`, as a
    /// destructuring or loop target; a mutating method called on a chain of it ([`MUTATORS`]:
    /// `items.push(…)`, `items.sort()`; its values being primitives and data literals, a call
    /// reaches no other code but the intact built-ins'); a member `Object.prototype` gives, of
    /// the binding or a row itself (`item.valueOf`, `item.__proto__`); a chain of it given to a
    /// method of `Object` or `Reflect` but `keys`, `values` and `entries`
    /// (`Object.defineProperty(item, …)`); a callback with a third parameter, a rest, or a
    /// `function` reading `arguments` (the array itself). Not in an opaque module.
    pub(crate) fn module_data(&self, symbol: SymbolId) -> bool {
        self.found_rows().data.contains(&symbol)
    }

    /// Whether `symbol` is a plain object of the module, for `solid/prefer-for`'s silence only
    /// (#386): a `const` as [`CheckCx::module_data`]'s (not exported, never written) initialized
    /// with an object literal of data properties (static keys, none `__proto__`; no getter,
    /// setter, method, spread, computed or shorthand key; any values, functions included). A
    /// read of one of its members, `auth.status`, reads a data property of an ordinary object
    /// (or the intact `Object.prototype`'s): it runs no code and subscribes to nothing, whatever
    /// the member holds, under [`CheckCx::module_data`]'s premise for accessors and prototypes
    /// (assigning a member makes a data property, so member writes at static keys other than
    /// `__proto__` are fine). Declined when a reference of it has a member written at a
    /// computed key or at `__proto__`, reads its `__proto__`, `__defineGetter__` or
    /// `__defineSetter__`, or roots a chain given to `Object`'s or `Reflect`'s methods but
    /// `keys`, `values` and `entries`, or calling an accessor's installer. What the
    /// member holds is not covered: a reader may compare it (`===`) or test it, not convert,
    /// iterate or read it further.
    pub(crate) fn plain_object(&self, symbol: SymbolId) -> bool {
        self.found_rows().plain_objects.contains(&symbol)
    }

    /// Whether `expression` is a data literal of primitives ([`deep_literal`]) written in place.
    pub(crate) fn data_literal(&self, expression: &Expression<'_>) -> bool {
        deep_literal(&self.facts.scoping, expression)
    }

    fn found_rows(&self) -> &Found {
        self.shared.rows.get_or_init(|| {
            if self.depth().is_err() || self.calls().opaque() {
                return Found::default();
            }
            let mut walk = Rows::new(&self.facts.scoping);
            walk.visit_program(&self.module.program);
            walk.finish(self)
        })
    }
}

/// The array methods whose callback gets an element as its first parameter (a data row,
/// [`CheckCx::module_data`]) and that write nothing of the array.
const CALLBACK_METHODS: [&str; 10] = [
    "map",
    "flatMap",
    "filter",
    "forEach",
    "some",
    "every",
    "find",
    "findIndex",
    "findLast",
    "findLastIndex",
];

/// Whether `expression` is a data literal of primitives ([`CheckCx::module_data`]), through
/// TypeScript's wrappers: object and array literals holding primitive literals, templates
/// without substitutions, negated numbers, the unshadowed global `undefined`, or such literals
/// again; static keys only, none shorthand, `__proto__`, `toString` or `valueOf`; no hole, no
/// spread, no getter, setter or method. One walk of the literal.
fn deep_literal(scoping: &Scoping, expression: &Expression<'_>) -> bool {
    let mut work = vec![expression];
    while let Some(expression) = work.pop() {
        solid_kernel::work::tick();
        match unwrap_ts(expression) {
            Expression::NumericLiteral(_)
            | Expression::StringLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::BigIntLiteral(_) => {}
            Expression::TemplateLiteral(template) if template.expressions.is_empty() => {}
            Expression::UnaryExpression(unary)
                if matches!(
                    unary.operator,
                    UnaryOperator::UnaryNegation | UnaryOperator::UnaryPlus
                ) && matches!(unary.argument, Expression::NumericLiteral(_)) => {}
            Expression::Identifier(identifier)
                if identifier.name == "undefined"
                    && identifier.reference_id.get().is_some_and(|reference| {
                        scoping.get_reference(reference).symbol_id().is_none()
                    }) => {}
            Expression::ArrayExpression(array) => {
                for element in &array.elements {
                    match element {
                        ArrayExpressionElement::SpreadElement(_)
                        | ArrayExpressionElement::Elision(_) => return false,
                        element => match element.as_expression() {
                            Some(element) => work.push(element),
                            None => return false,
                        },
                    }
                }
            }
            Expression::ObjectExpression(object) => {
                for property in &object.properties {
                    let ObjectPropertyKind::ObjectProperty(property) = property else {
                        return false;
                    };
                    if property.shorthand
                        || !static_key(&property.key)
                            .is_some_and(|key| !matches!(key, "__proto__" | "toString" | "valueOf"))
                    {
                        return false;
                    }
                    work.push(&property.value);
                }
            }
            _ => return false,
        }
    }
    true
}

/// Whether `object` is an object literal of data properties ([`CheckCx::plain_object`]):
/// static keys, none `__proto__`, none shorthand; no getter, setter, method or spread.
fn data_object(expression: &Expression<'_>) -> bool {
    let Expression::ObjectExpression(object) = unwrap_ts(expression) else {
        return false;
    };
    object.properties.iter().all(|property| match property {
        ObjectPropertyKind::ObjectProperty(property) => {
            !property.shorthand && static_key(&property.key).is_some_and(|key| key != "__proto__")
        }
        ObjectPropertyKind::MethodProperty(_) | ObjectPropertyKind::SpreadProperty(_) => false,
    })
}

/// Whether a value assigned is a primitive whatever its operands hold: a literal, a template, a
/// unary, binary or update operation's result.
fn primitive_value(expression: &Expression<'_>) -> bool {
    matches!(
        unwrap_ts(expression),
        Expression::NumericLiteral(_)
            | Expression::StringLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::TemplateLiteral(_)
            | Expression::UnaryExpression(_)
            | Expression::BinaryExpression(_)
            | Expression::UpdateExpression(_)
    )
}

/// The reference a member chain is rooted at (through TypeScript's wrappers and parentheses,
/// static and computed members, optional or not), with whether the chain is that name itself
/// (one level) and whether every key of the chain is static. A static key `Object.prototype` or
/// `Array.prototype` answers on the data (`item.more.valueOf`) gives a built-in, no array a row
/// could come from (`Array.prototype` is empty).
fn chain_root(expression: &Expression<'_>) -> Option<(ReferenceId, bool, bool)> {
    let mut expression = unwrap_ts(expression);
    let mut depth = 0usize;
    let mut fixed = true;
    loop {
        solid_kernel::work::tick();
        expression = match expression {
            Expression::StaticMemberExpression(member) => unwrap_ts(&member.object),
            Expression::ComputedMemberExpression(member) => {
                fixed = false;
                unwrap_ts(&member.object)
            }
            Expression::ChainExpression(chain) => {
                if let oxc_ast::ast::ChainElement::CallExpression(call) = &chain.expression {
                    fixed = false;
                    expression = call_source(call)?;
                    depth += 1;
                    continue;
                }
                let member = chain.expression.as_member_expression()?;
                fixed &= !matches!(
                    member,
                    oxc_ast::ast::MemberExpression::ComputedMemberExpression(_)
                );
                unwrap_ts(member.object())
            }
            // A method's result (`items.at(0)`, `items.filter(f)`, `items.slice()[0]`) may be
            // a record of its receiver, and a built-in's (`Object.values(conf)`,
            // `Array.from(items)`, `Reflect.get(items, 0)`) one of its first argument: the
            // chain goes on from there, no longer fixed (a write through it declines the data,
            // a row of it is none).
            Expression::CallExpression(call) => {
                fixed = false;
                call_source(call)?
            }
            Expression::Identifier(identifier) => {
                return identifier
                    .reference_id
                    .get()
                    .map(|reference| (reference, depth == 0, fixed));
            }
            _ => return None,
        };
        depth += 1;
    }
}

/// What a call's result may be a record of ([`chain_root`]): a method's receiver
/// (`items.at(0)`, `items.filter(f)`), or a built-in's first argument (`Object.values(conf)`,
/// `Array.from(items)`, `Reflect.get(items, 0)`).
fn call_source<'b>(call: &'b CallExpression<'_>) -> Option<&'b Expression<'b>> {
    let callee = match unwrap_ts(&call.callee) {
        Expression::ChainExpression(chain) => chain.expression.as_member_expression(),
        callee => callee.as_member_expression(),
    }?;
    Some(match unwrap_ts(callee.object()) {
        Expression::Identifier(global)
            if matches!(global.name.as_str(), "Object" | "Array" | "Reflect") =>
        {
            unwrap_ts(call.arguments.first()?.as_expression()?)
        }
        object => object,
    })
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

struct Rows<'s> {
    scoping: &'s Scoping,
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
    /// The candidate data ([`CheckCx::module_data`]): `const`s holding a data literal of
    /// primitives.
    deep: Vec<SymbolId>,
    /// The candidate plain objects ([`CheckCx::plain_object`]).
    objects: Vec<SymbolId>,
    /// Each data row candidate (a callback's item parameter) with the reference its receiver's
    /// chain is rooted at, and whether every key of the chain is static (only then is the row
    /// data; any row's writes decline the literal).
    callbacks: Vec<(SymbolId, ReferenceId, bool)>,
    /// Each `function` callback of an array method, with its receiver's root: it may read
    /// `arguments`, whose third is the array.
    functions: Vec<(ScopeId, ReferenceId)>,
    /// References that root a chain written, mutated or handed to `Object`'s or `Reflect`'s
    /// methods: the data they reach is no data ([`CheckCx::module_data`]).
    spoiled: FxHashSet<ReferenceId>,
    /// References that may give their object an accessor or another prototype: no plain object
    /// ([`CheckCx::plain_object`]).
    reshaped: FxHashSet<ReferenceId>,
    /// References exported by a specifier, `export default` or `export =`.
    exported: FxHashSet<ReferenceId>,
    /// The member target being assigned or updated with a primitive value.
    primitive_target: Option<oxc_span::Span>,
    /// Aliases ([`Rows::alias`]): loose rows that may be reassigned.
    soft: FxHashSet<SymbolId>,
    /// Aliases of the object itself (`const c = conf`), with the reference they hold.
    same: Vec<(SymbolId, ReferenceId)>,
}

impl<'s> Rows<'s> {
    fn new(scoping: &'s Scoping) -> Self {
        Rows {
            scoping,
            import_equals: false,
            export: None,
            namespaces: 0,
            lists: Vec::new(),
            snapshots: Vec::new(),
            maps: FxHashMap::default(),
            reads: FxHashSet::default(),
            used: FxHashSet::default(),
            deep: Vec::new(),
            objects: Vec::new(),
            callbacks: Vec::new(),
            functions: Vec::new(),
            spoiled: FxHashSet::default(),
            reshaped: FxHashSet::default(),
            exported: FxHashSet::default(),
            primitive_target: None,
            soft: FxHashSet::default(),
            same: Vec::new(),
        }
    }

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
        'lists: for &(list, records) in &self.lists {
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
        let (data, plain_objects) = self.data(cx, &plain);
        Found {
            lists,
            rows,
            snapshots,
            data,
            plain_objects,
        }
    }

    /// [`CheckCx::module_data`] and [`CheckCx::plain_object`]: the candidates no reference
    /// declines, and the rows of the data. A row's own references decline its whole literal (the
    /// records are shared by every row of it): each row is followed to its `const` once
    /// ([`Rows::root`], memoized). Linear in the module's references.
    fn data(
        &self,
        cx: &CheckCx<'_, '_>,
        plain: &impl Fn(SymbolId) -> bool,
    ) -> (FxHashSet<SymbolId>, FxHashSet<SymbolId>) {
        let scoping = &cx.facts.scoping;
        let clean = |symbol: SymbolId, bad: &FxHashSet<ReferenceId>| {
            scoping
                .get_resolved_reference_ids(symbol)
                .iter()
                .all(|reference| {
                    solid_kernel::work::tick();
                    !bad.contains(reference) && !self.exported.contains(reference)
                })
        };
        // The objects an alias of the object itself reshapes, through aliases of aliases
        // (`const c = conf; const d = c;`): each alias followed to its first name once.
        let same: FxHashMap<SymbolId, SymbolId> = self
            .same
            .iter()
            .filter_map(|&(alias, held)| Some((alias, scoping.get_reference(held).symbol_id()?)))
            .collect();
        let mut reshaped_objects = FxHashSet::default();
        for &alias in same.keys() {
            if clean(alias, &self.reshaped) {
                continue;
            }
            let mut at = alias;
            let mut steps = 0;
            while let Some(&held) = same.get(&at) {
                solid_kernel::work::tick();
                steps += 1;
                if steps > same.len() {
                    break;
                }
                at = held;
            }
            reshaped_objects.insert(at);
        }
        let plain_objects = self
            .objects
            .iter()
            .copied()
            .filter(|&symbol| {
                plain(symbol)
                    && clean(symbol, &self.reshaped)
                    && !reshaped_objects.contains(&symbol)
            })
            .collect();
        let deep: FxHashSet<SymbolId> = self.deep.iter().copied().collect();
        // Each row's parent: the symbol its receiver's chain is rooted at.
        let parents: FxHashMap<SymbolId, SymbolId> = self
            .callbacks
            .iter()
            .filter_map(|&(param, receiver, _)| {
                Some((param, scoping.get_reference(receiver).symbol_id()?))
            })
            .collect();
        // The rows of a chain with a computed key: their writes count, they are no data.
        let loose: FxHashSet<SymbolId> = self
            .callbacks
            .iter()
            .filter(|&&(_, _, fixed)| !fixed)
            .map(|&(param, _, _)| param)
            .collect();
        let mut roots: FxHashMap<SymbolId, Option<(SymbolId, bool)>> = FxHashMap::default();
        let mut declined = FxHashSet::default();
        for &symbol in &self.deep {
            if !plain(symbol) || !clean(symbol, &self.spoiled) {
                declined.insert(symbol);
            }
        }
        for &param in parents.keys() {
            let Some((root, _)) = Rows::root(param, &parents, &deep, &loose, &mut roots) else {
                continue;
            };
            if (!plain(param) && !self.soft.contains(&param)) || !clean(param, &self.spoiled) {
                declined.insert(root);
            }
        }
        for &(scope, receiver) in &self.functions {
            if cx.reads_arguments().contains(&scope)
                && let Some(symbol) = scoping.get_reference(receiver).symbol_id()
                && let Some((root, _)) = Rows::root(symbol, &parents, &deep, &loose, &mut roots)
            {
                declined.insert(root);
            }
        }
        let mut data: FxHashSet<SymbolId> = deep.difference(&declined).copied().collect();
        for &param in parents.keys() {
            if let Some((root, false)) = Rows::root(param, &parents, &deep, &loose, &mut roots)
                && !declined.contains(&root)
            {
                data.insert(param);
            }
        }
        (data, plain_objects)
    }

    /// The data candidate `symbol` descends from, through its rows' parents, and whether a
    /// row on the way (`symbol` included) is [`loose`](Rows::callbacks): the row of a chain
    /// with a computed key. Memoized: every symbol on the path is answered at once, so asking
    /// every row is linear.
    fn root(
        symbol: SymbolId,
        parents: &FxHashMap<SymbolId, SymbolId>,
        deep: &FxHashSet<SymbolId>,
        loose: &FxHashSet<SymbolId>,
        roots: &mut FxHashMap<SymbolId, Option<(SymbolId, bool)>>,
    ) -> Option<(SymbolId, bool)> {
        let mut path = Vec::new();
        let mut at = symbol;
        let answer = loop {
            solid_kernel::work::tick();
            if let Some(&answer) = roots.get(&at) {
                break answer;
            }
            if deep.contains(&at) {
                break Some((at, false));
            }
            // A row's receiver is outside its callback: a cycle cannot be written, but a path
            // longer than the module's symbols is one.
            if path.len() > parents.len() {
                break None;
            }
            path.push(at);
            match parents.get(&at) {
                Some(&parent) => at = parent,
                None => break None,
            }
        };
        // Down the path, from the root's end: a symbol is loose when it is, or its parent's
        // answer is.
        let mut below = answer;
        for symbol in path.into_iter().rev() {
            below = below.map(|(root, was)| (root, was || loose.contains(&symbol)));
            roots.insert(symbol, below);
        }
        below
    }

    /// An exported value: the binding it names, through TypeScript's wrappers.
    fn export_value(&mut self, expression: &Expression<'_>) {
        if let Expression::Identifier(identifier) = unwrap_ts(expression)
            && let Some(reference) = identifier.reference_id.get()
        {
            self.exported.insert(reference);
        } else if let Some((reference, _, _)) = chain_root(expression) {
            // A record or a method's result of it (`export default items[0]`, #386 review).
            self.spoiled.insert(reference);
        }
    }

    /// What a call does to the module's data ([`CheckCx::module_data`],
    /// [`CheckCx::plain_object`]): a method of `Object` or `Reflect` given a chain of it (but
    /// `keys`, `values`, `entries`) spoils and reshapes it; an array method with a callback
    /// written in place makes its item parameter a row of the receiver's chain (a third
    /// parameter, a rest or a `function`, which may read `arguments`, hands the array on); a
    /// mutating method ([`MUTATORS`]) spoils the receiver's chain.
    fn data_call(&mut self, call: &CallExpression<'_>) {
        let Expression::StaticMemberExpression(member) = unwrap_ts(&call.callee) else {
            return;
        };
        let name = member.property.name.as_str();
        if let Expression::Identifier(object) = unwrap_ts(&member.object)
            && matches!(object.name.as_str(), "Object" | "Reflect")
        {
            if !matches!(name, "keys" | "values" | "entries") {
                for argument in &call.arguments {
                    let argument = match argument {
                        Argument::SpreadElement(spread) => &spread.argument,
                        argument => match argument.as_expression() {
                            Some(argument) => argument,
                            None => continue,
                        },
                    };
                    self.spoil(argument, true);
                }
            }
            return;
        }
        if MUTATORS.contains(&name) {
            self.spoil(&member.object, RESHAPING.contains(&name));
            return;
        }
        let Some((receiver, _, fixed)) = chain_root(&member.object) else {
            return;
        };
        let callback = CALLBACK_METHODS.contains(&name);
        for (index, argument) in call.arguments.iter().enumerate() {
            solid_kernel::work::tick();
            let (params, function) = match argument {
                Argument::ArrowFunctionExpression(arrow) => (&arrow.params, None),
                Argument::FunctionExpression(function) => {
                    (&function.params, function.scope_id.get())
                }
                _ => continue,
            };
            if let Some(scope) = function {
                self.functions.push((scope, receiver));
            }
            let mut first = None;
            if callback && index == 0 {
                if params.rest.is_some() || params.items.len() > 2 {
                    self.spoiled.insert(receiver);
                    continue;
                }
                if let Some(item) = params.items.first()
                    && item.initializer.is_none()
                    && let BindingPattern::BindingIdentifier(id) = &item.pattern
                    && let Some(symbol) = id.symbol_id.get()
                {
                    self.callbacks.push((symbol, receiver, fixed));
                    first = Some(symbol);
                }
            }
            // Any other name a callback given the receiver binds (`reduce`'s item, a pattern,
            // a default, `toSorted`'s items): an alias whose writes count (#386 review).
            let names = params
                .items
                .iter()
                .map(|param| &param.pattern)
                .chain(params.rest.as_ref().map(|rest| &rest.rest.argument));
            for pattern in names {
                for id in pattern.get_binding_identifiers() {
                    if let Some(symbol) = id.symbol_id.get()
                        && first != Some(symbol)
                    {
                        self.alias(symbol, receiver);
                    }
                }
            }
        }
    }

    /// Records `symbol` as an alias of the chain rooted at `receiver` (#386 review): a loose
    /// row ([`Rows::callbacks`]), no data itself, that may be reassigned, whose writes and
    /// mutations decline the data it is rooted at.
    fn alias(&mut self, symbol: SymbolId, receiver: ReferenceId) {
        self.callbacks.push((symbol, receiver, false));
        self.soft.insert(symbol);
    }

    /// The names `pattern` binds as aliases of what `value` is rooted at (a declaration's
    /// `const first = items[0]`, `const { box } = conf`; a loop's `for (const row of items)`),
    /// or, exported, the data declined.
    fn bind(&mut self, pattern: &BindingPattern<'_>, value: &Expression<'_>, exported: bool) {
        let Some((receiver, one_level, _)) = chain_root(value) else {
            return;
        };
        // The object itself under another name (`const c = conf`): what reshapes the alias
        // reshapes it ([`CheckCx::plain_object`]).
        let same = one_level && matches!(pattern, BindingPattern::BindingIdentifier(_));
        if exported {
            self.spoiled.insert(receiver);
            if same {
                self.reshaped.insert(receiver);
            }
            return;
        }
        for id in pattern.get_binding_identifiers() {
            if let Some(symbol) = id.symbol_id.get() {
                self.alias(symbol, receiver);
                if same {
                    self.same.push((symbol, receiver));
                }
            }
        }
    }

    /// Marks the chain `expression` is rooted at as spoiled (and, `reshape`, reshaped).
    fn spoil(&mut self, expression: &Expression<'_>, reshape: bool) {
        if let Some((reference, _, _)) = chain_root(expression) {
            self.spoiled.insert(reference);
            if reshape {
                self.reshaped.insert(reference);
            }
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

impl<'a> Visit<'a> for Rows<'_> {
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
        for declarator in &declaration.declarations {
            if let Some(init) = &declarator.init {
                self.bind(&declarator.id, init, exported);
            }
        }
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
                if deep_literal(self.scoping, init) {
                    self.deep.push(symbol);
                }
                if data_object(init) {
                    self.objects.push(symbol);
                }
                if let Some(records) = literal_list(init) {
                    self.lists.push((symbol, records));
                } else if Origins::dense_array(self.scoping, unwrap_ts(init)) {
                    // A fresh array made there (#386): its elements are no records.
                    self.lists.push((symbol, false));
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
        self.data_call(call);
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

    fn visit_static_member_expression(
        &mut self,
        member: &oxc_ast::ast::StaticMemberExpression<'a>,
    ) {
        // A member `Object.prototype` gives: the object itself (`valueOf`), its prototype
        // (`__proto__`), an accessor's installer (`__defineGetter__`), `Object` itself. Of the
        // name itself only (constant time per member): what a deeper member gives is an alias
        // the premise covers, and a write at `__proto__` or a call of an installer at any depth
        // is seen as a write or a mutator.
        let name = member.property.name.as_str();
        if PROTOTYPE.contains(&name)
            && let Expression::Identifier(object) = unwrap_ts(&member.object)
            && let Some(reference) = object.reference_id.get()
        {
            self.spoiled.insert(reference);
            if RESHAPING.contains(&name) {
                self.reshaped.insert(reference);
            }
        }
        walk::walk_static_member_expression(self, member);
    }

    fn visit_assignment_expression(&mut self, assignment: &AssignmentExpression<'a>) {
        // A compound arithmetic, bitwise or shift assignment always stores a primitive; a
        // plain or logical one, its right side's value.
        let primitive = match assignment.operator {
            AssignmentOperator::Assign
            | AssignmentOperator::LogicalAnd
            | AssignmentOperator::LogicalOr
            | AssignmentOperator::LogicalNullish => primitive_value(&assignment.right),
            _ => true,
        };
        let outer = self.primitive_target.take();
        if primitive {
            self.primitive_target = Some(assignment.left.span());
        }
        walk::walk_assignment_expression(self, assignment);
        self.primitive_target = outer;
    }

    fn visit_update_expression(&mut self, update: &UpdateExpression<'a>) {
        let outer = self.primitive_target.replace(update.argument.span());
        walk::walk_update_expression(self, update);
        self.primitive_target = outer;
    }

    fn visit_simple_assignment_target(&mut self, target: &SimpleAssignmentTarget<'a>) {
        if let Some(member) = target.as_member_expression() {
            let key = member.static_property_name();
            let static_key = key.is_some_and(|key| key != "__proto__");
            let primitive = self.primitive_target == Some(target.span());
            if let Some((reference, one_level, _)) = chain_root(member.object()) {
                if !(primitive && static_key) {
                    self.spoiled.insert(reference);
                }
                if one_level && !static_key {
                    self.reshaped.insert(reference);
                }
            }
        }
        walk::walk_simple_assignment_target(self, target);
    }

    fn visit_export_specifier(&mut self, specifier: &ExportSpecifier<'a>) {
        if let ModuleExportName::IdentifierReference(local) = &specifier.local
            && let Some(reference) = local.reference_id.get()
        {
            self.exported.insert(reference);
        }
        walk::walk_export_specifier(self, specifier);
    }

    fn visit_export_default_declaration(&mut self, export: &ExportDefaultDeclaration<'a>) {
        if let Some(expression) = export.declaration.as_expression() {
            self.export_value(expression);
        }
        walk::walk_export_default_declaration(self, export);
    }

    fn visit_ts_export_assignment(&mut self, export: &TSExportAssignment<'a>) {
        self.export_value(&export.expression);
        walk::walk_ts_export_assignment(self, export);
    }

    fn visit_for_of_statement(&mut self, statement: &ForOfStatement<'a>) {
        // `for (const row of items)`: each row an alias; `for (target of items)`, a record
        // stored where the walk does not follow (#386 review).
        match &statement.left {
            ForStatementLeft::VariableDeclaration(declaration) => {
                for declarator in &declaration.declarations {
                    self.bind(&declarator.id, &statement.right, false);
                }
            }
            _ => self.spoil(&statement.right, false),
        }
        walk::walk_for_of_statement(self, statement);
    }

    fn visit_ts_import_equals_declaration(&mut self, declaration: &TSImportEqualsDeclaration<'a>) {
        self.import_equals = true;
        walk::walk_ts_import_equals_declaration(self, declaration);
    }
}

/// The methods of `Array.prototype` and `Object.prototype` that write their receiver: on a
/// chain of the module's data ([`CheckCx::module_data`]), the only methods a call can reach
/// that change it (its values are primitives and data literals, the built-ins intact).
const MUTATORS: [&str; 11] = [
    "push",
    "pop",
    "shift",
    "unshift",
    "splice",
    "sort",
    "reverse",
    "fill",
    "copyWithin",
    "__defineGetter__",
    "__defineSetter__",
];

/// The members of `Object.prototype` that may give their object an accessor or another
/// prototype ([`CheckCx::plain_object`]).
const RESHAPING: [&str; 3] = ["__proto__", "__defineGetter__", "__defineSetter__"];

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

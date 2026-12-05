//! What TypeScript's narrowing reaches (#124, #149, #170): the references a set of tests
//! narrows ([`Narrowing`], [`narrowed_in`]), followed through the `const` aliases TypeScript
//! follows (TS 4.4's aliased conditions, a destructured discriminant narrowing the object it was
//! taken from) and the siblings of a destructured local; and whether a component's props are
//! proven not a union ([`not_a_union`]), so that testing one prop narrows only that prop (a
//! method of theirs may still be a `this is` guard unless their type is `any`: [`Props`]).
//! Shared by `solid/components-return-once` (a `<Show>` child is typed outside
//! the condition) and `solid/no-destructure` (a property read in a closure, or through an
//! aliased condition, is not narrowed where the local was).

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_span::GetSpan;
use oxc_syntax::node::NodeId;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::{CheckCx, ComponentFn};

/// The component's props objects (the parameter, an alias, `merge`/`omit` of it), sorted, when
/// the props' type is proven not a union ([`not_a_union`]); none otherwise. A union's members
/// are told apart by testing one prop (`props.ok ? props.value : props.error`), which narrows
/// the props object, so then it is narrowed like any other object (#124). `unchecked`: the file
/// is one TypeScript does not check, where nothing is narrowed.
pub(super) fn union_free_props(
    cx: &CheckCx<'_, '_>,
    component: ComponentFn<'_, '_>,
    unchecked: bool,
) -> Props {
    if !(unchecked || not_a_union(cx, component)) {
        return Props::default();
    }
    // The props premise's objects, not the captures' (`CheckCx::captures`): those are empty
    // where the module may be opaque, which changes nothing about types.
    let mut props: Vec<SymbolId> =
        solid_semantic::snapshots::props_objects(component.params(), component.statements(), cx)
            .iter()
            .map(|object| object.symbol)
            .collect();
    props.sort_unstable();
    // No type written (`any`), or nothing checked: no method of theirs is a `this is` guard.
    let unguarded = unchecked
        || component
            .params()
            .items
            .first()
            .is_none_or(|parameter| parameter.type_annotation.is_none());
    Props {
        objects: props,
        unguarded,
    }
}

/// The component's props objects proven not a union ([`union_free_props`]), sorted: testing a
/// member of one does not narrow it.
#[derive(Default)]
pub(super) struct Props {
    pub(super) objects: Vec<SymbolId>,
    /// Their type is `any` (no type written) or the file is not checked: calling a method of
    /// theirs narrows nothing. Otherwise a method may be a `this is` guard, which narrows a
    /// props object even when it is not a union (to its intersection with the guard's type).
    pub(super) unguarded: bool,
}

/// Whether the type of `component`'s props is proven not a union, so that testing a prop's
/// truthiness narrows only that prop (`props.open && …props.children`): the props parameter's
/// written type is an object type literal, an interface of the module, or an intersection of
/// these; with no type written, a `function` declaration in a TypeScript file (no contextual
/// type: `any`). Anything else (a type alias, an imported or generic type, `Component<P>`
/// typing an arrow) may be a union.
fn not_a_union(cx: &CheckCx<'_, '_>, component: ComponentFn<'_, '_>) -> bool {
    let Some(parameter) = component.params().items.first() else {
        return true;
    };
    match &parameter.type_annotation {
        Some(annotation) => object_type(cx, &annotation.type_annotation),
        // No type written: `any` for a plain parameter of a `function` declaration (no
        // contextual type). A default gives the parameter the default's type, a union maybe.
        None => {
            cx.module.program.source_type.is_typescript()
                && matches!(parameter.pattern, BindingPattern::BindingIdentifier(_))
                && parameter.initializer.is_none()
                && matches!(component, ComponentFn::Function(function) if function.is_declaration())
        }
    }
}

/// The type aliases [`object_type`] follows for one answer, at most (an alias chain, or a
/// cycle, longer than that is not followed).
const ALIAS_STEPS: usize = 8;

/// `ty` is an object type: a type literal, an interface of the module (by its binding), a type
/// alias written at the module's top level whose type is one, or an intersection of these.
fn object_type(cx: &CheckCx<'_, '_>, ty: &TSType<'_>) -> bool {
    let program = &cx.module.program;
    let scoping = &cx.facts.scoping;
    let mut aliases = 0;
    let mut work = vec![ty];
    while let Some(ty) = work.pop() {
        solid_kernel::work::tick();
        match ty {
            TSType::TSTypeLiteral(_) => {}
            TSType::TSParenthesizedType(inner) => work.push(&inner.type_annotation),
            TSType::TSIntersectionType(intersection) => work.extend(intersection.types.iter()),
            TSType::TSTypeReference(reference) if reference.type_arguments.is_none() => {
                let TSTypeName::IdentifierReference(name) = &reference.type_name else {
                    return false;
                };
                let Some(symbol) = name
                    .reference_id
                    .get()
                    .and_then(|reference| scoping.get_reference(reference).symbol_id())
                else {
                    return false;
                };
                let flags = scoping.symbol_flags(symbol);
                if flags.is_interface() {
                    continue;
                }
                if !flags.is_type_alias() || aliases == ALIAS_STEPS {
                    return false;
                }
                aliases += 1;
                // The top-level statement holding the alias's name, found by its span (the
                // statements are in source order): no walk of the module.
                let span = scoping.symbol_span(symbol);
                let body = &program.body;
                let at = body.partition_point(|statement| statement.span().end <= span.start);
                let alias = match body.get(at) {
                    Some(Statement::TSTypeAliasDeclaration(alias)) => Some(&**alias),
                    Some(Statement::ExportDeclaration(export)) => match &export.declaration {
                        Declaration::TSTypeAliasDeclaration(alias) => Some(&**alias),
                        _ => None,
                    },
                    _ => None,
                };
                match alias {
                    Some(alias) if alias.id.span == span && alias.type_parameters.is_none() => {
                        work.push(&alias.type_annotation);
                    }
                    _ => return false,
                }
            }
            _ => return false,
        }
    }
    true
}

/// What a reference names: a binding, a global by name, or `this`.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Root<'a> {
    Symbol(SymbolId),
    Global(&'a str),
    This,
}

/// A reference TypeScript can narrow: an identifier or `this`, then static members
/// (`props.icon`, `a?.["b"]`).
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Path<'a> {
    pub(super) root: Root<'a>,
    pub(super) members: Vec<&'a str>,
}

pub(super) fn root<'a>(cx: &CheckCx<'_, 'a>, identifier: &IdentifierReference<'a>) -> Root<'a> {
    match identifier
        .reference_id
        .get()
        .and_then(|reference| cx.facts.scoping.get_reference(reference).symbol_id())
    {
        Some(symbol) => Root::Symbol(symbol),
        None => Root::Global(identifier.name.as_str()),
    }
}

/// `node` as a [`Path`], when it is one. One step per member, no recursion.
pub(super) fn path<'a>(cx: &CheckCx<'_, 'a>, node: &Expression<'a>) -> Option<Path<'a>> {
    let mut members = Vec::new();
    let mut node = node;
    loop {
        solid_kernel::work::tick();
        let member = match super::unwrap_ts(node) {
            Expression::Identifier(identifier) => {
                members.reverse();
                return Some(Path {
                    root: root(cx, identifier),
                    members,
                });
            }
            Expression::ThisExpression(_) => {
                members.reverse();
                return Some(Path {
                    root: Root::This,
                    members,
                });
            }
            Expression::ChainExpression(chain) => chain.expression.member_expression()?,
            node => node.as_member_expression()?,
        };
        members.push(member.static_property_name()?.as_str()?);
        node = member.object();
    }
}

/// The [`Path`]s an expression reads, each at its longest (`a.b.c`, not `a` and `a.b` too),
/// functions inside it included.
struct Reads<'s, 'c, 'a> {
    cx: &'s CheckCx<'c, 'a>,
    props: &'s Props,
    found: Vec<Path<'a>>,
    /// Reading a test: a call's result is never narrowed (it is no reference), only its
    /// arguments (a type guard's, `isX(x)`) and a method's object (`this is X`:
    /// `shape.isCircle()` narrows `shape`).
    test: bool,
    /// In a test, the members compared with a literal (`x.kind === "a"`): a discriminant.
    compared: Vec<Path<'a>>,
}

impl<'a> Reads<'_, '_, 'a> {
    fn jsx_member(&mut self, member: &JSXMemberExpression<'a>) -> Option<Path<'a>> {
        let mut members = vec![member.property.name.as_str()];
        let mut object = &member.object;
        let root = loop {
            solid_kernel::work::tick();
            match object {
                JSXMemberExpressionObject::IdentifierReference(identifier) => {
                    break root(self.cx, identifier);
                }
                JSXMemberExpressionObject::MemberExpression(inner) => {
                    members.push(inner.property.name.as_str());
                    object = &inner.object;
                }
                JSXMemberExpressionObject::ThisExpression(_) => break Root::This,
            }
        };
        members.reverse();
        Some(Path { root, members })
    }
}

impl<'a> Visit<'a> for Reads<'_, '_, 'a> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_expression(&mut self, node: &Expression<'a>) {
        match path(self.cx, node) {
            Some(path) => self.found.push(path),
            None => walk::walk_expression(self, node),
        }
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if !self.test {
            return walk::walk_call_expression(self, call);
        }
        match path(self.cx, &call.callee) {
            // A method may be a `this is X` guard: its object is narrowed, a props object proven
            // not a union too (`this is { inbox: { value: string } }` narrows an object type to
            // its intersection with the predicate's), unless its type is `any`.
            Some(mut method) if !method.members.is_empty() => {
                method.members.pop();
                if !(self.props.unguarded
                    && method.members.is_empty()
                    && matches!(method.root, Root::Symbol(symbol)
                        if self.props.objects.binary_search(&symbol).is_ok()))
                {
                    self.found.push(method);
                }
            }
            Some(_) => {}
            None => self.visit_expression(&call.callee),
        }
        for argument in &call.arguments {
            self.visit_argument(argument);
        }
    }

    fn visit_binary_expression(&mut self, binary: &BinaryExpression<'a>) {
        if self.test && binary.operator.is_equality() {
            for (side, other) in [(&binary.left, &binary.right), (&binary.right, &binary.left)] {
                if literal(other)
                    && let Some(path) = path(self.cx, side)
                    && !path.members.is_empty()
                {
                    self.compared.push(path);
                }
            }
        }
        walk::walk_binary_expression(self, binary);
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        self.found.push(Path {
            root: root(self.cx, identifier),
            members: Vec::new(),
        });
    }

    fn visit_jsx_member_expression(&mut self, member: &JSXMemberExpression<'a>) {
        match self.jsx_member(member) {
            Some(path) => self.found.push(path),
            None => walk::walk_jsx_member_expression(self, member),
        }
    }
}

/// The paths a set of tests narrows, as a trie of their members by root: a read overlaps a
/// narrowed path (one is the other or a member of it) when its walk down the trie meets the
/// end of a narrowed path, or ends on a node some narrowed path goes through. Each insertion
/// and each question costs the path's length (no comparison with every narrowed path: #161
/// S6). The locals narrowed whole, by their declaration, for [`Narrowed::reads`]' destructured
/// siblings.
#[derive(Default)]
pub(super) struct Narrowed<'a> {
    roots: FxHashMap<Root<'a>, u32>,
    children: FxHashMap<(u32, &'a str), u32>,
    /// Whether each node ends a narrowed path.
    ends: Vec<bool>,
    /// For each declaration holding a narrowed local: one such local, and whether another one
    /// of the same declaration is narrowed too.
    locals: FxHashMap<NodeId, (SymbolId, bool)>,
}

impl<'a> Narrowed<'a> {
    fn node(&mut self) -> u32 {
        self.ends.push(false);
        u32::try_from(self.ends.len() - 1).expect("fewer nodes than u32::MAX")
    }

    fn insert(&mut self, cx: &CheckCx<'_, 'a>, path: &Path<'a>) {
        let mut node = match self.roots.get(&path.root) {
            Some(&node) => node,
            None => {
                let node = self.node();
                self.roots.insert(path.root, node);
                node
            }
        };
        for member in &path.members {
            solid_kernel::work::tick();
            node = match self.children.get(&(node, *member)) {
                Some(&child) => child,
                None => {
                    let child = self.node();
                    self.children.insert((node, *member), child);
                    child
                }
            };
        }
        self.ends[node as usize] = true;
        if let (Root::Symbol(symbol), true) = (path.root, path.members.is_empty()) {
            let declaration = cx.facts.scoping.symbol_declaration(symbol);
            self.locals
                .entry(declaration)
                .and_modify(|(first, more)| *more |= *first != symbol)
                .or_insert((symbol, false));
        }
    }

    /// Whether `read` overlaps a narrowed path, or is rooted at another local of the
    /// declaration that holds a narrowed one (`const { kind, payload } = action`: TypeScript
    /// narrows every local of a destructured discriminated union by a test of one of them).
    pub(super) fn reads(&self, cx: &CheckCx<'_, 'a>, read: &Path<'a>) -> bool {
        if let Root::Symbol(symbol) = read.root
            && let Some(&(first, more)) = self
                .locals
                .get(&cx.facts.scoping.symbol_declaration(symbol))
            && (more || first != symbol)
        {
            return true;
        }
        let Some(&(mut node)) = self.roots.get(&read.root) else {
            return false;
        };
        for member in &read.members {
            solid_kernel::work::tick();
            if self.ends[node as usize] {
                return true;
            }
            match self.children.get(&(node, *member)) {
                Some(&child) => node = child,
                None => return false,
            }
        }
        // The read's whole path is in the trie: a narrowed path ends there or goes through it.
        true
    }
}

/// How deep a test is followed through aliases ([`Narrowing::test`]: an alias of an alias of
/// ...), at most: TypeScript follows five levels.
const ALIASES: usize = 8;

/// What a `const` a test reads holds, for TypeScript's narrowing through an aliased condition
/// (`const none = !props.user; none ? … : props.user.name`, TS 4.4) or a destructured
/// discriminant (`const { kind } = item; kind === "a" ? item.a : …`).
pub(super) enum Alias<'b, 'a> {
    /// Not a `const`: nothing aliased.
    None,
    Init(&'b Expression<'a>),
    /// A `const` bound by a destructuring of `init`: a test of it narrows what `init.keys`
    /// would (`item.kind`, and `item` by its discriminant). `keys` is `None` where the local is
    /// not reached by static keys alone (an array pattern, a computed key, a rest): `init` is
    /// then read as a test.
    Destructured {
        init: &'b Expression<'a>,
        keys: Option<Vec<&'a str>>,
    },
    /// What its initializer narrows by itself, and the names it reads, which may be `const`s
    /// of their own ([`Narrowing::narrows`]).
    Narrows {
        paths: &'b [Path<'a>],
        reads: &'b [SymbolId],
    },
    /// A `const` declared where it is not looked for: it may alias a condition.
    Unknown,
}

/// The initializer of the `const` `symbol`, found by its span among the component's own
/// statements (`body`) or the module's: the statement holding it, then its declarator, each by
/// binary search (statements and declarators are in source order: one `const` of many
/// comma-separated ones costs a logarithm, not a scan). No walk.
pub(super) fn alias<'b, 'a>(
    cx: &CheckCx<'_, 'a>,
    body: &'b [Statement<'a>],
    module: &'b [Statement<'a>],
    symbol: SymbolId,
) -> Alias<'b, 'a> {
    let scoping = &cx.facts.scoping;
    if !scoping.symbol_flags(symbol).is_const_variable() {
        return Alias::None;
    }
    let span = scoping.symbol_span(symbol);
    for statements in [body, module] {
        let at = statements.partition_point(|statement| statement.span().end <= span.start);
        let declaration = match statements.get(at) {
            Some(Statement::VariableDeclaration(declaration)) => &**declaration,
            Some(Statement::ExportDeclaration(export)) => match &export.declaration {
                Declaration::VariableDeclaration(declaration) => &**declaration,
                _ => continue,
            },
            _ => continue,
        };
        solid_kernel::work::tick();
        let declarators = &declaration.declarations;
        let at = declarators.partition_point(|declarator| declarator.span.end <= span.start);
        let Some(declarator) = declarators.get(at) else {
            continue;
        };
        if declarator.span.start > span.start || declarator.span.end < span.end {
            continue;
        }
        let Some(init) = &declarator.init else {
            return Alias::None;
        };
        return match &declarator.id {
            BindingPattern::BindingIdentifier(id) if id.span == span => Alias::Init(init),
            BindingPattern::BindingIdentifier(_) => Alias::None,
            pattern => match keys(pattern, span) {
                Some(keys) => Alias::Destructured { init, keys },
                None => Alias::Unknown,
            },
        };
    }
    Alias::Unknown
}

/// The static keys from `pattern` down to the binding spanning `span`: `Some(None)` when it is
/// reached otherwise (an array pattern, a computed key, a rest), `None` when no binding of the
/// pattern spans it. Each object pattern's property by binary search (in source order).
fn keys<'a>(pattern: &BindingPattern<'a>, span: oxc_span::Span) -> Option<Option<Vec<&'a str>>> {
    let mut keys = Vec::new();
    let mut pattern = pattern;
    loop {
        solid_kernel::work::tick();
        match pattern {
            BindingPattern::BindingIdentifier(id) => {
                return (id.span == span).then_some(Some(keys));
            }
            BindingPattern::AssignmentPattern(assignment) => pattern = &assignment.left,
            BindingPattern::ObjectPattern(object) => {
                let properties = &object.properties;
                let at = properties.partition_point(|property| property.span.end <= span.start);
                match properties.get(at) {
                    Some(property)
                        if property.span.start <= span.start && span.end <= property.span.end =>
                    {
                        let Some(key) = super::static_key(&property.key) else {
                            return Some(None);
                        };
                        keys.push(key);
                        pattern = &property.value;
                    }
                    // In the rest, or not found: no static key reaches it.
                    _ => return Some(None),
                }
            }
            // An index or a rest: no static key.
            BindingPattern::ArrayPattern(_) => return Some(None),
        }
    }
}

/// Whether TypeScript's narrowing by `tests` may reach a read in `branches`. In
/// `<Show when={x}>{x.y}</Show>` the child is no longer behind the condition for TypeScript (it
/// is a JSX child of a component, typed alone), so `x` is no longer narrowed there, where the
/// conditional kept in a fragment, `<>{x ? x.y : null}</>`, still narrows it (#124).
///
/// What each test narrows is [`Narrowing::test`]'s; the `const`s it reads are looked for among
/// the component's statements (`body`) and the module's ([`alias`]), and one not found there,
/// or past [`ALIASES`] deep, withholds the fix. A branch that reads what is narrowed
/// ([`Narrowing::reads`]) is narrowed there; so is a later test of a chain (each `<Match when>`
/// is typed alone). Linear in what the tests and branches read.
pub(super) fn narrowed_in<'a>(
    cx: &CheckCx<'_, 'a>,
    props: &Props,
    body: &[Statement<'a>],
    tests: &[&Expression<'a>],
    branches: &[&Expression<'a>],
) -> bool {
    let module = &cx.module.program.body[..];
    let mut narrowing = Narrowing::new(cx, props);
    for (at, test) in tests.iter().enumerate() {
        // Each `<Match when>` is typed alone too: a later test loses what the earlier ones
        // narrowed (`!props.user ? … : props.user.admin ? …`).
        if at > 0 && narrowing.reads(test) {
            return true;
        }
        if !narrowing.test(test, &|symbol| alias(cx, body, module, symbol)) {
            return true;
        }
    }
    branches.iter().any(|branch| narrowing.reads(branch))
}

/// What a set of tests narrows for TypeScript, test by test ([`Narrowing::test`]): every
/// reference narrowed ([`Narrowing::narrowed`]), and those narrowed only through a `const`
/// alias of a condition ([`Narrowing::aliased`]), which TypeScript narrows only on a `const`, a
/// `readonly` property or a parameter never assigned (TS 4.4): a property read written in the
/// local's place there is not narrowed.
pub(super) struct Narrowing<'s, 'c, 'a> {
    reads: Reads<'s, 'c, 'a>,
    props: &'s Props,
    pub(super) narrowed: Narrowed<'a>,
    pub(super) aliased: Narrowed<'a>,
    /// The `const`s followed so far: each once.
    followed: FxHashSet<SymbolId>,
}

impl<'s, 'c, 'a> Narrowing<'s, 'c, 'a> {
    /// No test yet. `props`: the component's props objects proven not a union, sorted
    /// ([`not_a_union`]): a tested member of one does not narrow it.
    pub(super) fn new(cx: &'s CheckCx<'c, 'a>, props: &'s Props) -> Self {
        Self {
            reads: Reads {
                cx,
                props,
                found: Vec::new(),
                test: true,
                compared: Vec::new(),
            },
            props,
            narrowed: Narrowed::default(),
            aliased: Narrowed::default(),
            followed: FxHashSet::default(),
        }
    }

    /// Adds what `test` narrows. A test narrows each reference it reads ([`Path`]: `x`,
    /// `props.icon`, `r.kind`; a call's result is none, its arguments are: a type guard's; a
    /// method's object: a `this is X` guard's), and the object holding a member it reads when
    /// that member may be a discriminant: compared with a literal (`r.kind === "a"`), or tested
    /// at all, except on the props objects proven not a union (`props.open && …props.children`).
    /// A `const` the test reads is followed to its initializer (`aliases` finds it), which
    /// narrows as the test would (TypeScript's aliased conditions): what it narrows goes to
    /// [`Narrowing::aliased`] too. `false` when `aliases` cannot tell what a `const` holds
    /// ([`Alias::Unknown`]), or past [`ALIASES`] deep: anything may be narrowed.
    pub(super) fn test<'b>(
        &mut self,
        test: &'b Expression<'a>,
        aliases: &dyn Fn(SymbolId) -> Alias<'b, 'a>,
    ) -> bool {
        let mut found = Vec::new();
        let known = self.walk_test(test, aliases, &mut found);
        for (path, through_alias) in &found {
            self.narrow(path, *through_alias);
        }
        known
    }

    /// What `node` would narrow as a test ([`Narrowing::test`]) by itself, without adding it,
    /// and the names it reads (each may be a `const` [`Narrowing::test`] then follows): what a
    /// `const` initialized to it narrows when a test reads the `const` ([`Alias::Narrows`]).
    pub(super) fn narrows(&mut self, node: &Expression<'a>) -> (Vec<Path<'a>>, Vec<SymbolId>) {
        let reads = std::cell::RefCell::new(Vec::new());
        let mut found = Vec::new();
        self.walk_test(
            node,
            &|symbol| {
                reads.borrow_mut().push(symbol);
                Alias::None
            },
            &mut found,
        );
        let paths = found.into_iter().map(|(path, _)| path).collect();
        (paths, reads.into_inner())
    }

    /// [`Narrowing::test`]'s walk: each path `test` narrows into `found`, with whether it is
    /// narrowed through an alias. Each `const` once per [`Narrowing`], followed at most
    /// [`ALIASES`] deep (an alias of an alias of ...).
    fn walk_test<'b>(
        &mut self,
        test: &'b Expression<'a>,
        aliases: &dyn Fn(SymbolId) -> Alias<'b, 'a>,
        found: &mut Vec<(Path<'a>, bool)>,
    ) -> bool {
        /// What is left to read, with the aliases followed to reach it: an expression, or a name
        /// an alias's initializer reads.
        enum Pending<'b, 'a> {
            Expression(&'b Expression<'a>, usize),
            Name(SymbolId, usize),
        }
        self.reads.test = true;
        let mut pending = vec![Pending::Expression(test, 0)];
        let mut names: Vec<SymbolId> = Vec::new();
        while let Some(next) = pending.pop() {
            solid_kernel::work::tick();
            let depth = match next {
                Pending::Name(symbol, depth) => {
                    names.push(symbol);
                    depth
                }
                Pending::Expression(expression, depth) => {
                    self.reads.found.clear();
                    self.reads.compared.clear();
                    self.reads.visit_expression(expression);
                    self.collect(depth > 0, found);
                    names.extend(self.reads.found.iter().filter_map(|read| match read.root {
                        Root::Symbol(symbol) if read.members.is_empty() => Some(symbol),
                        _ => None,
                    }));
                    depth
                }
            };
            // Each name read, followed when it is a `const` that may hold a condition.
            for symbol in names.drain(..) {
                if self.followed.contains(&symbol) {
                    continue;
                }
                let alias = aliases(symbol);
                let (init, paths, reads) = match &alias {
                    Alias::None => continue,
                    Alias::Unknown => return false,
                    Alias::Init(init) => (Some(*init), &[][..], &[][..]),
                    Alias::Destructured { init, keys } => {
                        // `const { kind } = item`: as a test of `item.kind` (TypeScript's
                        // destructured discriminant); `init` as a test otherwise.
                        match keys.as_ref().zip(path(self.reads.cx, init)) {
                            Some((keys, mut member)) if !keys.is_empty() => {
                                member.members.extend(keys.iter().copied());
                                self.member(&member, true, found);
                                (None, &[][..], &[][..])
                            }
                            _ => (Some(*init), &[][..], &[][..]),
                        }
                    }
                    Alias::Narrows { paths, reads } => (None, *paths, *reads),
                };
                if depth == ALIASES {
                    return false;
                }
                self.followed.insert(symbol);
                pending.extend(init.map(|init| Pending::Expression(init, depth + 1)));
                found.extend(paths.iter().map(|path| (path.clone(), true)));
                pending.extend(reads.iter().map(|&read| Pending::Name(read, depth + 1)));
            }
        }
        true
    }

    /// What the expression [`Reads`] just read narrows, into `found`.
    fn collect(&self, through_alias: bool, found: &mut Vec<(Path<'a>, bool)>) {
        for path in &self.reads.found {
            self.member(path, through_alias, found);
        }
        // A member compared with a literal is a discriminant, on the props objects too.
        for path in &self.reads.compared {
            solid_kernel::work::tick();
            found.push((object(path), through_alias));
        }
    }

    /// What testing `path` narrows, into `found`: `path`, and the object holding it when it is
    /// a member that may tell that object apart (not a props object's, proven not a union).
    fn member(&self, path: &Path<'a>, through_alias: bool, found: &mut Vec<(Path<'a>, bool)>) {
        solid_kernel::work::tick();
        // `x !== undefined` narrows `x`, not `undefined`.
        if !(path.members.is_empty()
            && matches!(path.root, Root::Global("undefined" | "NaN" | "Infinity")))
        {
            found.push((path.clone(), through_alias));
        }
        if !path.members.is_empty()
            && !matches!(path.root, Root::Symbol(symbol)
                if path.members.len() == 1 && self.props.objects.binary_search(&symbol).is_ok())
        {
            found.push((object(path), through_alias));
        }
    }

    fn narrow(&mut self, path: &Path<'a>, through_alias: bool) {
        let cx = self.reads.cx;
        self.narrowed.insert(cx, path);
        if through_alias {
            self.aliased.insert(cx, path);
        }
    }

    /// Whether `node` reads what is narrowed ([`Narrowed::reads`]): a narrowed reference, a
    /// member of one or what holds one (`<C {...props} />`), or another local of the
    /// destructuring that declared a narrowed one.
    pub(super) fn reads(&mut self, node: &Expression<'a>) -> bool {
        let cx = self.reads.cx;
        self.reads.test = false;
        self.reads.found.clear();
        self.reads.visit_expression(node);
        let found = self
            .reads
            .found
            .iter()
            .any(|read| self.narrowed.reads(cx, read));
        self.reads.found.clear();
        found
    }
}

/// The object holding the member `path` reads (`path` has a member).
fn object<'a>(path: &Path<'a>) -> Path<'a> {
    Path {
        root: path.root,
        members: path.members[..path.members.len() - 1].to_vec(),
    }
}

/// A literal a discriminant is compared with: a string, number, boolean, `null` or `undefined`.
fn literal(node: &Expression<'_>) -> bool {
    match super::unwrap_ts(node) {
        Expression::StringLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_) => true,
        Expression::TemplateLiteral(template) => template.expressions.is_empty(),
        Expression::Identifier(identifier) => identifier.name == "undefined",
        Expression::UnaryExpression(unary) => {
            unary.operator == UnaryOperator::UnaryNegation
                && matches!(unary.argument, Expression::NumericLiteral(_))
        }
        _ => false,
    }
}

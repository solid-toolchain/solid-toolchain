//! Identity across edits: **anchors** and their **firewall** hashes.
//!
//! `NodeId`s and `SymbolId`s are renumbered by every parse, so nothing keyed by them survives an
//! edit. An anchor is a node the incremental layer keeps results for: a top-level statement
//! (`Item`), a function (`Function`: declarations, expressions, arrows, methods' functions) or a
//! JSX element or fragment (`Element`). Each gets, in one walk of the tree:
//!
//! - a **key**, stable across edits that do not restructure its ancestors: the parent's key, the
//!   kind, a name (a function's own name, else the binding, property, attribute or callee it is
//!   written for; an element's tag; an item's declared name or import source) and the ordinal
//!   among the parent's earlier anchors with the same kind and name. Position-free: an edit
//!   above an anchor shifts it without renaming it. An insertion renames only the later
//!   siblings that share the inserted anchor's kind and name;
//! - a **text hash**: its own source text, position-free;
//! - its **outward summary**: the multiset of the references written inside it to bindings
//!   declared outside it, each with its name and syntactic role (reference flags and the kinds
//!   of the three enclosing nodes), plus its header (a function's text before its body, an
//!   element's tag);
//! - its **context hash** `ctx`: up its ancestor chain to its item, each ancestor's own text
//!   with every other child anchor replaced by that child's outward summary and this one by a
//!   hole (the *skeleton with a hole*);
//! - its **module-binding hash** `module_refs`: for every reference inside it to a module-level
//!   or global binding, the binding's name, role, whether its item comes before, and the
//!   declaring item's transitive signature (the item's skeleton, every role of every binding it
//!   declares, and the signatures of the items it references, closed over cycles).
//!
//! The claim the incremental layer rests on (checked by the equivalence fuzzer, not proved): a
//! rule's results at an anchor, and the projections of the facts onto it, are a function of
//! its text hash, `ctx`, `module_refs`, the module flags ([`Anchors::module_flags`]: imports,
//! directives, pragma comments, `eval`/`with`) and the exact per-anchor projections the
//! database adds (server-only code, re-rendered components). An edit inside a function body
//! that does not change what it references outside itself leaves every other anchor's hashes
//! unchanged.
//!
//! Cost: one walk (oxc's visitor, which recurses as the parser did; this module keeps its own
//! state on explicit stacks), then passes over the anchor list and the reference list: O(n) in
//! the file, the strongly connected components included (iterative Tarjan). Nothing is
//! quadratic in nesting: outward and module-binding sums use subtree sums with the declaring
//! anchor subtracted (difference arrays), and the skeleton with a hole is the parent's
//! polynomial hash with one term swapped.

use oxc_ast::AstKind;
use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::node::NodeId;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;
use xxhash_rust::xxh3::xxh3_64;

/// An anchor's stable key.
pub type Key = u64;

/// No anchor: the module itself.
pub const ROOT: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Item,
    Function,
    Element,
}

#[derive(Clone, Debug)]
pub struct Anchor {
    pub key: Key,
    pub kind: Kind,
    pub span: Span,
    /// The parent anchor's index, or [`ROOT`].
    pub parent: u32,
    /// The index of its last descendant (pre-order): its subtree is `index..=last`.
    pub last: u32,
    /// Its top-level item's index.
    pub item: u32,
    /// This parse's node.
    pub node: NodeId,
    /// Its own text, position-free.
    pub text: u64,
    /// Ancestors' skeletons with a hole here.
    pub ctx: u64,
    /// Its references to module-level and global bindings, with their items' signatures.
    pub module_refs: u64,
    /// Its outward summary (header and outward references).
    pub summary: u64,
    /// A function's own binding (`function f`, `const f = () => …`): every reference to it,
    /// with its role (who calls, renders or passes it on: escape and rendering facts).
    pub inbound: u64,
}

impl Anchor {
    /// The firewall: what the anchor's results may depend on besides its text, without the
    /// database's exact projections.
    pub fn context(&self) -> u64 {
        mix(mix3(self.ctx, self.module_refs, self.text), self.inbound)
    }
}

/// Every anchor of a module, in pre-order (parents before children, siblings in source order).
#[derive(Debug, Default)]
pub struct Anchors {
    pub list: Vec<Anchor>,
    pub by_key: FxHashMap<Key, u32>,
    /// Imports, directives, pragma comments, `eval`/`with`: read by every anchor.
    pub module_flags: u64,
}

impl Anchors {
    /// Builds the anchors of `program` (`source` its text, `scoping` its scopes).
    pub fn build(program: &Program<'_>, source: &str, scoping: &Scoping) -> Self {
        let mut walk = Walk {
            source,
            scoping,
            nodes: Vec::new(),
            open: Vec::new(),
            ordinals: vec![FxHashMap::default()],
            anchors: Vec::new(),
            headers: Vec::new(),
            bindings: Vec::new(),
            refs: Vec::new(),
            declared: vec![ROOT; scoping.symbols_len()],
            opaque: false,
            imports: Vec::new(),
        };
        walk.visit_program(program);
        let Walk {
            mut anchors,
            headers,
            bindings,
            mut refs,
            declared,
            opaque,
            imports,
            ..
        } = walk;
        let mut flags = Vec::with_capacity(imports.len() + 8);
        flags.push(opaque as u64);
        // A file without import or export is a classic script: every fact turns opaque.
        flags.push(program.body.iter().any(Statement::is_module_declaration) as u64);
        flags.extend(imports);
        for directive in &program.directives {
            flags.push(hash_str(directive.span.source_text(source)));
        }
        if let Some(hashbang) = &program.hashbang {
            flags.push(hash_str(hashbang.span.source_text(source)));
        }
        for comment in &program.comments {
            let text = comment.span.source_text(source);
            if text.contains('@') || text.contains("#__") {
                flags.push(hash_str(text));
            }
        }
        let module_flags = hash_u64s(&flags);
        // Which symbols live in the module's own scope (declared by an item, referenced from
        // any item): their declaring item is not a lexical ancestor of their references.
        let root = scoping.root_scope_id();
        let module_level: Vec<bool> = (0..scoping.symbols_len())
            .map(|index| scoping.symbol_scope_id(SymbolId::from_usize(index)) == root)
            .collect();
        // Per symbol, what other declarations can change about it: its flags and how many
        // times it is redeclared (a duplicate `const`, a `var` twice).
        let symbol_shape: Vec<u64> = (0..scoping.symbols_len())
            .map(|index| {
                let symbol = SymbolId::from_usize(index);
                mix(
                    scoping.symbol_flags(symbol).bits() as u64,
                    scoping.symbol_redeclarations(symbol).len() as u64,
                )
            })
            .collect();
        for reference in &mut refs {
            if let Some(symbol) = reference.symbol {
                reference.shape = mix(reference.shape, symbol_shape[symbol.index()]);
            }
        }
        finish(
            &mut anchors,
            &headers,
            &bindings,
            &refs,
            &declared,
            &module_level,
            &symbol_shape,
            source,
        );
        let by_key = anchors
            .iter()
            .enumerate()
            .map(|(index, anchor)| (anchor.key, index as u32))
            .collect();
        Self {
            list: anchors,
            by_key,
            module_flags,
        }
    }

    /// The innermost anchor whose span holds `span` (the deepest one when spans are equal).
    pub fn innermost(&self, span: Span) -> Option<u32> {
        // Pre-order sorts by start, parents first on equal starts: the last anchor starting at or
        // before `span` is the deepest candidate; walk up to the first that holds it.
        let mut index = self
            .list
            .partition_point(|anchor| anchor.span.start <= span.start);
        if index == 0 {
            return None;
        }
        index -= 1;
        let mut current = index as u32;
        loop {
            let anchor = &self.list[current as usize];
            if anchor.span.start <= span.start && span.end <= anchor.span.end {
                return Some(current);
            }
            if anchor.parent == ROOT {
                return None;
            }
            current = anchor.parent;
        }
    }
}

/// One reference, as the walk found it.
struct Ref {
    /// Innermost anchor holding it.
    at: u32,
    symbol: Option<SymbolId>,
    /// Name and role.
    shape: u64,
    /// A read of an import: it cannot change what the import is for any other reader, so it
    /// stays out of the importing item's signature (else one more `createSignal(…)` anywhere
    /// would reach every reader of `createSignal`).
    quiet: bool,
}

struct Walk<'s, 'a> {
    source: &'s str,
    scoping: &'s Scoping,
    nodes: Vec<AstKind<'a>>,
    open: Vec<u32>,
    /// Per open parent (index 0: the module), the count of children by (kind, name).
    ordinals: Vec<FxHashMap<(Kind, u64), u32>>,
    anchors: Vec<Anchor>,
    /// Per anchor: its header's hash.
    headers: Vec<u64>,
    /// Per anchor: a function's own binding.
    bindings: Vec<Option<SymbolId>>,
    refs: Vec<Ref>,
    /// Per symbol: the anchor its declaration belongs to.
    declared: Vec<u32>,
    opaque: bool,
    imports: Vec<u64>,
}

impl<'a> Walk<'_, 'a> {
    fn text(&self, span: Span) -> &str {
        &self.source[span.start as usize..span.end as usize]
    }

    fn top(&self) -> u32 {
        self.open.last().copied().unwrap_or(ROOT)
    }

    fn open(&mut self, kind: Kind, name: u64, span: Span, node: NodeId, header: u64) {
        let parent = self.top();
        let parent_key = if parent == ROOT {
            0x5eed
        } else {
            self.anchors[parent as usize].key
        };
        let ordinal = {
            let counts = self.ordinals.last_mut().expect("module level");
            let count = counts.entry((kind, name)).or_insert(0);
            *count += 1;
            *count
        };
        let key = mix(mix3(parent_key, kind as u64 + 1, name), ordinal as u64);
        let index = self.anchors.len() as u32;
        let item = if parent == ROOT {
            index
        } else {
            self.anchors[parent as usize].item
        };
        self.anchors.push(Anchor {
            key,
            kind,
            span,
            parent,
            last: index,
            item,
            node,
            text: 0,
            ctx: 0,
            module_refs: 0,
            summary: 0,
            inbound: 0,
        });
        self.headers.push(header);
        self.bindings.push(None);
        self.open.push(index);
        self.ordinals.push(FxHashMap::default());
    }

    fn close(&mut self) {
        let index = self.open.pop().expect("open anchor");
        self.ordinals.pop();
        self.anchors[index as usize].last = (self.anchors.len() - 1) as u32;
    }

    /// The node `depth` levels up from the current one (0: the parent of the node being entered),
    /// past parentheses and TypeScript wrappers.
    fn ancestor(&self, depth: usize) -> Option<AstKind<'a>> {
        let mut seen = 0;
        for kind in self.nodes.iter().rev() {
            if matches!(
                kind,
                AstKind::ParenthesizedExpression(_)
                    | AstKind::TSAsExpression(_)
                    | AstKind::TSSatisfiesExpression(_)
                    | AstKind::TSNonNullExpression(_)
                    | AstKind::TSTypeAssertion(_)
            ) {
                continue;
            }
            if seen == depth {
                return Some(*kind);
            }
            seen += 1;
        }
        None
    }

    /// The name a function is written for when it has none of its own.
    fn context_name(&self) -> u64 {
        let Some(parent) = self.ancestor(0) else {
            return 0;
        };
        match parent {
            AstKind::VariableDeclarator(declarator) => match &declarator.id {
                BindingPattern::BindingIdentifier(id) => mix(1, hash_str(&id.name)),
                _ => 2,
            },
            AstKind::ObjectProperty(property) => mix(3, self.key_name(&property.key)),
            AstKind::MethodDefinition(method) => mix(4, self.key_name(&method.key)),
            AstKind::PropertyDefinition(property) => mix(5, self.key_name(&property.key)),
            AstKind::CallExpression(call) => mix(6, self.callee_name(&call.callee)),
            AstKind::NewExpression(call) => mix(7, self.callee_name(&call.callee)),
            AstKind::ExportDefaultDeclaration(_) => 8,
            AstKind::AssignmentExpression(assignment) => {
                mix(9, hash_str(self.text(assignment.left.span())))
            }
            AstKind::JSXExpressionContainer(_) => match self.ancestor(1) {
                Some(AstKind::JSXAttribute(attribute)) => {
                    mix(10, hash_str(self.text(attribute.name.span())))
                }
                _ => 11,
            },
            _ => mix(12, parent.ty() as u64),
        }
    }

    /// The binding a function expression initializes (`const f = () => …`).
    fn declarator_binding(&self) -> Option<SymbolId> {
        match self.ancestor(0)? {
            AstKind::VariableDeclarator(declarator) => match &declarator.id {
                BindingPattern::BindingIdentifier(id) => id.symbol_id.get(),
                _ => None,
            },
            _ => None,
        }
    }

    fn key_name(&self, key: &PropertyKey<'_>) -> u64 {
        match key {
            PropertyKey::StaticIdentifier(id) => hash_str(&id.name),
            PropertyKey::PrivateIdentifier(id) => hash_str(&id.name),
            _ => hash_str(self.text(key.span())),
        }
    }

    fn callee_name(&self, callee: &Expression<'_>) -> u64 {
        match callee {
            Expression::Identifier(id) => hash_str(&id.name),
            Expression::StaticMemberExpression(member) => hash_str(self.text(member.span)),
            _ => 13,
        }
    }

    fn item_name(&self, statement: &Statement<'_>) -> u64 {
        let declared = |declaration: &Declaration<'_>| -> u64 {
            match declaration {
                Declaration::VariableDeclaration(variables) => variables
                    .declarations
                    .first()
                    .map_or(0, |declarator| hash_str(self.text(declarator.id.span()))),
                Declaration::FunctionDeclaration(function) => {
                    function.id.as_ref().map_or(0, |id| hash_str(&id.name))
                }
                Declaration::ClassDeclaration(class) => {
                    class.id.as_ref().map_or(0, |id| hash_str(&id.name))
                }
                _ => hash_str(
                    self.text(declaration.span())
                        .split(['{', '='])
                        .next()
                        .unwrap_or(""),
                ),
            }
        };
        let kind = 100 + statement_tag(statement);
        let name = match statement {
            Statement::ImportDeclaration(import) => hash_str(self.text(import.source.span)),
            Statement::ExportDeclaration(export) => declared(&export.declaration),
            Statement::ExportNamedDeclaration(export) => hash_str(self.text(export.span)),
            Statement::ExportFromDeclaration(export) => hash_str(self.text(export.source.span)),
            Statement::ExportAllDeclaration(export) => hash_str(self.text(export.source.span)),
            Statement::ExportDefaultDeclaration(_) => 1,
            Statement::VariableDeclaration(variables) => variables
                .declarations
                .first()
                .map_or(0, |declarator| hash_str(self.text(declarator.id.span()))),
            Statement::FunctionDeclaration(function) => {
                function.id.as_ref().map_or(0, |id| hash_str(&id.name))
            }
            Statement::ClassDeclaration(class) => {
                class.id.as_ref().map_or(0, |id| hash_str(&id.name))
            }
            Statement::ExpressionStatement(expression) => match &expression.expression {
                Expression::CallExpression(call) => self.callee_name(&call.callee),
                _ => 0,
            },
            _ => 0,
        };
        mix(kind, name)
    }

    fn reference(&mut self, id: &IdentifierReference<'a>) {
        if id.name == "eval" {
            self.opaque = true;
        }
        let (symbol, flags, quiet) = match id.reference_id.get() {
            Some(reference) => {
                let reference = self.scoping.get_reference(reference);
                let symbol = reference.symbol_id();
                let quiet = !reference.flags().is_write()
                    && symbol.is_some_and(|symbol| self.scoping.symbol_flags(symbol).is_import());
                (symbol, reference.flags().bits() as u64, quiet)
            }
            None => (None, 0, false),
        };
        let mut role = flags;
        for depth in 0..3 {
            match self.ancestor(depth) {
                Some(kind) => {
                    role = mix(role, kind.ty() as u64);
                    if let AstKind::JSXAttribute(attribute) = kind {
                        role = mix(role, hash_str(self.text(attribute.name.span())));
                    }
                }
                None => break,
            }
        }
        self.refs.push(Ref {
            at: self.top(),
            symbol,
            shape: mix(hash_str(&id.name), role),
            quiet,
        });
    }

    fn binding(&mut self, id: &BindingIdentifier<'a>) {
        let Some(symbol) = id.symbol_id.get() else {
            return;
        };
        let mut anchor = self.top();
        // A function declaration's name belongs to the scope around it.
        if let (Some(AstKind::Function(function)), true) = (self.nodes.last(), anchor != ROOT)
            && function.is_declaration()
            && self.anchors[anchor as usize].node == function.node_id()
        {
            anchor = self.anchors[anchor as usize].parent;
        }
        if let Some(slot) = self.declared.get_mut(symbol.index()) {
            *slot = anchor;
        }
    }
}

fn statement_tag(statement: &Statement<'_>) -> u64 {
    // A small stable tag per statement kind (the discriminant's order is not an API).
    match statement {
        Statement::ImportDeclaration(_) => 1,
        Statement::ExportNamedDeclaration(_) => 2,
        Statement::ExportDeclaration(_) => 10,
        Statement::ExportFromDeclaration(_) => 11,
        Statement::ExportDefaultDeclaration(_) => 3,
        Statement::ExportAllDeclaration(_) => 4,
        Statement::VariableDeclaration(_) => 5,
        Statement::FunctionDeclaration(_) => 6,
        Statement::ClassDeclaration(_) => 7,
        Statement::ExpressionStatement(_) => 8,
        _ => 9,
    }
}

impl<'a> Visit<'a> for Walk<'_, 'a> {
    fn visit_program(&mut self, program: &Program<'a>) {
        // The module's statements are the items; walked one by one so each is an anchor.
        for statement in &program.body {
            let name = self.item_name(statement);
            let node = statement_node(statement);
            self.open(Kind::Item, name, statement.span(), node, 0);
            if let Statement::ImportDeclaration(import) = statement {
                self.imports.push(hash_str(self.text(import.span)));
            }
            self.visit_statement(statement);
            self.close();
        }
    }

    fn enter_node(&mut self, kind: AstKind<'a>) {
        match kind {
            AstKind::Function(function) => {
                let name = match &function.id {
                    Some(id) => mix(20, hash_str(&id.name)),
                    None => self.context_name(),
                };
                let header_end = function
                    .body
                    .as_ref()
                    .map_or(function.span.end, |body| body.span.start);
                let header = hash_str(self.text(Span::new(function.span.start, header_end)));
                let binding = match &function.id {
                    Some(id) => id.symbol_id.get(),
                    None => self.declarator_binding(),
                };
                self.open(
                    Kind::Function,
                    name,
                    function.span,
                    function.node_id(),
                    header,
                );
                *self.bindings.last_mut().expect("opened") = binding;
            }
            AstKind::ArrowFunctionExpression(arrow) => {
                let name = self.context_name();
                let header =
                    hash_str(self.text(Span::new(arrow.span.start, arrow.body.span().start)));
                let binding = self.declarator_binding();
                self.open(Kind::Function, name, arrow.span, arrow.node_id(), header);
                *self.bindings.last_mut().expect("opened") = binding;
            }
            AstKind::JSXElement(element) => {
                let tag = hash_str(self.text(element.opening_element.name.span()));
                self.open(Kind::Element, tag, element.span, element.node_id(), tag);
            }
            AstKind::JSXFragment(fragment) => {
                self.open(
                    Kind::Element,
                    0xf7a9,
                    fragment.span,
                    fragment.node_id(),
                    0xf7a9,
                );
            }
            AstKind::IdentifierReference(id) => self.reference(id),
            AstKind::BindingIdentifier(id) => self.binding(id),
            AstKind::WithStatement(_) => self.opaque = true,
            _ => {}
        }
        self.nodes.push(kind);
    }

    fn leave_node(&mut self, kind: AstKind<'a>) {
        self.nodes.pop();
        if matches!(
            kind,
            AstKind::Function(_)
                | AstKind::ArrowFunctionExpression(_)
                | AstKind::JSXElement(_)
                | AstKind::JSXFragment(_)
        ) {
            self.close();
        }
    }

    // Type-only syntax holds no runtime reference the rules read, but its identifiers are
    // still references to bindings (a type alias, an imported type): kept, the default walk.
    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        walk::walk_jsx_element(self, element);
    }
}

fn statement_node(statement: &Statement<'_>) -> NodeId {
    use oxc_ast::ast::Statement as S;
    match statement {
        S::FunctionDeclaration(function) => function.node_id(),
        S::VariableDeclaration(variables) => variables.node_id(),
        S::ImportDeclaration(import) => import.node_id(),
        S::ExportNamedDeclaration(export) => export.node_id(),
        S::ExportDeclaration(export) => export.node_id(),
        S::ExportDefaultDeclaration(export) => export.node_id(),
        S::ExpressionStatement(expression) => expression.node_id(),
        _ => NodeId::DUMMY,
    }
}

/// The passes after the walk: outward summaries, skeletons, contexts, item signatures and
/// module references. All linear (see the module documentation).
fn finish(
    anchors: &mut [Anchor],
    headers: &[u64],
    bindings: &[Option<SymbolId>],
    refs: &[Ref],
    declared: &[u32],
    module_level: &[bool],
    symbol_shape: &[u64],
    source: &str,
) {
    let n = anchors.len();

    let is_within = |outer: u32, inner: u32| -> bool {
        outer != ROOT && inner != ROOT && outer <= inner && inner <= anchors[outer as usize].last
    };
    // Per reference: the anchor whose scope declares its binding (ROOT: the module's scope or
    // a global), and for a module-level binding the item that declares it.
    let mut declared_at: Vec<u32> = Vec::with_capacity(refs.len());
    let mut declaring_item: Vec<u32> = Vec::with_capacity(refs.len());
    for reference in refs {
        let anchor = reference
            .symbol
            .and_then(|symbol| declared.get(symbol.index()).copied())
            .unwrap_or(ROOT);
        let module = reference
            .symbol
            .is_some_and(|symbol| module_level.get(symbol.index()).copied().unwrap_or(false));
        if module && anchor != ROOT {
            declared_at.push(ROOT);
            declaring_item.push(anchors[anchor as usize].item);
        } else if anchor == ROOT || is_within(anchor, reference.at) {
            // Lexical scoping puts the declaration around the reference; anything else
            // (an unusual hoist) counts as global, which only widens the summaries.
            declared_at.push(anchor);
            declaring_item.push(ROOT);
        } else {
            declared_at.push(ROOT);
            declaring_item.push(ROOT);
        }
    }

    // Inbound: every reference to a function's own binding, with whether it comes before the
    // declaration (a read in the temporal dead zone changes how the function escapes).
    let mut by_symbol = vec![0u64; declared.len()];
    for reference in refs {
        let Some(symbol) = reference.symbol else {
            continue;
        };
        let Some(&decl) = declared.get(symbol.index()) else {
            continue;
        };
        let order = if decl == ROOT || reference.at == ROOT {
            0
        } else {
            let (from, to) = if module_level[symbol.index()] {
                (
                    anchors[reference.at as usize].item,
                    anchors[decl as usize].item,
                )
            } else {
                (reference.at, decl)
            };
            1 + from.cmp(&to) as i64 as u64
        };
        let slot = &mut by_symbol[symbol.index()];
        *slot = slot.wrapping_add(spread(mix(reference.shape, order)));
    }
    for (anchor, binding) in anchors.iter_mut().zip(bindings) {
        if let Some(symbol) = binding
            && let Some(sum) = by_symbol.get(symbol.index())
        {
            anchor.inbound = mix3(0x1b, *sum, symbol_shape[symbol.index()]);
        }
    }

    // Outward summaries: + at the reference's anchor, − at the declaring anchor, subtree sums.
    let mut outward = vec![0u64; n];
    for (reference, &decl) in refs.iter().zip(&declared_at) {
        if reference.at == ROOT {
            continue;
        }
        let element = spread(reference.shape);
        outward[reference.at as usize] = outward[reference.at as usize].wrapping_add(element);
        if decl != ROOT {
            outward[decl as usize] = outward[decl as usize].wrapping_sub(element);
        }
    }
    subtree_sums(anchors, &mut outward);
    for (index, anchor) in anchors.iter_mut().enumerate() {
        anchor.summary = mix3(anchor.kind as u64 + 1, headers[index], outward[index]);
    }

    // Skeletons: each anchor's own text with its children replaced by their summaries, as a
    // polynomial hash; `hole[child]` is the parent's skeleton with that child's term swapped
    // for a hole.
    const BASE: u64 = 0x100_0000_01b3;
    const HOLE: u64 = 0x6f6c_655f_686f_6c65;
    let mut skeleton = vec![0u64; n];
    let mut hole = vec![0u64; n];
    let mut children: Vec<u32> = Vec::new();
    let mut terms: Vec<u64> = Vec::new();
    // In reverse pre-order: children before parents, so each anchor's text hash is built from
    // its gaps and its children's text hashes (every byte hashed once: linear, not
    // size × depth).
    for parent in (0..n).rev() {
        children.clear();
        let mut child = parent + 1;
        while child <= anchors[parent].last as usize {
            children.push(child as u32);
            child = anchors[child].last as usize + 1;
        }
        terms.clear();
        let mut cursor = anchors[parent].span.start;
        for &child in &children {
            let span = anchors[child as usize].span;
            terms.push(hash_str(&source[cursor as usize..span.start as usize]));
            terms.push(anchors[child as usize].summary);
            cursor = span.end;
        }
        terms.push(hash_str(
            &source[cursor as usize..anchors[parent].span.end as usize],
        ));
        // H = Σ terms[j]·BASE^(m−1−j), by Horner; the powers again for the holes.
        let mut hash = 0u64;
        for &term in &terms {
            hash = hash.wrapping_mul(BASE).wrapping_add(term);
        }
        skeleton[parent] = hash;
        let mut text = 0x7e47u64;
        for (j, &term) in terms.iter().enumerate() {
            let term = if j % 2 == 1 {
                anchors[children[j / 2] as usize].text
            } else {
                term
            };
            text = text.wrapping_mul(BASE).wrapping_add(spread(term));
        }
        anchors[parent].text = mix(text, terms.len() as u64);
        let m = terms.len();
        let mut power = 1u64; // BASE^(m−1−j), from the last term back
        for j in (0..m).rev() {
            if j % 2 == 1 {
                let child = children[j / 2] as usize;
                hole[child] = hash.wrapping_add(HOLE.wrapping_sub(terms[j]).wrapping_mul(power));
            }
            power = power.wrapping_mul(BASE);
        }
    }

    // Item signatures: each item's skeleton and the roles of the bindings it declares, closed
    // transitively over the items its references reach.
    let items: Vec<u32> = (0..n as u32)
        .filter(|&index| anchors[index as usize].parent == ROOT)
        .collect();
    let mut item_slot = vec![u32::MAX; n];
    for (slot, &item) in items.iter().enumerate() {
        item_slot[item as usize] = slot as u32;
    }
    let mut roles = vec![0u64; items.len()];
    let mut edges: Vec<(u32, u32)> = Vec::new();
    for (reference, &item) in refs.iter().zip(&declaring_item) {
        if item == ROOT {
            continue;
        }
        let target = item_slot[item as usize];
        if !reference.quiet {
            roles[target as usize] = roles[target as usize].wrapping_add(spread(reference.shape));
        }
        if reference.at != ROOT {
            let from = item_slot[anchors[reference.at as usize].item as usize];
            if from != target {
                edges.push((from, target));
            }
        }
    }
    edges.sort_unstable();
    edges.dedup();
    let own: Vec<u64> = items
        .iter()
        .enumerate()
        .map(|(slot, &item)| mix(skeleton[item as usize], roles[slot]))
        .collect();
    let signature = transitive_signatures(&own, &edges);

    // Module references: + at the reference's anchor, − at the declaring item, subtree sums.
    let mut module_refs = vec![0u64; n];
    for ((reference, &decl), &item) in refs.iter().zip(&declared_at).zip(&declaring_item) {
        if reference.at == ROOT || decl != ROOT {
            continue;
        }
        let at_item = anchors[reference.at as usize].item;
        let binding = if item == ROOT {
            0x610b
        } else {
            let order = match item.cmp(&at_item) {
                std::cmp::Ordering::Less => 1,
                std::cmp::Ordering::Equal => 2,
                std::cmp::Ordering::Greater => 3,
            };
            mix(signature[item_slot[item as usize] as usize], order)
        };
        let element = spread(mix(reference.shape, binding));
        module_refs[reference.at as usize] =
            module_refs[reference.at as usize].wrapping_add(element);
    }
    // An anchor's own module references (in its own text, not its children's): part of its
    // children's context (`setX(callback)`: the callback's facts read how `setX` resolves).
    let own_module = module_refs.clone();
    for index in 0..n {
        let parent = anchors[index].parent;
        anchors[index].ctx = if parent == ROOT {
            0x17e3
        } else {
            mix3(
                anchors[parent as usize].ctx,
                hole[index],
                own_module[parent as usize],
            )
        };
    }
    subtree_sums(anchors, &mut module_refs);
    for (index, anchor) in anchors.iter_mut().enumerate() {
        anchor.module_refs = module_refs[index];
    }
}

/// `values[i]` += the values of `i`'s descendants (children follow parents in pre-order).
fn subtree_sums(anchors: &[Anchor], values: &mut [u64]) {
    for index in (0..anchors.len()).rev() {
        let parent = anchors[index].parent;
        if parent != ROOT {
            values[parent as usize] = values[parent as usize].wrapping_add(values[index]);
        }
    }
}

/// Each node's signature: its own hash with every node it reaches, strongly connected
/// components hashed together (iterative Tarjan: components come out successors first).
fn transitive_signatures(own: &[u64], edges: &[(u32, u32)]) -> Vec<u64> {
    let n = own.len();
    let mut start = vec![0usize; n + 1];
    for &(from, _) in edges {
        start[from as usize + 1] += 1;
    }
    for index in 0..n {
        start[index + 1] += start[index];
    }
    let targets: Vec<u32> = edges.iter().map(|&(_, to)| to).collect();
    const UNSEEN: u32 = u32::MAX;
    let mut order = vec![UNSEEN; n];
    let mut low = vec![0u32; n];
    let mut on_stack = vec![false; n];
    let mut component = vec![UNSEEN; n];
    let mut stack: Vec<u32> = Vec::new();
    let mut signature = vec![0u64; n];
    let mut counter = 0u32;
    let mut components = 0u32;
    let mut call: Vec<(u32, usize)> = Vec::new();
    for root in 0..n as u32 {
        if order[root as usize] != UNSEEN {
            continue;
        }
        call.push((root, start[root as usize]));
        order[root as usize] = counter;
        low[root as usize] = counter;
        counter += 1;
        stack.push(root);
        on_stack[root as usize] = true;
        while let Some(&mut (node, ref mut next)) = call.last_mut() {
            if *next < start[node as usize + 1] {
                let to = targets[*next];
                *next += 1;
                if order[to as usize] == UNSEEN {
                    order[to as usize] = counter;
                    low[to as usize] = counter;
                    counter += 1;
                    stack.push(to);
                    on_stack[to as usize] = true;
                    call.push((to, start[to as usize]));
                } else if on_stack[to as usize] {
                    low[node as usize] = low[node as usize].min(order[to as usize]);
                }
                continue;
            }
            call.pop();
            if let Some(&(parent, _)) = call.last() {
                low[parent as usize] = low[parent as usize].min(low[node as usize]);
            }
            if low[node as usize] == order[node as usize] {
                let mut members = Vec::new();
                loop {
                    let member = stack.pop().expect("tarjan stack");
                    on_stack[member as usize] = false;
                    component[member as usize] = components;
                    members.push(member);
                    if member == node {
                        break;
                    }
                }
                // Successor components are done: their signatures are final.
                let mut parts: Vec<u64> = members.iter().map(|&m| own[m as usize]).collect();
                parts.sort_unstable();
                let mut reached: Vec<u64> = Vec::new();
                for &member in &members {
                    for &to in &targets[start[member as usize]..start[member as usize + 1]] {
                        if component[to as usize] != components {
                            reached.push(signature[to as usize]);
                        }
                    }
                }
                reached.sort_unstable();
                reached.dedup();
                parts.push(0x5c);
                parts.extend(reached);
                let hash = hash_u64s(&parts);
                for &member in &members {
                    signature[member as usize] = hash;
                }
                components += 1;
            }
        }
    }
    signature
}

#[cfg(test)]
thread_local! {
    /// Bytes hashed by [`hash_str`] (the linearity tests' deterministic count).
    pub(crate) static HASHED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

pub(crate) fn hash_str(text: &str) -> u64 {
    #[cfg(test)]
    HASHED.with(|hashed| hashed.set(hashed.get() + text.len() as u64));
    xxh3_64(text.as_bytes())
}

pub(crate) fn hash_u64s(values: &[u64]) -> u64 {
    let mut bytes = Vec::with_capacity(values.len() * 8);
    for value in values {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    xxh3_64(&bytes)
}

/// A bijective mixer (splitmix64's finalizer): multiset sums of mixed values do not cancel
/// by structure.
pub(crate) fn spread(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

pub(crate) fn mix(a: u64, b: u64) -> u64 {
    spread(a.rotate_left(23) ^ spread(b))
}

pub(crate) fn mix3(a: u64, b: u64, c: u64) -> u64 {
    mix(mix(a, b), c)
}

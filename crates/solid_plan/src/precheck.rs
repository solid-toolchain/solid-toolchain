//! A syntactic pass that runs before any analysis: it raises the compile errors that need no
//! facts, and reports what an output mode may refuse on syntax alone ([`Prechecked`]). A module
//! that fails costs a parse and this walk, not an analysis.
//!
//! The errors are syntactic: a member tag that does not start with a value (`<class.v>`),
//! which no mode can write as an expression, an `import` or `export` outside the module top,
//! which oxc parses but which is not JavaScript ([`MODULE_DECLARATION_POSITION`]), and a
//! component `ref` that is an optional chain with no assignment ([`REF_OPTIONAL_TARGET`]).

use oxc_ast::ast::*;
use oxc_ast_visit::Visit;
use oxc_span::{GetSpan, Span};
use solid_kernel::{Diagnostic, Edit, Suggestion};
use solid_syntax::Module;
use solid_syntax::tokens::{EntryId, EntryKind, Kind, Tokens};

/// The code of the compile error for an `import` or `export` declaration in a block, a function
/// body, a label's or a branch's body: anywhere but the program's list or a TypeScript module
/// block's. Public surface.
pub const MODULE_DECLARATION_POSITION: &str = "solid/module-declaration-position";

/// The code of the compile error for a component `ref` whose value is an optional chain other
/// than `object?.property` (`ref={a?.[k]}`, `ref={a.b?.c}`, `ref={a?.b.c}`, `ref={a?.()}`):
/// no assignment exists for it, and Babel drops such a prop without a word. `ref={a?.b}` keeps
/// Babel's `!!a && (a.b = r$)`, and a native element applies any chain when it is callable.
/// Public surface.
pub const REF_OPTIONAL_TARGET: &str = "solid/ref-optional-target";

/// What the walk saw that an output mode may refuse on syntax alone: nothing today (the DOM's
/// boolean textarea value was the last).
#[derive(Debug, Default)]
pub struct Prechecked {}

/// The first compile error the walk finds, or what it saw: the first member tag that does not
/// start with a value, module declaration outside the module top, or component ref with no
/// assignment.
pub fn precheck(module: &Module<'_>) -> Result<Prechecked, Diagnostic> {
    let mut check = Precheck::new(module.source());
    check.visit_program(&module.program);
    match check.error {
        // The fixes read the token table, built here only: a compile without this error
        // never lays it out.
        Some(error) => Err(match check.fix {
            Some(Fix::Export(export)) => {
                let suggestion = module.tokens().and_then(|tokens| export.suggestion(tokens));
                error.with_suggestion(suggestion)
            }
            Some(Fix::Import(import)) => {
                let suggestion = module
                    .tokens()
                    .and_then(|tokens| import.suggestion(&module.program, module.source(), tokens));
                error.with_suggestion(suggestion)
            }
            None => error,
        }),
        None => Ok(check.seen),
    }
}

/// The compile error for the first member tag that does not start with a value (`<class.v>`),
/// for passes that print JSX without running [`precheck`] (refresh keeps JSX as written).
pub fn member_tag_error(module: &Module<'_>) -> Option<Diagnostic> {
    struct MemberTags<'s>(Precheck<'s>);
    impl<'a> Visit<'a> for MemberTags<'_> {
        fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
            solid_kernel::work::tick();
        }

        fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
            if self.0.error.is_none() {
                self.0.member_tag(&element.opening_element.name);
                oxc_ast_visit::walk::walk_jsx_element(self, element);
            }
        }
    }
    let mut check = MemberTags(Precheck::new(module.source()));
    check.visit_program(&module.program);
    check.0.error
}

struct Precheck<'s> {
    source: &'s str,
    /// How many statement lists the walk is inside.
    lists: u32,
    /// The next list walked is a TypeScript module block's.
    module_block: bool,
    /// The next statement walked is an item of the program's or a module block's list.
    module_item: bool,
    /// The next statement walked is an item of a statement list (not a label's or a branch's
    /// body).
    list_item: bool,
    error: Option<Diagnostic>,
    /// The declaration the error is about, when it has a fix: built after the walk, from the
    /// module's token table (and, for an import, the whole program).
    fix: Option<Fix>,
    seen: Prechecked,
}

impl<'s> Precheck<'s> {
    fn new(source: &'s str) -> Self {
        Self {
            source,
            lists: 0,
            module_block: false,
            module_item: false,
            list_item: false,
            error: None,
            fix: None,
            seen: Prechecked::default(),
        }
    }

    /// The `solid/module-declaration-position` error for `statement`, with its fix where one
    /// is mechanical: an `export` of a declaration in a statement list loses its `export`
    /// (the declaration stays where it is, local to its block); an `import` moves to the module
    /// top ([`MisplacedImport`]). Other exports (`export default`, `export { a }`, `export *`)
    /// have no fix that keeps what the code says.
    fn module_declaration(&mut self, statement: &Statement<'_>, list_item: bool) -> Diagnostic {
        let span = statement.span();
        let error = Diagnostic::error(
            MODULE_DECLARATION_POSITION,
            span,
            "import and export declarations are only allowed at the top level of a module",
        );
        match statement {
            Statement::ExportDeclaration(export) if list_item => {
                let local = Some(&export.declaration).filter(|declaration| match declaration {
                    Declaration::VariableDeclaration(variable) => !variable.declare,
                    Declaration::FunctionDeclaration(function) => !function.declare,
                    Declaration::ClassDeclaration(class) => {
                        !class.declare && class.decorators.is_empty()
                    }
                    _ => false,
                });
                if let Some(declaration) = local {
                    self.fix = Some(Fix::Export(MisplacedExport {
                        span,
                        declaration: declaration.span().start,
                    }));
                }
                error
            }
            Statement::ImportDeclaration(import) => {
                self.fix = Some(Fix::Import(MisplacedImport {
                    span,
                    list_item,
                    locals: import
                        .specifiers
                        .iter()
                        .flatten()
                        .map(|specifier| specifier.local().name.to_string())
                        .collect(),
                }));
                error
            }
            _ => error,
        }
    }

    /// A member tag whose object is a reserved word or not an identifier (`<class.v>`,
    /// `<a-b.c>`): no output can read it as a value. Oxc rejects a dashed property itself.
    fn member_tag(&mut self, name: &JSXElementName<'_>) {
        let JSXElementName::MemberExpression(member) = name else {
            return;
        };
        let mut member: &JSXMemberExpression<'_> = member;
        let object = loop {
            match &member.object {
                JSXMemberExpressionObject::MemberExpression(inner) => member = inner,
                JSXMemberExpressionObject::IdentifierReference(object) => break object,
                JSXMemberExpressionObject::ThisExpression(_) => return,
            }
        };
        let name = object.name.as_str();
        let why = if oxc_syntax::keyword::is_reserved_keyword(name) {
            "is a reserved word"
        } else if !oxc_syntax::identifier::is_identifier_name(name) {
            "is not an identifier"
        } else {
            return;
        };
        let (line, column) = solid_kernel::location::line_column(self.source, object.span.start);
        self.error = Some(Diagnostic::error(
            "solid/parse",
            object.span,
            format!(
                "A JSX member tag must start with an identifier or `this`: `{name}` {why} ({line}:{})",
                column + 1
            ),
        ));
    }

    /// The structural checks of `Builder::element` and `Builder::component`. After a refusal,
    /// the walk goes on for the member tag error alone.
    fn element(&mut self, element: &JSXElement<'_>) {
        if self.error.is_some() {
            return;
        }
        self.member_tag(&element.opening_element.name);
        let component = solid_semantic::jsx::is_component_tag(&element.opening_element.name);
        for item in &element.opening_element.attributes {
            let attribute = match item {
                JSXAttributeItem::Attribute(attribute) => attribute,
                JSXAttributeItem::SpreadAttribute(spread) => {
                    self.expression(&spread.argument, spread.span);
                    continue;
                }
            };
            match &attribute.value {
                Some(JSXAttributeValue::ExpressionContainer(container)) => {
                    if let Some(expression) = container.expression.as_expression() {
                        if component
                            && self.error.is_none()
                            && matches!(&attribute.name, JSXAttributeName::Identifier(name) if name.name == "ref")
                            && unassignable_chain(expression)
                        {
                            self.error = Some(
                                Diagnostic::error(
                                    REF_OPTIONAL_TARGET,
                                    expression.span(),
                                    "A component ref cannot be an optional chain other than `object?.property`: \
                                     nothing can be assigned to it",
                                )
                                .with_suggestion(callback_ref(expression, self.source)),
                            );
                        }
                        self.expression(expression, container.span);
                    }
                }
                Some(JSXAttributeValue::Element(_) | JSXAttributeValue::Fragment(_)) => {
                    // Wrapped before the precheck (`solid_syntax::normalize_jsx_attribute_values`); the
                    // builder refuses one that was not.
                }
                Some(JSXAttributeValue::StringLiteral(_)) | None => {}
            }
        }
        self.children(&element.children);
    }

    fn children(&mut self, children: &[JSXChild<'_>]) {
        for child in children {
            match child {
                JSXChild::Element(child) => self.element(child),
                JSXChild::Fragment(fragment) => self.children(&fragment.children),
                JSXChild::ExpressionContainer(container) => {
                    if let Some(expression) = container.expression.as_expression() {
                        self.expression(expression, container.span);
                    }
                }
                JSXChild::Spread(spread) => self.expression(&spread.expression, spread.span),
                JSXChild::Text(_) => {}
            }
        }
    }

    /// The roots nested in an expression are checked like any other.
    fn expression<'a>(&mut self, expression: &Expression<'a>, _span: oxc_span::Span) {
        let mut find = Find::default();
        find.visit_expression(expression);
        if find.jsx {
            self.visit_expression(expression);
        }
    }
}

/// Whether a component ref's value, through `!`, `as` and `satisfies`, is an optional chain
/// other than `identifier?.property` ([`crate::guarded_ref_member`]).
fn unassignable_chain(mut expression: &Expression<'_>) -> bool {
    loop {
        expression = match expression {
            Expression::TSNonNullExpression(inner) => &inner.expression,
            Expression::TSAsExpression(inner) => &inner.expression,
            Expression::TSSatisfiesExpression(inner) => &inner.expression,
            Expression::ChainExpression(chain) => {
                return crate::guarded_ref_member(chain).is_none();
            }
            _ => return false,
        };
    }
}

/// The fix for a component ref that is an optional chain ending in a member
/// (`ref={a?.[k]}`, `ref={a.b?.c}`, `ref={a?.b.c}`): a callback ref that assigns the member when
/// its object is set, which is what `ref={a?.b}` compiles to. A chain ending in a call
/// (`ref={a?.()}`) has nothing to assign to, and no fix.
fn callback_ref(expression: &Expression<'_>, source: &str) -> Option<Suggestion> {
    let mut inner = expression;
    let chain = loop {
        inner = match inner {
            Expression::TSNonNullExpression(inner) => &inner.expression,
            Expression::TSAsExpression(inner) => &inner.expression,
            Expression::TSSatisfiesExpression(inner) => &inner.expression,
            Expression::ChainExpression(chain) => break chain,
            _ => return None,
        };
    };
    // `a?.[k]!` is a chain ending in the non-null assertion of its member.
    let last = match &chain.expression {
        ChainElement::TSNonNullExpression(assertion) => assertion.expression.as_member_expression(),
        element => element.as_member_expression(),
    }?;
    let property = match last {
        MemberExpression::ComputedMemberExpression(member) => {
            format!("[{}]", member.expression.span().source_text(source))
        }
        MemberExpression::StaticMemberExpression(member) => format!(".{}", member.property.name),
        MemberExpression::PrivateFieldExpression(member) => format!(".#{}", member.field.name),
    };
    let object = last.object();
    let span = expression.span();
    let written = span.source_text(source);
    // Names the written chain cannot mean (it does not spell them at all).
    let fresh = |candidates: &[&'static str]| {
        candidates
            .iter()
            .copied()
            .find(|name| !written.contains(name))
    };
    let element = fresh(&["el", "element", "node"])?;
    let target = fresh(&["target", "owner", "holder"])?;
    let object_text = object.span().source_text(source);
    let object_text = match object {
        Expression::Identifier(_)
        | Expression::ThisExpression(_)
        | Expression::StaticMemberExpression(_)
        | Expression::ComputedMemberExpression(_)
        | Expression::PrivateFieldExpression(_)
        | Expression::CallExpression(_) => object_text.to_owned(),
        _ => format!("({object_text})"),
    };
    Some(Suggestion::new(
        "Assign through a callback ref",
        vec![Edit::new(
            span,
            format!(
                "({element}) => {{ const {target} = {object_text}; if ({target} != null) {target}{property} = {element}; }}"
            ),
        )],
    ))
}

/// The declaration a `solid/module-declaration-position` error has a fix for.
enum Fix {
    Export(MisplacedExport),
    Import(MisplacedImport),
}

/// An `export` of a local declaration in a statement list, and what its fix needs.
struct MisplacedExport {
    span: Span,
    /// Where the declaration after `export` starts.
    declaration: u32,
}

impl MisplacedExport {
    /// Deletes the `export` keyword and the whitespace after it; a comment after it stays
    /// (`export /* c */ const x` gives `/* c */ const x`). Only when the statement's first token
    /// is `export` and the declaration's first token the next one: a tree whose spans are not
    /// the source's (generated or rewritten nodes) gets no fix rather than a wrong edit.
    fn suggestion(&self, tokens: &Tokens) -> Option<Suggestion> {
        let first = tokens.entry_starting_at(self.span.start)?;
        if tokens.kind(first) != EntryKind::Token(Kind::Export)
            || tokens.span(tokens.next_token(first)?).start != self.declaration
        {
            return None;
        }
        let keyword = tokens.with_trailing_whitespace(tokens.span(first));
        Some(Suggestion::new(
            "Remove `export`: a declaration inside a block is local to it",
            vec![Edit::new(keyword, "")],
        ))
    }
}

/// An `import` outside the module top, and what its fix needs.
struct MisplacedImport {
    span: Span,
    /// In a statement list, it can go without a trace; in a label's or a branch's body, an empty
    /// statement keeps the body.
    list_item: bool,
    /// The names it binds.
    locals: Vec<String>,
}

impl MisplacedImport {
    /// Moves the import before the module's first statement, when nothing else in the module
    /// binds a name it binds: then it cannot collide with a top-level binding, and every
    /// reference to its names keeps resolving to it. The comments that lead it (on the lines
    /// above, or before it on its line) and trail it (on its line) move with it; in a statement
    /// list its line goes too when nothing else is on it.
    fn suggestion(
        &self,
        program: &Program<'_>,
        source: &str,
        tokens: &Tokens,
    ) -> Option<Suggestion> {
        struct Bindings<'n> {
            names: &'n [String],
            count: usize,
        }
        impl<'a> Visit<'a> for Bindings<'_> {
            fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
                solid_kernel::work::tick();
            }

            fn visit_binding_identifier(&mut self, identifier: &BindingIdentifier<'a>) {
                if self
                    .names
                    .iter()
                    .any(|name| name == identifier.name.as_str())
                {
                    self.count += 1;
                }
            }
        }
        let mut bindings = Bindings {
            names: &self.locals,
            count: 0,
        };
        bindings.visit_program(program);
        if bindings.count != self.locals.len() {
            return None;
        }
        // The statement must be the source's: its first token `import`, its last ending it, and
        // the module's first statement starting on a token. Otherwise (generated or rewritten
        // spans) no fix.
        let first = tokens.entry_starting_at(self.span.start)?;
        let last = tokens.entry_ending_at(self.span.end)?;
        let top = program.body.first()?.span().start;
        if tokens.kind(first) != EntryKind::Token(Kind::Import)
            || !tokens.kind(last).is_token()
            || last < first
            || tokens.entry_starting_at(top).is_none()
        {
            return None;
        }
        let leading = tokens.leading_comments(self.span);
        let trailing = tokens.trailing_comments(self.span);
        let from = leading.first().map_or(first, |&entry| entry);
        let to = trailing.last().map_or(last, |&entry| entry);
        if top > tokens.span(from).start {
            return None;
        }
        // The moved text, its lines' indentation dropped (it goes to the module top).
        let mut moved = String::new();
        for entry in from..=to {
            let indentation = entry > from
                && tokens.kind(entry) == EntryKind::Whitespace
                && tokens.kind(entry - 1) == EntryKind::Newline;
            if !indentation {
                moved.push_str(tokens.span(entry).source_text(source));
            }
        }
        moved.push_str(line_break(tokens, source));
        let removed = Span::new(tokens.span(from).start, tokens.span(to).end);
        let removal = if self.list_item {
            // Its line, or (sharing a line) it and the whitespace after it.
            let span = whole_line(tokens, source, from, to)
                .unwrap_or_else(|| tokens.with_trailing_whitespace(removed));
            Edit::new(span, "")
        } else {
            Edit::new(removed, ";")
        };
        Some(Suggestion::new(
            "Move the import to the top of the module",
            vec![Edit::new(Span::empty(top), moved), removal],
        ))
    }
}

/// The span of the lines holding entries `from..=to`, their indentation and the line break
/// after them included, when nothing else is on those lines: deleting it leaves no empty line.
fn whole_line(tokens: &Tokens, source: &str, from: EntryId, to: EntryId) -> Option<Span> {
    let mut start = from;
    if start > 0 && tokens.kind(start - 1) == EntryKind::Whitespace {
        start -= 1;
    }
    if start > 0 && tokens.kind(start - 1) != EntryKind::Newline {
        return None;
    }
    let mut end = to + 1;
    if end < tokens.len() && tokens.kind(end) == EntryKind::Whitespace {
        end += 1;
    }
    let end = if end == tokens.len() {
        tokens.source_len()
    } else if tokens.kind(end) == EntryKind::Newline {
        // One line break of the run: a blank line after it stays.
        let breaks = tokens.span(end);
        let text = breaks.source_text(source);
        let first = if text.starts_with("\r\n") {
            2
        } else {
            text.chars().next().map_or(0, char::len_utf8)
        };
        breaks.start + first as u32
    } else {
        return None;
    };
    Some(Span::new(tokens.span(start).start, end))
}

/// The source's line break: its first one's (`\r\n` in a CRLF file), `\n` when it has none.
fn line_break<'s>(tokens: &Tokens, source: &'s str) -> &'s str {
    let entry = (0..tokens.len()).find(|&entry| tokens.kind(entry) == EntryKind::Newline);
    match entry.map(|entry| tokens.span(entry).source_text(source)) {
        Some(text) if text.starts_with("\r\n") => "\r\n",
        Some(text) if text.starts_with('\r') => "\r",
        _ => "\n",
    }
}

#[derive(Default)]
struct Find {
    jsx: bool,
}

impl<'a> Visit<'a> for Find {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_jsx_element(&mut self, _: &JSXElement<'a>) {
        self.jsx = true;
    }
    fn visit_jsx_fragment(&mut self, _: &JSXFragment<'a>) {
        self.jsx = true;
    }
}

impl<'a> Visit<'a> for Precheck<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_ts_module_block(&mut self, block: &TSModuleBlock<'a>) {
        self.module_block = true;
        oxc_ast_visit::walk::walk_ts_module_block(self, block);
        self.module_block = false;
    }

    fn visit_statements(&mut self, statements: &oxc_allocator::Vec<'a, Statement<'a>>) {
        // The program's body is the first list walked; its items and a TypeScript module
        // block's are where imports and exports belong.
        self.lists += 1;
        let top = self.lists == 1 || std::mem::take(&mut self.module_block);
        for statement in statements {
            self.module_item = top;
            self.list_item = true;
            self.visit_statement(statement);
        }
        self.lists -= 1;
    }

    fn visit_statement(&mut self, statement: &Statement<'a>) {
        // An import or export anywhere else (another list, a label's or a branch's body) is a
        // compile error.
        let list_item = std::mem::take(&mut self.list_item);
        if !std::mem::take(&mut self.module_item)
            && statement.is_module_declaration()
            && self.error.is_none()
        {
            self.error = Some(self.module_declaration(statement, list_item));
        }
        if self.error.is_none() {
            oxc_ast_visit::walk::walk_statement(self, statement);
        }
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        self.element(element);
    }

    fn visit_jsx_fragment(&mut self, fragment: &JSXFragment<'a>) {
        if self.error.is_none() {
            self.children(&fragment.children);
        }
    }
}

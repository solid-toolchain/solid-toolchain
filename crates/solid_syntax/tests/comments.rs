//! `comment_ending_at`: the comment a backward scan over trimmed source meets.

use oxc_allocator::Allocator;
use oxc_parser::Parser;
use oxc_span::SourceType;
use solid_syntax::comment_ending_at;

#[test]
fn a_trimmed_offset_finds_the_comment_ending_there() {
    let source = "/** @type {number} */\n// padded   \n/* block */  \nlet x;\n";
    let allocator = Allocator::default();
    let program = Parser::new(&allocator, source, SourceType::mjs())
        .parse()
        .program;
    let comments = &program.comments;
    let text = |c: &oxc_ast::Comment| &source[c.span.start as usize..c.span.end as usize];
    // Walk back from `let` as a rule does: trim, find the comment, continue before it.
    let mut at = source.find("let").unwrap();
    let mut seen = Vec::new();
    loop {
        let end = source[..at].trim_end().len() as u32;
        let Some(comment) = comment_ending_at(comments, end) else {
            break;
        };
        seen.push(text(comment).trim_end().to_owned());
        at = comment.span.start as usize;
    }
    assert_eq!(seen, ["/* block */", "// padded", "/** @type {number} */"]);
    // Code before the offset, or no comment at all.
    assert!(comment_ending_at(comments, source.find("x;").unwrap() as u32).is_none());
    assert!(comment_ending_at(&[], 3).is_none());
    assert!(comment_ending_at(comments, 0).is_none());
}

//! The content oracle (`solid_html::content::same_tree`, research 2.7, C8) against the runtimes:
//!
//! - **jsdom** (parse5, the fragment parser Solid's tests and this harness run on): every row of
//!   [`ROWS`] and [`built`] and a few thousand generated pairs in each context of [`CONTEXTS`],
//!   placed as the `innerHTML` of a fresh element (`runner/content.cjs`, which compares the trees
//!   node by node, attributes in order and a template's content included) in each of
//!   [`DOCUMENTS`]: the page's, the inert template document Solid's clones live in (no
//!   scripting), and a quirks and a limited-quirks document;
//! - **a Chromium** (`SOLID_EQUIV_BROWSER`), the same rows and pairs in a page;
//! - **Solid 2.0.4**: `<tag innerHTML={text} />` for each HTML row of an ordinary or table
//!   context, rendered by this compiler's DOM output (the client writes the property: the
//!   fragment parser in the element), and the server's markup (plain and hydratable SSR, which
//!   prints the value raw inside the element) with what a hydrating client keeps of it.
//!
//! Every [`Tree::Same`] must be the same tree there, in every document, and every
//! [`Tree::Differs`] another;
//! [`Tree::Unknown`] claims nothing (its rows are kept to show why: some differ, some do not, some
//! differ between the runtimes). The server prints the value raw inside the element, and a
//! hydrating client keeps the server's tree (parsed by the document parser where the markup
//! is): the oracle's answer is about the fragment parser, so the Solid test records where the
//! server's tree and the client's part ([`server_parts`]), and holds the oracle to the client.
//!
//! Needs Node and `pnpm install` (and a Chromium for the browser test), like the harness's other
//! tests.
#![cfg(feature = "harness")]

use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, CaseInput, CaseResult, Config, run, runner_dir};
use solid_html::content::{Context, MAX_DEPTH, Tree, Unsure, same_tree};
use solid_html::namespace::Namespace;

/// `(namespace, context tag, a, b, the oracle's answer)`.
type Row = (&'static str, &'static str, &'static str, &'static str, Tree);
/// A [`Row`] built at run time ([`built`]).
type Owned = (&'static str, &'static str, String, String, Tree);

const SAME: Tree = Tree::Same;
const DIFFERS: Tree = Tree::Differs;
const fn unknown(why: Unsure) -> Tree {
    Tree::Unknown(why)
}

/// The contexts and spellings C8 names: tables, select, template, foreign content, raw text,
/// references, white space, comments, `<p>`'s auto-close, attribute case, duplicates.
const ROWS: &[Row] = &[
    // Spellings of one tree.
    ("html", "div", "<b >x</b>", "<b>x</b>", SAME),
    ("html", "div", "<B>x</B>", "<b>x</b>", SAME),
    (
        "html",
        "div",
        "<b title=a>x</b>",
        "<b TITLE=\"a\">x</b>",
        SAME,
    ),
    (
        "html",
        "div",
        "<b title=a title=b>x</b>",
        "<b title=a>x</b>",
        SAME,
    ),
    (
        "html",
        "div",
        "<b title=b title=a>x</b>",
        "<b title=a>x</b>",
        DIFFERS,
    ),
    ("html", "div", "a &amp; b", "a & b", SAME),
    ("html", "div", "&notit;", "\u{ac}it;", SAME),
    ("html", "div", "&lt;b&gt;", "<b>", DIFFERS),
    ("html", "div", "a<", "a&lt;", SAME),
    ("html", "div", "a\r\nb", "a\nb", SAME),
    ("html", "div", "a\rb", "a\nb", SAME),
    ("html", "div", "a\0b", "ab", unknown(Unsure::Text)),
    ("html", "div", "<br>", "<br/>", SAME),
    ("html", "div", "</br>", "<br>", SAME),
    ("html", "div", "</p>", "<p></p>", SAME),
    ("html", "div", "<b>x", "<b>x</b>", SAME),
    ("html", "div", "<b>x</i>", "<b>x</b>", SAME),
    ("html", "div", "<a><a>x</a></a>", "<a></a><a>x</a>", SAME),
    (
        "html",
        "div",
        "<b><p>x</b>y",
        "<b></b><p><b>x</b>y</p>",
        SAME,
    ),
    // Attribute order.
    (
        "html",
        "div",
        "<b a=1 c=2>x</b>",
        "<b c=2 a=1>x</b>",
        unknown(Unsure::Order),
    ),
    (
        "html",
        "div",
        "<b a=1 c=2>x</b>",
        "<b c=1 a=2>x</b>",
        DIFFERS,
    ),
    // White space and comments: nodes of the tree.
    ("html", "div", "a  b", "a b", DIFFERS),
    ("html", "div", "a<!--c-->b", "ab", DIFFERS),
    ("html", "div", "<!--c-->", "<!--c-- >", DIFFERS),
    ("html", "div", "<!--c", "<!--c-->", SAME),
    ("html", "div", "<?x>", "<!--?x-->", unknown(Unsure::Text)),
    ("html", "div", "<!doctype html>a", "a", SAME),
    // `<p>` closes at a block, not at phrasing.
    (
        "html",
        "div",
        "<p>a<div>b</div>",
        "<p>a</p><div>b</div>",
        SAME,
    ),
    (
        "html",
        "div",
        "<p>a<span>b</span>",
        "<p>a</p><span>b</span>",
        DIFFERS,
    ),
    (
        "html",
        "p",
        "a<div>b</div>",
        "a<p></p><div>b</div>",
        DIFFERS,
    ),
    ("html", "span", "<p>a</p>", "<p>a", SAME),
    // Leading newlines.
    ("html", "pre", "\nx", "x", DIFFERS),
    ("html", "div", "<pre>\nx</pre>", "<pre>x</pre>", SAME),
    (
        "html",
        "div",
        "<textarea>\nx</textarea>",
        "<textarea>x</textarea>",
        SAME,
    ),
    (
        "html",
        "div",
        "<listing>\nx</listing>",
        "<listing>x</listing>",
        SAME,
    ),
    // Raw text and escapable raw text contexts.
    ("html", "textarea", "<b>x</b>", "&lt;b&gt;x&lt;/b&gt;", SAME),
    ("html", "textarea", "\nx", "x", DIFFERS),
    ("html", "title", "&amp;", "&", SAME),
    ("html", "script", "<b>", "&lt;b&gt;", DIFFERS),
    ("html", "style", "a &amp; b", "a & b", DIFFERS),
    ("html", "xmp", "<b>", "<b>", SAME),
    (
        "html",
        "div",
        "<script>a</script>",
        "<script>a</script >",
        SAME,
    ),
    // Tables: foster parenting and implied sections.
    (
        "html",
        "table",
        "<tr><td>1</td></tr>",
        "<tbody><tr><td>1</td></tr></tbody>",
        SAME,
    ),
    (
        "html",
        "table",
        "x<tr><td>1</td></tr>",
        "<tbody><tr><td>1</td></tr></tbody>x",
        DIFFERS,
    ),
    (
        "html",
        "table",
        "x<tr><td>1</td></tr>",
        "x<tbody><tr><td>1</td></tr></tbody>",
        SAME,
    ),
    ("html", "tr", "x<td>1</td>", "<td>1</td>x", DIFFERS),
    ("html", "tr", "<td>1", "<td>1</td>", SAME),
    (
        "html",
        "div",
        "<table><tr><td>1</td></tr></table>",
        "<table><tbody><tr><td>1</td></tr></tbody></table>",
        SAME,
    ),
    // Foster parenting before a table: jsdom moves `x` after it at a fragment's top level.
    (
        "html",
        "div",
        "<table>x<tr><td>1</td></tr></table>",
        "x<table><tbody><tr><td>1</td></tr></tbody></table>",
        unknown(Unsure::Foster),
    ),
    (
        "html",
        "div",
        "<div><table>x</table></div>",
        "<div>x<table></table></div>",
        unknown(Unsure::Foster),
    ),
    ("html", "td", "<td>1", "1", SAME),
    ("html", "td", "<td>1", "2", DIFFERS),
    ("html", "ul", "<li>a<li>b", "<li>a</li><li>b</li>", SAME),
    // Templates: their content is compared.
    (
        "html",
        "div",
        "<template><b>x</b></template>",
        "<template><b>y</b></template>",
        DIFFERS,
    ),
    (
        "html",
        "div",
        "<template><b>x</b></template>",
        "<template><b>x</template>",
        SAME,
    ),
    // Foreign content: case adjustment, self-closing, breakouts.
    (
        "svg",
        "svg",
        "<rect viewbox='0'/>",
        "<rect viewBox='0'/>",
        SAME,
    ),
    ("svg", "svg", "<circle/>", "<circle></circle>", SAME),
    (
        "svg",
        "svg",
        "<foreignobject>x</foreignobject>",
        "<foreignObject>x</foreignObject>",
        SAME,
    ),
    ("svg", "svg", "<circle r=1 />", "<circle r=2 />", DIFFERS),
    (
        "svg",
        "svg",
        "<div>x</div>",
        "<div>y</div>",
        unknown(Unsure::Element),
    ),
    ("svg", "g", "<b>x</b>", "<b>x</b>", SAME),
    (
        "svg",
        "foreignObject",
        "<div>x</div>",
        "<div>x</div >",
        unknown(Unsure::Element),
    ),
    ("svg", "foreignObject", "x &amp; y", "x & y", SAME),
    ("math", "math", "<mi>x</mi>", "<mi>x</mi >", SAME),
    ("math", "math", "<mi>x</mi>", "<mo>x</mo>", DIFFERS),
    ("svg", "style", "a", "b", unknown(Unsure::Context)),
    ("svg", "title", "a", "b", unknown(Unsure::Context)),
    (
        "html",
        "div",
        "<svg viewbox='0'></svg>",
        "<svg viewBox='0'></svg>",
        SAME,
    ),
    (
        "html",
        "div",
        "<div viewbox='0'></div>",
        "<div viewBox='0'></div>",
        SAME,
    ),
    (
        "html",
        "div",
        "<svg><circle/>x</svg>",
        "<svg><circle></circle>x</svg>",
        SAME,
    ),
    (
        "html",
        "div",
        "<svg><circle/>x</svg>",
        "<svg><circle>x</circle></svg>",
        DIFFERS,
    ),
    (
        "html",
        "div",
        "<svg><p>x</svg>",
        "<svg></svg><p>x</p>",
        SAME,
    ),
    // HTML content in an SVG integration point: parse5 lets `</title>` close the SVG title.
    (
        "html",
        "div",
        "<svg><title><span></title>x<style>a b</style>",
        "<svg><title><span></title>x<style>a  b</style>",
        unknown(Unsure::Element),
    ),
    (
        "html",
        "div",
        "<svg><foreignObject><b>x</b></foreignObject></svg>",
        "<svg><foreignObject><b>x</b></foreignObject></svg> ",
        unknown(Unsure::Element),
    ),
    // A `<form>` below the context element's form ancestor is dropped.
    (
        "html",
        "form",
        "<form>x</form>",
        "x",
        unknown(Unsure::Context),
    ),
    (
        "html",
        "div",
        "<form>x</form>",
        "<form>y</form>",
        unknown(Unsure::Element),
    ),
    // A select's tag anywhere: Chromium's customizable select reads the tags around it anew.
    (
        "html",
        "table",
        "<td><svg><title><select></title>x",
        "<td><svg><title><select></title>y",
        unknown(Unsure::Element),
    ),
    (
        "html",
        "div",
        "<SELECT/>",
        "<b></b>",
        unknown(Unsure::Element),
    ),
    (
        "html",
        "div",
        "<math><mi>x</mi></math>",
        "<math><mi>x</mi></math> ",
        DIFFERS,
    ),
    // Elements the generator does not write (raw text decodes no reference).
    (
        "html",
        "div",
        "<noembed><b>x</noembed>",
        "<noembed>&lt;b&gt;x</noembed>",
        DIFFERS,
    ),
    (
        "html",
        "div",
        "<noframes><b>x</noframes>",
        "<noframes>&lt;b&gt;x</noframes>",
        DIFFERS,
    ),
    ("html", "div", "<isindex>", "<isindex></isindex>", SAME),
    ("html", "div", "<keygen>x", "<keygen></keygen>x", SAME),
    ("html", "div", "<menuitem>x", "<menuitem>x</menuitem>", SAME),
    (
        "html",
        "div",
        "<marquee><b>x</marquee>y",
        "<marquee><b>x</b></marquee>y",
        SAME,
    ),
    (
        "html",
        "div",
        "<plaintext><b>",
        "<plaintext>&lt;b&gt;",
        DIFFERS,
    ),
    (
        "html",
        "div",
        "<xmp><b></xmp>",
        "<xmp>&lt;b&gt;</xmp>",
        DIFFERS,
    ),
    (
        "html",
        "div",
        "<iframe><b></iframe>",
        "<iframe>&lt;b&gt;</iframe>",
        DIFFERS,
    ),
    (
        "html",
        "div",
        "<nobr>a<nobr>b",
        "<nobr>a</nobr><nobr>b</nobr>",
        SAME,
    ),
    ("html", "div", "<image src=x>", "<img src=x>", SAME),
    ("html", "div", "<frameset>x", "x", SAME),
    // An `<html>`'s attributes are merged into the fragment's root, at a quadratic cost.
    (
        "html",
        "div",
        "<html title=a>x",
        "x",
        unknown(Unsure::Element),
    ),
    (
        "html",
        "div",
        "<body title=a>x",
        "x",
        unknown(Unsure::Element),
    ),
    // What the oracle leaves unknown.
    ("html", "template", "a", "b", unknown(Unsure::Context)),
    (
        "html",
        "noscript",
        "<b>",
        "&lt;b&gt;",
        unknown(Unsure::Context),
    ),
    (
        "html",
        "select",
        "<option>a",
        "<option>a</option>",
        unknown(Unsure::Context),
    ),
    ("html", "option", "<b>a</b>", "a", unknown(Unsure::Context)),
    ("html", "x-card", "a", "b", unknown(Unsure::Context)),
    (
        "html",
        "div",
        "<select><b>x</b></select>",
        "<select>x</select>",
        unknown(Unsure::Element),
    ),
    (
        "html",
        "div",
        "<option><b>x</b></option>",
        "<option>x</option>",
        unknown(Unsure::Element),
    ),
    (
        "html",
        "p",
        "a<search>b</search>",
        "a<search>b</search> ",
        unknown(Unsure::Element),
    ),
    (
        "html",
        "div",
        "<x-y></x-y>",
        "<x-y> </x-y>",
        unknown(Unsure::Element),
    ),
    (
        "html",
        "div",
        "<b is=x-y></b>",
        "<b></b>",
        unknown(Unsure::Element),
    ),
    ("html", "div", "\u{feff}a", "a", unknown(Unsure::Text)),
    (
        "html",
        "div",
        "<template shadowrootmode=open>a</template>",
        "<template>a</template>",
        unknown(Unsure::Element),
    ),
    // The scripting flag: a `<noscript>`'s content is raw text with it on (a page's document,
    // html5ever), markup with it off (jsdom, the template document, a `DOMParser`'s).
    (
        "html",
        "div",
        "<noscript><p>x</noscript>",
        "<noscript><p>x</p></noscript>",
        unknown(Unsure::Element),
    ),
    (
        "html",
        "div",
        "<noscript><b>x</b></noscript>",
        "<noscript><b>x</noscript>",
        unknown(Unsure::Element),
    ),
    (
        "html",
        "div",
        "<noscript><b>x</b></noscript>",
        "<noscript>&lt;b&gt;x&lt;/b&gt;</noscript>",
        unknown(Unsure::Element),
    ),
    // The document mode: in quirks mode a `<table>` does not close a `<p>`.
    (
        "html",
        "div",
        "<p><table></table></p>",
        "<p><table></table>",
        unknown(Unsure::Quirks),
    ),
    (
        "html",
        "div",
        "<p>a<table>",
        "<p>a</p><table></table>",
        unknown(Unsure::Quirks),
    ),
    (
        "html",
        "div",
        "<P>a<TABLE >",
        "<p>a</p><table></table>",
        unknown(Unsure::Quirks),
    ),
    (
        "html",
        "div",
        "<p>a<table>",
        "<p>a",
        unknown(Unsure::Quirks),
    ),
    ("html", "div", "<p>a</p>", "<table></table>", DIFFERS),
    (
        "html",
        "div",
        "<pre>a<table>",
        "<pre>a</pre><table></table>",
        DIFFERS,
    ),
    // A NUL: Chromium drops it where the context is RCDATA, the others replace it; in every
    // tokenizer state.
    ("html", "textarea", "a\0b", "ab", unknown(Unsure::Text)),
    ("html", "title", "a\0b", "ab", unknown(Unsure::Text)),
    (
        "html",
        "textarea",
        "a\0b",
        "a\u{fffd}b",
        unknown(Unsure::Text),
    ),
    ("html", "style", "a\0b", "a\u{fffd}b", unknown(Unsure::Text)),
    (
        "html",
        "script",
        "a\0b",
        "a\u{fffd}b",
        unknown(Unsure::Text),
    ),
    (
        "html",
        "div",
        "<b title='a\0'>",
        "<b title='a\u{fffd}'>",
        unknown(Unsure::Text),
    ),
    (
        "html",
        "div",
        "<!--a\0-->",
        "<!--a\u{fffd}-->",
        unknown(Unsure::Text),
    ),
    (
        "svg",
        "svg",
        "<![CDATA[a\0]]>",
        "a\u{fffd}",
        unknown(Unsure::Text),
    ),
    ("html", "table", "a\0", "a", unknown(Unsure::Text)),
    // Other control characters are kept as written, and a reference to one decodes to it (C1
    // references excepted: windows-1252's characters).
    ("html", "div", "a\u{1}b", "a&#1;b", SAME),
    ("html", "div", "a\u{7f}b", "a&#x7f;b", SAME),
    ("html", "div", "a\u{80}b", "a&#x80;b", DIFFERS),
    ("html", "div", "a&#x80;b", "a\u{20ac}b", SAME),
    ("html", "div", "a\u{b}b", "ab", DIFFERS),
    ("html", "div", "a\u{c}b", "a b", DIFFERS),
    ("html", "div", "a\u{fffe}b", "a&#xfffe;b", SAME),
    ("html", "div", "&#0;", "\u{fffd}", SAME),
    ("html", "textarea", "&#0;", "\u{fffd}", SAME),
    ("html", "textarea", "a\u{1}b", "a&#1;b", SAME),
    ("html", "title", "a\rb", "a\nb", SAME),
    ("html", "style", "a\r\nb", "a\nb", SAME),
    ("html", "script", "a\rb", "a\nb", SAME),
    ("html", "div", "<b title='a\rb'>", "<b title='a\nb'>", SAME),
    (
        "html",
        "div",
        "<b title='&#0;'>",
        "<b title='\u{fffd}'>",
        SAME,
    ),
    ("html", "div", "<!--a\rb-->", "<!--a\nb-->", SAME),
    (
        "svg",
        "svg",
        "<![CDATA[a\rb]]>",
        "a\nb",
        unknown(Unsure::Text),
    ),
    ("html", "div", "<b\u{1}>x</b\u{1}>", "<b>x</b>", DIFFERS),
    // The form element pointer: an end tag with no form open is ignored, with a form ancestor
    // or none; a start tag is the form's (Unknown).
    ("html", "div", "</form>x", "x", SAME),
    ("html", "td", "<form>x", "x", unknown(Unsure::Element)),
    ("html", "table", "<form>", "", unknown(Unsure::Element)),
    // A template's content: parsed in its own insertion modes.
    (
        "html",
        "div",
        "<template><td>x</template>",
        "<template><td>x</td></template>",
        SAME,
    ),
    (
        "html",
        "div",
        "<template><tr><td>x</template>",
        "<template><tr><td>x</td></tr></template>",
        SAME,
    ),
    (
        "html",
        "div",
        "<template><col></template>",
        "<template><colgroup><col></colgroup></template>",
        DIFFERS,
    ),
    (
        "html",
        "table",
        "<template>x</template>",
        "<template> x</template>",
        DIFFERS,
    ),
    (
        "html",
        "div",
        "<template><template>a</template></template>",
        "<template><template>b</template></template>",
        DIFFERS,
    ),
    (
        "html",
        "div",
        "<template><frame>x</template>",
        "<template>x</template>",
        SAME,
    ),
    // A hidden input stays in a table (its type in any case), another is fostered.
    (
        "html",
        "div",
        "<table><input type=HIDDEN></table>",
        "<input type=HIDDEN><table></table>",
        DIFFERS,
    ),
    (
        "html",
        "div",
        "<table><input type=text></table>",
        "<input type=text><table></table>",
        unknown(Unsure::Foster),
    ),
    // In a table context nothing is fostered: the table is not on the fragment's stack.
    (
        "html",
        "table",
        "<input type=text>",
        "<input type=TEXT>",
        DIFFERS,
    ),
    // The select's family and `search`, wherever their tags are.
    (
        "html",
        "div",
        "<p>a<search>b",
        "<p>a</p><search>b",
        unknown(Unsure::Element),
    ),
    ("html", "table", "<option>", "", unknown(Unsure::Element)),
    ("svg", "svg", "<select/>", "", unknown(Unsure::Element)),
    (
        "html",
        "textarea",
        "<select>",
        "&lt;select>",
        unknown(Unsure::Element),
    ),
    (
        "html",
        "div",
        "<datalist>a",
        "<datalist>a</datalist>",
        unknown(Unsure::Element),
    ),
    ("html", "div", "<optgroup>", "", unknown(Unsure::Element)),
    (
        "html",
        "div",
        "<selectedcontent>",
        "",
        unknown(Unsure::Element),
    ),
    // A CDATA section in an integration point: text to html5ever and Chromium, a bogus comment
    // to parse5; elsewhere in foreign content all agree, and the oracle does not tell them apart.
    (
        "html",
        "div",
        "<svg><foreignObject><![CDATA[x]]></foreignObject></svg>",
        "<svg><foreignObject>x</foreignObject></svg>",
        unknown(Unsure::Text),
    ),
    (
        "html",
        "div",
        "<svg><desc><![CDATA[x]]></desc></svg>",
        "<svg><desc>x</desc></svg>",
        unknown(Unsure::Text),
    ),
    (
        "html",
        "div",
        "<svg><title><![CDATA[x]]></title></svg>",
        "<svg><title>x</title></svg>",
        unknown(Unsure::Text),
    ),
    (
        "html",
        "div",
        "<math><mi><![CDATA[x]]></mi></math>",
        "<math><mi>x</mi></math>",
        unknown(Unsure::Text),
    ),
    (
        "html",
        "div",
        "<svg><foreignObject><![CDATA[x]]></foreignObject></svg>",
        "<svg><foreignObject><!--[CDATA[x]]--></foreignObject></svg>",
        unknown(Unsure::Text),
    ),
    (
        "html",
        "div",
        "<math><mtext><![CDATA[x]]></mtext></math>",
        "<math><mtext><!--[CDATA[x]]--></mtext></math>",
        unknown(Unsure::Text),
    ),
    (
        "svg",
        "foreignObject",
        "<![CDATA[x]]>",
        "x",
        unknown(Unsure::Text),
    ),
    (
        "svg",
        "foreignObject",
        "<![CDATA[x]]>",
        "<!--[CDATA[x]]-->",
        unknown(Unsure::Text),
    ),
    ("svg", "desc", "<![CDATA[x]]>", "x", unknown(Unsure::Text)),
    ("math", "mi", "<![CDATA[x]]>", "x", unknown(Unsure::Text)),
    ("math", "mo", "<![CDATA[x]]>", "x", unknown(Unsure::Text)),
    ("math", "mn", "<![CDATA[x]]>", "x", unknown(Unsure::Text)),
    ("math", "ms", "<![CDATA[x]]>", "x", unknown(Unsure::Text)),
    ("math", "mtext", "<![CDATA[x]]>", "x", unknown(Unsure::Text)),
    (
        "html",
        "div",
        "<svg><g><![CDATA[x]]></g></svg>",
        "<svg><g>x</g></svg>",
        unknown(Unsure::Text),
    ),
    (
        "html",
        "div",
        "<![CDATA[x]]>",
        "<!--[CDATA[x]]-->",
        unknown(Unsure::Text),
    ),
    // What else the tokenizers might read apart: a `<!` that opens no comment, a doctype, an end
    // tag of no letter, a comment's edge forms, CDATA's spelling in another case.
    ("html", "div", "<!x>", "<!--x-->", SAME),
    ("html", "div", "<!>", "<!---->", SAME),
    ("html", "div", "<!", "<!---->", SAME),
    ("html", "div", "<!-x>", "<!---x-->", SAME),
    ("html", "div", "<![cdata[x]]>", "<!--[cdata[x]]-->", SAME),
    ("html", "div", "<!DOCTYPE html>a", "a", SAME),
    ("html", "div", "<!doctype x y z>a<!DOCTYPEhtml>", "a", SAME),
    ("html", "td", "<!DOCTYPE html>", "", SAME),
    ("svg", "svg", "<!DOCTYPE svg><g/>", "<g/>", SAME),
    ("html", "div", "</ x>", "<!-- x-->", SAME),
    ("html", "div", "</3>", "<!--3-->", SAME),
    ("html", "div", "</>a", "a", SAME),
    ("html", "div", "a</", "a&lt;/", SAME),
    ("html", "div", "<3", "&lt;3", SAME),
    ("html", "div", "< b>", "&lt; b&gt;", SAME),
    ("html", "div", "<!-->", "<!---->", SAME),
    ("html", "div", "<!--->", "<!---->", SAME),
    ("html", "div", "<!--a--!>", "<!--a-->", SAME),
    ("html", "div", "<!--a--!-->", "<!--a-->", DIFFERS),
    ("html", "div", "<!--a-- >-->", "<!--a-- &gt;-->", DIFFERS),
    ("html", "div", "<!--<!-->", "<!--&lt;!-->", DIFFERS),
    ("html", "div", "<!--a<!--b-->", "<!--a&lt;!--b-->", DIFFERS),
    ("html", "div", "<!--a", "<!--a-->", SAME),
    ("html", "div", "<!--a-", "<!--a-->", SAME),
    ("html", "div", "<!--a--", "<!--a-->", SAME),
    ("svg", "svg", "<!-->", "<!---->", SAME),
    ("html", "textarea", "<!--a-->", "&lt;!--a--&gt;", SAME),
    // An end tag of the context's own name in its raw text (no start tag was seen: no end tag
    // is appropriate in a fragment).
    (
        "html",
        "style",
        "<!--a</style>-->",
        "<!--a</style >-->",
        DIFFERS,
    ),
    (
        "html",
        "textarea",
        "a</textarea>b",
        "a&lt;/textarea&gt;b",
        SAME,
    ),
    ("html", "script", "a</script>b", "a</script >b", DIFFERS),
    ("html", "title", "a</title>b", "a&lt;/title>b", SAME),
    // `solid/no-innerhtml`'s conflicts (C8 consumer): an `innerHTML` value against the JSX
    // children's markup (`print::children_markup`'s grammar) in the element.
    ("html", "div", "<p>html</p>", "<b>child</b>", DIFFERS),
    ("html", "div", "<b class=\"a\">x</b>", "<b>x</b>", DIFFERS),
    ("html", "div", "<B>x</B>", "<b>y</b>", DIFFERS),
    ("html", "div", "<b>x", "<b>x</b> y", DIFFERS),
    ("html", "div", "a &amp; b", "a b", DIFFERS),
    ("html", "div", "<b>x</b><!---->", "<b>x</b>", DIFFERS),
    ("html", "p", "<b><i>x</i></b>", "<b>x</b>", DIFFERS),
    ("html", "span", "<div>x</div>", "x", DIFFERS),
    ("html", "h1", "<h2>x</h2>", "x", DIFFERS),
    ("html", "div", "<b>x", "<b>x</b>", SAME),
    ("html", "div", "&#120;", "x", SAME),
    (
        "html",
        "p",
        "<SPAN>a</SPAN> <I >b</i>",
        "<span>a</span> <i>b</i>",
        SAME,
    ),
];

/// Rows too long or too many to write out: nesting around the oracle's bound and Blink's cap,
/// many attributes, and the elements that close a `<p>` and those that do not.
fn built() -> Vec<Owned> {
    let nested = |tag: &str, depth: usize| format!("{}x", format!("<{tag}>").repeat(depth));
    let capped = |tag: &str, last: &str| format!("{}{last}", format!("<{tag}>").repeat(511));
    let spans = |n: usize| "<span>".repeat(n);
    // A comment raises the parse's budget (linear in the text) past what 511 open elements cost.
    let padding = format!("<!--{}-->", "p".repeat(9000));
    // A `<b>`, a block at `depth`, and spans up to 511 open elements.
    let adopted = |depth: usize, last: &str| {
        format!(
            "{padding}<b>{}<div>{}{last}",
            spans(depth - 2),
            spans(511 - depth)
        )
    };
    let fostered = |repeats: usize, last: &str| {
        format!("{}{last}", "<template><tbody><tr><div>".repeat(repeats))
    };
    // Two formatting elements, each with a block below: `</i>` moves the second block up into
    // the first, `</b>` the first to the top.
    let twice_adopted = |last: &str| {
        format!(
            "{padding}<b>{}<div><i>{}<div>{}{last}",
            spans(170),
            spans(170),
            spans(175)
        )
    };
    let attributes: Vec<String> = (0..1200).map(|i| format!("a{i}={i}")).collect();
    let tag = |attributes: &[String]| format!("<b {}>x</b>", attributes.join(" "));
    let reversed: Vec<String> = attributes.iter().rev().cloned().collect();
    let mut rows: Vec<Owned> = vec![
        (
            "html",
            "div",
            nested("span", MAX_DEPTH - 2),
            nested("span", MAX_DEPTH - 1),
            DIFFERS,
        ),
        (
            "html",
            "div",
            nested("span", MAX_DEPTH - 1),
            nested("span", MAX_DEPTH),
            unknown(Unsure::Deep),
        ),
        // Past Blink's cap (512 open elements), the last two are siblings in Chromium.
        (
            "html",
            "div",
            capped("span", "<span></span><span>x"),
            capped("span", "<span><span>x"),
            unknown(Unsure::Deep),
        ),
        (
            "html",
            "div",
            capped("i", "<i></i><i>x"),
            capped("i", "<i><i>x"),
            unknown(Unsure::Deep),
        ),
        // The adoption agency moves a block up with its subtree after the tree builder's stack
        // passed Blink's cap: one move leaves the tree at least half as deep (the review's
        // rows), two moves a third, so the depth is measured at each insertion.
        (
            "html",
            "div",
            adopted(256, "<span></span><span>x</span></b>"),
            adopted(256, "<span><span>x</span></span></b>"),
            unknown(Unsure::Deep),
        ),
        (
            "html",
            "div",
            twice_adopted("<span></span><span>x</i></b>"),
            twice_adopted("<span><span>x</i></b>"),
            unknown(Unsure::Deep),
        ),
        // A template's content fostered past an open `tbody` and `tr`: four open elements per
        // two levels of depth. Blink caps the stack first at 128 repeats (1 + 4 x 128 = 513);
        // the oracle stops answering well before.
        (
            "html",
            "div",
            fostered(124, "<p></p>"),
            fostered(123, "<template><tbody><tr></tr></tbody><div></div><p></p>"),
            DIFFERS,
        ),
        (
            "html",
            "div",
            fostered(125, "<p></p>"),
            fostered(124, "<template><tbody><tr></tr></tbody><div></div><p></p>"),
            unknown(Unsure::Deep),
        ),
        (
            "html",
            "div",
            fostered(127, "<p></p>"),
            fostered(126, "<template><tbody><tr></tr></tbody><div></div><p></p>"),
            unknown(Unsure::Deep),
        ),
        (
            "html",
            "div",
            fostered(128, "<p></p>"),
            fostered(127, "<template><tbody><tr></tr></tbody><div></div><p></p>"),
            unknown(Unsure::Deep),
        ),
        // No browser limits attributes: thousands are kept, the first of a duplicate.
        (
            "html",
            "div",
            tag(&attributes),
            tag(&attributes[1..]),
            DIFFERS,
        ),
        (
            "html",
            "div",
            tag(&attributes),
            tag(&reversed),
            unknown(Unsure::Order),
        ),
        (
            "html",
            "div",
            format!("<b{}>x</b>", " a=1".repeat(2000)),
            "<b a=1>x</b>".to_owned(),
            SAME,
        ),
        (
            "html",
            "div",
            format!("<b title='{}'>x</b>", "&amp;".repeat(2000)),
            format!("<b title='{}'>x</b>", "&".repeat(2000)),
            SAME,
        ),
    ];
    const CLOSES_P: &[&str] = &[
        "address",
        "article",
        "aside",
        "blockquote",
        "center",
        "details",
        "dialog",
        "dir",
        "div",
        "dl",
        "fieldset",
        "figcaption",
        "figure",
        "footer",
        "header",
        "hgroup",
        "main",
        "menu",
        "nav",
        "ol",
        "p",
        "section",
        "summary",
        "ul",
        "h1",
        "h6",
        "pre",
        "listing",
        "hr",
        "xmp",
        "li",
        "dd",
        "dt",
        "plaintext",
    ];
    const KEEPS_P: &[&str] = &[
        "span", "b", "a", "button", "label", "img", "image", "input", "textarea", "iframe", "math",
        "svg", "menuitem", "object", "video", "ruby", "nobr", "wbr", "embed",
    ];
    for (names, tree) in [(CLOSES_P, SAME), (KEEPS_P, DIFFERS)] {
        for name in names {
            rows.push((
                "html",
                "div",
                format!("<p>a<{name}>b"),
                format!("<p>a</p><{name}>b"),
                tree,
            ));
        }
    }
    rows
}

/// [`ROWS`], then [`built`].
fn rows() -> Vec<Owned> {
    ROWS.iter()
        .map(|&(ns, tag, a, b, tree)| (ns, tag, a.to_owned(), b.to_owned(), tree))
        .chain(built())
        .collect()
}

/// The contexts the generated pairs are parsed in.
const CONTEXTS: &[(&str, &str)] = &[
    ("html", "div"),
    ("html", "p"),
    ("html", "span"),
    ("html", "pre"),
    ("html", "table"),
    ("html", "tbody"),
    ("html", "tr"),
    ("html", "td"),
    ("html", "ul"),
    ("html", "textarea"),
    ("html", "title"),
    ("html", "script"),
    ("html", "style"),
    ("html", "a"),
    ("html", "button"),
    ("svg", "svg"),
    ("svg", "g"),
    ("svg", "foreignObject"),
    ("math", "math"),
    ("math", "mi"),
];

/// The tokens the generated contents are made of.
const TOKENS: &[&str] = &[
    "x",
    "y",
    " ",
    "\n",
    "\r\n",
    "&amp;",
    "&lt;",
    "&notin",
    "&",
    "<",
    "<!--c-->",
    "<b>",
    "</b>",
    "<B>",
    "<i>",
    "</i>",
    "<p>",
    "</p>",
    "<div>",
    "</div>",
    "<span>",
    "</span>",
    "<a>",
    "</a>",
    "<li>",
    "<ul>",
    "</ul>",
    "<br>",
    "</br>",
    "<hr>",
    "<table>",
    "</table>",
    "<tbody>",
    "<tr>",
    "</tr>",
    "<td>",
    "</td>",
    "<th>",
    "<caption>",
    "<col>",
    "<colgroup>",
    "<pre>",
    "</pre>",
    "<textarea>",
    "</textarea>",
    "<title>",
    "</title>",
    "<script>",
    "</script>",
    "<style>",
    "</style>",
    "<svg>",
    "</svg>",
    "<circle/>",
    "<rect>",
    "</rect>",
    "<foreignObject>",
    "</foreignObject>",
    "<math>",
    "</math>",
    "<mi>",
    "</mi>",
    "<font color=red>",
    "<font>",
    "</font>",
    "<form>",
    "</form>",
    "<button>",
    "</button>",
    "<input>",
    "<h1>",
    "</h1>",
    "<template>",
    "</template>",
    "<b title=a>",
    "<b TITLE=a title=b>",
    "<b viewBox=c>",
    "<svg viewbox=c>",
    "<image>",
    "<nobr>",
    "<dd>",
    "<dt>",
    "<option>",
    "<select>",
    "<x-y>",
    "<button is=x-y>",
    "<![CDATA[x]]>",
    "<desc>",
    "<mo>",
];

/// A small deterministic generator (no dependency, the same pairs every run).
struct Rng(u64);

impl Rng {
    fn next(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as usize) % n
    }
}

/// One generated pair: a random content, and either another random one or a respelling of it
/// (a token dropped, a tag's case changed, white space inside a tag, an end tag added at the
/// end): many pairs are the same tree, many are not.
fn generated() -> Vec<(&'static str, &'static str, String, String)> {
    // `SOLID_CONTENT_SEED` explores other pairs (the default is the recorded run).
    let seed = std::env::var("SOLID_CONTENT_SEED")
        .ok()
        .and_then(|seed| seed.parse().ok())
        .unwrap_or(0x5eed_c8c8);
    let mut rng = Rng(seed);
    let mut pairs = Vec::new();
    for &(namespace, tag) in CONTEXTS {
        for _ in 0..300 {
            // Some long enough to cross the parser's chunks (64 bytes).
            let length = if rng.next(5) == 0 {
                20 + rng.next(30)
            } else {
                1 + rng.next(8)
            };
            let tokens: Vec<&str> = (0..length)
                .map(|_| TOKENS[rng.next(TOKENS.len())])
                .collect();
            let a = tokens.concat();
            let b = match rng.next(6) {
                0 => (0..1 + rng.next(8))
                    .map(|_| TOKENS[rng.next(TOKENS.len())])
                    .collect::<String>(),
                1 => {
                    let mut tokens = tokens.clone();
                    tokens.remove(rng.next(tokens.len()));
                    tokens.concat()
                }
                2 => a.to_ascii_uppercase().replace("&AMP;", "&amp;"),
                3 => a.replace('>', " >").replace("/ >", "/>"),
                4 => format!(
                    "{a}</{}>",
                    ["b", "p", "div", "table", "svg", "i"][rng.next(6)]
                ),
                _ => a.replace("&amp;", "&"),
            };
            pairs.push((namespace, tag, a, b));
        }
    }
    pairs
}

fn namespace(name: &str) -> Namespace {
    match name {
        "html" => Namespace::Html,
        "svg" => Namespace::Svg,
        "math" => Namespace::MathMl,
        other => panic!("no namespace {other}"),
    }
}

fn oracle(ns: &str, tag: &str, a: &str, b: &str) -> Tree {
    same_tree(
        Context {
            namespace: namespace(ns),
            tag,
        },
        a,
        b,
    )
}

/// Every row's and generated pair's input, as `{ ns, tag, a, b }`.
fn inputs() -> Vec<(String, String, String, String)> {
    rows()
        .into_iter()
        .map(|(ns, tag, a, b, _)| (ns.to_owned(), tag.to_owned(), a, b))
        .chain(
            generated()
                .into_iter()
                .map(|(ns, tag, a, b)| (ns.to_owned(), tag.to_owned(), a, b)),
        )
        .collect()
}

fn json(inputs: &[(String, String, String, String)]) -> serde_json::Value {
    inputs
        .iter()
        .map(|(ns, tag, a, b)| serde_json::json!({ "ns": ns, "tag": tag, "a": a, "b": b }))
        .collect()
}

/// The documents `runner/content.cjs` answers each input in.
const DOCUMENTS: [&str; 4] = [
    "the page",
    "the template document",
    "quirks",
    "limited quirks",
];

/// Holds the oracle to `runtime`'s answers (one per input: in each of [`DOCUMENTS`], `true` for
/// the same tree). A proven answer holds in every document.
fn judge(host: &str, inputs: &[(String, String, String, String)], runtime: &[serde_json::Value]) {
    assert_eq!(runtime.len(), inputs.len(), "{host}: one answer per input");
    let rows = rows();
    let mut failures = Vec::new();
    let mut counts = [0usize; 3];
    for (index, ((ns, tag, a, b), answer)) in inputs.iter().zip(runtime).enumerate() {
        let Some(answers) = answer
            .as_array()
            .and_then(|answers| {
                answers
                    .iter()
                    .map(serde_json::Value::as_bool)
                    .collect::<Option<Vec<_>>>()
            })
            .filter(|answers| answers.len() == DOCUMENTS.len())
        else {
            failures.push(format!("{host}: {ns} {tag} {a:?} {b:?}: {answer}"));
            continue;
        };
        let tree = oracle(ns, tag, a, b);
        if let Some(&(.., expected)) = rows.get(index)
            && tree != expected
        {
            failures.push(format!(
                "the oracle: {ns} {tag} {a:?} {b:?}: {tree:?}, the row says {expected:?}"
            ));
        }
        match tree {
            Tree::Same => counts[0] += 1,
            Tree::Differs => counts[1] += 1,
            Tree::Unknown(_) => counts[2] += 1,
        }
        for (document, same) in DOCUMENTS.iter().zip(answers) {
            let wrong = match tree {
                Tree::Same => !same,
                Tree::Differs => same,
                Tree::Unknown(_) => false,
            };
            if wrong {
                failures.push(format!(
                    "{host}, {document}: {ns} {tag} {a:?} {b:?}: the oracle says {tree:?}, the runtime {same}"
                ));
            }
        }
    }
    eprintln!(
        "{host}: {} inputs, same {}, differs {}, unknown {}",
        inputs.len(),
        counts[0],
        counts[1],
        counts[2]
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    // The generated pairs reach both proven answers.
    assert!(counts[0] > 200 && counts[1] > 200, "{counts:?}");
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn the_oracle_agrees_with_jsdom() {
    let inputs = inputs();
    let file =
        std::env::temp_dir().join(format!("solid-content-oracle-{}.json", std::process::id()));
    std::fs::write(&file, json(&inputs).to_string()).unwrap();
    let output = std::process::Command::new("node")
        .arg(runner_dir().join("content.cjs"))
        .arg(&file)
        .output()
        .expect("node");
    let _ = std::fs::remove_file(&file);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let answers: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).expect("JSON");
    judge("jsdom", &inputs, &answers);
}

const PAGE: &str = r#"<!doctype html><meta charset="utf-8"><pre id="out"></pre><script>
__JUDGE__
document.getElementById("out").textContent = encodeURIComponent(JSON.stringify(judge(document, __ROWS__)));
</script>"#;

/// `text` with its percent escapes decoded (`encodeURIComponent`'s).
fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let hex = std::str::from_utf8(&bytes[at + 1..at + 3]).expect("two hex digits");
            out.push(u8::from_str_radix(hex, 16).expect("hex"));
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).expect("UTF-8")
}

#[test]
#[ignore = "needs a Chromium in SOLID_EQUIV_BROWSER"]
fn the_oracle_agrees_with_a_browser() {
    let Ok(browser) = std::env::var("SOLID_EQUIV_BROWSER") else {
        eprintln!("content oracle: SOLID_EQUIV_BROWSER is not set: no browser check");
        return;
    };
    let inputs = inputs();
    let judge_source = std::fs::read_to_string(runner_dir().join("content.cjs")).unwrap();
    // No `</`, `<!--` or `<script` in the script: every `<` of the rows escaped.
    let rows = json(&inputs).to_string().replace('<', "\\u003c");
    let page =
        std::env::temp_dir().join(format!("solid-content-oracle-{}.html", std::process::id()));
    std::fs::write(
        &page,
        PAGE.replace("__JUDGE__", &judge_source.replace("</", "<\\/"))
            .replace("__ROWS__", &rows),
    )
    .unwrap();
    let output = std::process::Command::new(&browser)
        .args(["--headless", "--disable-gpu", "--no-sandbox", "--dump-dom"])
        .arg(format!("file://{}", page.display()))
        .output()
        .unwrap_or_else(|error| panic!("{browser}: {error}"));
    let _ = std::fs::remove_file(&page);
    let dom = String::from_utf8_lossy(&output.stdout);
    let out = dom
        .split_once("<pre id=\"out\">")
        .and_then(|(_, rest)| rest.split_once("</pre>"))
        .map(|(out, _)| percent_decoded(out))
        .unwrap_or_else(|| panic!("{browser}: no result in {dom}"));
    let answers: Vec<serde_json::Value> = serde_json::from_str(&out).expect("a JSON list");
    judge("chromium", &inputs, &answers);
}

/// The HTML rows Solid renders as `<tag innerHTML={text} />`, in ordinary, table and
/// escapable raw text contexts.
fn solid_rows() -> Vec<Owned> {
    rows()
        .into_iter()
        .filter(|(ns, tag, ..)| {
            *ns == "html"
                && matches!(
                    *tag,
                    "div" | "p" | "span" | "pre" | "ul" | "table" | "tr" | "textarea" | "title"
                )
        })
        .collect()
}

fn input(name: &str, source: &str) -> Input {
    Input {
        path: format!("content-oracle/{name}.jsx").into(),
        filename: format!("{name}.jsx"),
        source: source.to_owned(),
        kind: InputKind::Jsx,
    }
}

fn line<'l>(logs: &'l serde_json::Value, run: &str, suffix: &str, prefix: &str) -> Option<&'l str> {
    let (_, lines) = logs
        .as_object()?
        .iter()
        .find(|(name, _)| name.starts_with(run) && name.ends_with(suffix))?;
    lines
        .as_array()?
        .iter()
        .filter_map(|line| line.as_str())
        .find_map(|line| line.strip_prefix(prefix))
}

fn without_keys(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(" _hk=\"") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 6..];
        rest = &after[after.find('"').map_or(after.len(), |end| end + 1)..];
    }
    out.push_str(rest);
    out
}

/// What Solid leaves for one content: the fresh client's DOM, the server's markup (plain and
/// hydratable, keys dropped) and what a hydrating client keeps.
#[derive(Debug)]
struct Seen {
    dom: String,
    ssr: String,
    ssr_hydratable: String,
    hydrated: String,
}

fn seen(result: &CaseResult) -> Seen {
    assert!(!result.crashed(), "{:?}", result.crash);
    let logs = result.logs.as_ref().expect("the logs");
    let get = |run: &str, suffix: &str, prefix: &str| {
        without_keys(
            line(logs, run, suffix, prefix)
                .unwrap_or_else(|| panic!("no {run} {prefix}: {logs:#}")),
        )
    };
    Seen {
        dom: get("client a:dom", "", "dom mount: "),
        ssr: get("server a:ssr #", "", "html "),
        ssr_hydratable: get("server a:ssrH", "", "html "),
        hydrated: get("hydrate a:domH", "#7", "dom hydrated: "),
    }
}

/// Where the server's trees do not answer as the oracle does: the server's markup (plain SSR,
/// and what a hydrating client keeps) is read by the document parser where it is written, not
/// by the fragment parser in the element, so the oracle's answer is the client's only.
fn server_parts(rows: &[Owned], seen: &[(Seen, Seen)]) -> Vec<String> {
    let mut parts = Vec::new();
    for ((_, tag, a, b, expected), (x, y)) in rows.iter().zip(seen) {
        for (run, left, right) in [
            ("ssr", &x.ssr, &y.ssr),
            ("ssr hydratable", &x.ssr_hydratable, &y.ssr_hydratable),
            ("hydrated", &x.hydrated, &y.hydrated),
        ] {
            let holds = match expected {
                Tree::Same => left == right,
                Tree::Differs => left != right,
                Tree::Unknown(_) => continue,
            };
            if !holds {
                parts.push(format!(
                    "<{tag}> {a:?} {b:?} ({expected:?}): {run} {left:?} / {right:?}"
                ));
            }
        }
        for (text, seen) in [(a, x), (b, y)] {
            if seen.dom != seen.hydrated {
                parts.push(format!(
                    "<{tag}> {text:?}: client {:?}, hydrated {:?}",
                    seen.dom, seen.hydrated
                ));
            }
        }
    }
    parts
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn solid_writes_what_the_oracle_parses() {
    let ours = Backend::parse("ours").unwrap();
    let config = Config {
        a: &ours,
        b: &ours,
        threads: 8,
        save_a: None,
        normalize_keys: false,
        fix_check: None,
        dump: true,
        progress: false,
    };
    let rows = solid_rows();
    let mut cases = Vec::new();
    for (at, (_, tag, a, b, _)) in rows.iter().enumerate() {
        for (side, text) in [("a", a), ("b", b)] {
            let value = serde_json::to_string(text).unwrap();
            let source = format!("export const App = () => <{tag} innerHTML={{{value}}} />;\n");
            cases.push(CaseInput::single(input(
                &format!("row-{at}-{side}"),
                &source,
            )));
        }
    }
    let results = run(&cases, &config);
    let seen: Vec<(Seen, Seen)> = results
        .chunks(2)
        .map(|pair| (seen(&pair[0]), seen(&pair[1])))
        .collect();
    let mut failures = Vec::new();
    for ((_, tag, a, b, expected), (x, y)) in rows.iter().zip(&seen) {
        // The fresh client's tree, serialized: equal for the same tree, apart for another (the
        // harness's DOM log leaves comments out: a difference in comments is the jsdom test's).
        let comments = a.contains("<!") || b.contains("<!");
        let wrong = match expected {
            Tree::Same => x.dom != y.dom,
            Tree::Differs => x.dom == y.dom && !comments,
            Tree::Unknown(_) => false,
        };
        if wrong {
            failures.push(format!("<{tag}> {a:?} {b:?}: the oracle says {expected:?}, the client leaves {:?} and {:?}", x.dom, y.dom));
        }
    }
    eprintln!(
        "content oracle, where the server's tree parts from the client's:\n{}",
        server_parts(&rows, &seen).join("\n")
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn the_rows_are_the_oracles_answers() {
    for (ns, tag, a, b, expected) in rows() {
        let (a, b) = (a.as_str(), b.as_str());
        assert_eq!(oracle(ns, tag, a, b), expected, "{ns} {tag} {a:?} {b:?}");
        assert_eq!(
            oracle(ns, tag, b, a),
            expected,
            "{ns} {tag} {b:?} {a:?} (swapped)"
        );
    }
}

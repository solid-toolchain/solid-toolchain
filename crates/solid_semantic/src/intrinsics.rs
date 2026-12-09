//! F4, built-ins visibly replaced ([`Intrinsics`]): whether a module may replace or observe a
//! built-in it relies on (`setTimeout`, `addEventListener`, `Array.prototype.map`, ...).
//!
//! **The premise** (the owner's ruling): a built-in is intact unless this module visibly writes
//! or shadows it. A replacement in another module, or by a test runner's fake timers, is the
//! unseen caller's premise, like a component's lifetime: it does not count. A replacement the
//! module shows makes every path that relies on that built-in silent.
//!
//! **The answer.** [`Intrinsics::intact`]`(group)` holds only when the module is not
//! [opaque](Intrinsics::opaque) and none of these routes touches the group ([`Builtin`] lists
//! each group's names):
//!
//! 1. **A global written**: an unresolved reference written (`setTimeout = …`, `onclick = …`),
//!    or deleted (`delete setTimeout`, a script's).
//! 2. **A global shadowed**: any binding of the module named like one of the group's globals
//!    (a local, a parameter, a function, a class, an import; not a type alone).
//! 3. **A member written by name, on any receiver**: an assignment (any operator, in a pattern,
//!    a `for … in/of` head, through TypeScript's wrappers), an update or a `delete` whose target
//!    names one of the group's globals or members (`Array.prototype.map = …`,
//!    `e.view.setTimeout = …`, `el.onclick = …`).
//! 4. **A member defined by a subclass**: a class with an `extends` clause that defines one of
//!    those names (`class A extends Array { map() {} }`); a timer's or listener's name as any
//!    object key (`{ setTimeout: … }`, a patch for `Object.assign`). A computed key the module
//!    cannot tell is any of those names (#333): an object's or a class member's (`{ [k]: f }`,
//!    `class { static [k] = f }`), or a fresh literal's written member (`const o = {}; o[k] =
//!    f`; a `delete` puts nothing), or a pair's key given `Object.fromEntries` written in place
//!    (`Object.fromEntries([[k, f]])`, `new Map([[k, f]])`: #342), or one the module builds
//!    another way (#348: a `const` holding the pairs or a pair, `ks.map((k) => [k, f])`,
//!    `reduce`, the pairs its `push`, `unshift`, `splice` or an element's `=` add, a spread of
//!    them, `filter`, `concat` or another method keeping them,
//!    `Object.groupBy(xs, (x) => …)` with its callback in place; entries the module does not
//!    build, a parameter's or `new FormData(f)`, are an unseen value's). Told are the keys [`Intrinsics::opaque`]'s list tells, and a
//!    text with a character no name has (`` `data-${k}` ``, `"aria-" + k`); a binding or a
//!    symbol that may not name nothing there makes the key any.
//! 5. **Every group at once**: a computed member written with a key the module does not spell
//!    or fold to a string (`o[k] = …`; not a number literal; `o["set" + "Timeout"] = …` is that
//!    name's, route 3, and the name's checks below), `Object.assign`, `Object.defineProperty(ies)`,
//!    `Object.setPrototypeOf`, `Reflect.set`, `Reflect.defineProperty`,
//!    `Reflect.deleteProperty`, `Reflect.setPrototypeOf`, `__defineGetter__`/`__defineSetter__`,
//!    each on anything but a fresh literal (an object or array literal, or a `const` initialized
//!    with one; an array's then touches [`Builtin::ArrayProto`] alone: its own key may shadow a
//!    method), but `Object.assign` whose every source is an object literal written in place
//!    with plain properties of spelled keys (A1, [`Scan::assign_writes`]: `Object.assign(Root,
//!    { Trigger })` is `Root.Trigger = Trigger`, route 3's; not a spread, a method, a getter or
//!    a setter, a key the module cannot tell, `__proto__` or `prototype`, nor where the module
//!    touches [`Builtin::ObjectStatics`], which may make `Object.assign` another function);
//!    one of those writers held other than as a direct callee (`const d =
//!    Object.defineProperty`, `Object.assign.call(…)`, `.bind`, an argument,
//!    `x.__defineGetter__` held, a destructuring key `{ __defineGetter__ }`); `Object` or
//!    `Reflect` read other than as `Object.name` (an alias, `const { assign } = Object`, may do
//!    any of those); a built-in prototype held as a value (`Array.prototype`, `x.__proto__`,
//!    `Object.getPrototypeOf(x)` other than read through `.name`), written through
//!    (`Object.prototype.then = …`), or given its own method's call (`Array.prototype.push(f)`,
//!    `x.__proto__.valueOf()`: it may write the prototype or return it); a `__proto__` written.
//!    **A prototype reached by reflection** (#290), whatever is done with it, a read alone
//!    too (the walk does not follow what a reflective call hands out: a prototype, a
//!    descriptor, an accessor): a string the module spells, anywhere, that is `prototype`,
//!    `__proto__`, `Object` or `Reflect` (a literal, a template with no substitution, a `const`
//!    initialized with one, a concatenation or a template the module folds to one, spread or
//!    in an argument list: `Reflect.get(Array, "prototype")`, `x.__lookupGetter__("__proto__")`,
//!    `Object.getOwnPropertyDescriptor(A, "prototype")`, `Reflect.get(g, ...["Reflect"])`),
//!    or spelled as an identifier the program turns into that string: an object's or a class
//!    member's key (`for (k in { prototype: 0 })`), a method's, a binding's, an export's or an
//!    enum member's name (`function prototype() {}`'s `name`), a component's prop (`<B
//!    prototype={…} />`); other than an operand of `===`, `!==`, `==`, `!=` or `in`, a `case`'s
//!    test (a comparison narrows nothing the premise does not already leave to the caller), an
//!    object literal's `__proto__:` (it sets the literal's prototype: no key) or the key of a
//!    followed prototype (`Array["prototype"]`); a member `prototype` of anything but a global
//!    or a class or function the module declares, never written nor redeclared (`const A =
//!    Array; A.prototype`, an import's, `Object.getOwnPropertyDescriptors(Array).prototype`); a
//!    destructuring key `prototype` or `__proto__`; `getPrototypeOf`, `__lookupGetter__` or
//!    `__lookupSetter__` held other than as a direct callee (`Object.getPrototypeOf.call(…)`,
//!    an alias, a destructuring key). A prototype is followed through an optional chain too
//!    (`Array?.prototype`, `Object.getPrototypeOf?.(x)`). A key built at runtime from no string
//!    the module spells (`["proto", "type"].join("")`) is a key the module cannot tell: opaque
//!    (#328, below).
//! 6. **Timers only**: a canceller named anywhere (`clearTimeout`, as a global, a member, a key
//!    or in a string): its handle is guessable (`for (let i = 0; i < 99; i++) clearTimeout(i)`);
//!    a timer's name in a string; `Promise` written or shadowed, a member of it written
//!    (`Promise.resolve = …`), `Promise` held other than called, constructed, read through
//!    `.name` or as `instanceof`'s right side (`const P = Promise`), or `then`/`catch`/`finally`
//!    written (the microtask queue and the timers interleave). A member named `Promise` on any
//!    receiver counts as the global (`g.Promise.resolve = …`, `const P = g.Promise`: `g` may
//!    be an alias of the global object, #341 G3).
//! 7. **The DOM only**: an observer named anywhere (`MutationObserver`, any `…Observer`, as a
//!    global, a member, an import's name or in a string); a legacy mutation event's name in a
//!    string or a JSX `on:` attribute (`DOMAttrModified`, `DOMNodeInserted`, ...: its listener
//!    sees the DOM's writes synchronously, in order, with nothing patched; #350 review); a custom element (a tag with `-`, an `is` attribute,
//!    `<slot>` or `slot`, `customElements`, `createElement` of a name with `-` or with options,
//!    `component="x-foo"`, `component={"x-foo"}` or a template with no substitution, a class
//!    extending a DOM global).
//! 8. **`Symbol` only**: a member of the global `Symbol` written (`Symbol.for = …`; the
//!    well-known symbols are not writable), or `Symbol` held other than called or read through
//!    `.name` (`const S = Symbol`); a member named `Symbol` on any receiver too (#341, G3).
//!
//! **A global** is an unresolved reference, or one that resolves only to ambient `declare`s
//! (`declare const window: any`: TypeScript emits nothing for it, #341 G4), for every route.
//!
//! 9. **The conversions, `Object.prototype` and the errors** take routes 1 to 5 by their names
//!    ([`CONVERSIONS`] and `stringify`, [`OBJECT_PROTO_MEMBERS`], [`ERRORS`],
//!    `captureStackTrace` and `stackTraceLimit`), and route 4's object keys for the conversions'
//!    and the errors' names and members (`patch(JSON, { stringify })`,
//!    `patch(Error, { captureStackTrace })`). `Object.prototype` has no global of
//!    its own (`Object = …` leaves `{}`'s prototype as it was): every write of a key of its own
//!    choosing goes through route 5 (the prototype held, written through, reflected, a
//!    `__proto__`, a key writer on anything but a fresh literal), which touches every group;
//!    and a string that holds `prototype`, `Prototype` or `__proto__` anywhere (code an unseen
//!    evaluator may run: `vm.runInThisContext("Object.prototype.keyed = 1")`) touches it, as a
//!    timer's name does the timers. A string naming a conversion or an error is not counted
//!    (`"Error: " + m` is everywhere): an unseen evaluator of it is the premise's.
//! 9. **`Proxy`** (M14-P2) takes routes 1 to 3 and 5 by its one name: `Proxy` written or
//!    deleted as a global, shadowed by a binding of the module, or written as a member on any
//!    receiver (`g.Proxy = …`). It has no prototype and no member Solid's code reads.
//! 10. **Diagnostics** (what Solid's development build runs to warn of a store write outside
//!     its setter): routes 1 to 3 and 5 by the names of its globals (`console`,
//!     `RegExp`, `Set`, `WeakMap`) and members (`add`, `exec`, `get`, `has`,
//!     `next`, `set`, `test`, `toLowerCase`, `warn`), and route 4 for those members.
//! 11. **StoreRead** (what Solid 2.0.4's development build runs, besides the other groups, in a
//!     store proxy's `get` trap on an untracked read: the shared record of Solid copies
//!     `globalThis.Solid$$copies`, the async-tail stack walk's `WeakRef`s, `Map` and call
//!     sites): routes 1 to 3 and 5 by the names of its globals (`Map`, `WeakRef`) and members
//!     (`copies`, `running`, `deref`, `getFunctionName`), and route 4 for those members.
//!
//! **What the new groups prove** (checked on node 26, M11):
//!
//! - [`Builtin::Conversions`]: `String(x)`, `Number(x)`, `Boolean(x)`, `BigInt(x)` and
//!   `JSON.stringify(x, …)` are the realm's own, so a call that returns gives a primitive
//!   (`JSON.stringify` a string or `undefined`; `BigInt` a bigint; the others their type). A
//!   call may still run code and throw: `String(x)`, `Number(x)` and `BigInt(x)` run `x`'s
//!   `Symbol.toPrimitive`, `toString` or `valueOf` (a getter or a `Proxy` trap on the way) and
//!   throw a `TypeError` when those return an object; `Number` and `BigInt` throw on a symbol,
//!   `BigInt` on a fraction; `JSON.stringify` runs `toJSON`, getters, a replacer and throws on
//!   a cycle or a bigint. `Boolean(x)` alone runs nothing and never throws (no trap is read).
//!   Whether those methods are written is [`Intrinsics::conversions_written`]. `new String(x)`
//!   is an object: the group proves calls, not constructions.
//! - [`Builtin::ObjectProto`]: `Object.prototype` has gained no key and changed none this
//!   module shows, through a route above. A key written on an unseen value that is
//!   `Object.prototype` (`imported.keyed = true`) is the premise's, as an import's value is;
//!   one of its own methods so written is not (route 3: `imported.toString = …`).
//! - [`Builtin::Error`]: the constructors of [`ERRORS`] are the realm's own: `new E(m)` and
//!   `E(m)` give an `E` (`instanceof E` holds while [`Builtin::FunctionProto`] and route 5
//!   leave `Symbol.hasInstance` alone), running only `m`'s string conversion and the options'
//!   `cause` read (a getter); `Error.prototype` is reached through route 5 only. Its `message`
//!   and `name` written on an unseen alias are the premise's: construction reads neither.
//!
//! [`Intrinsics::opaque`] (nothing is intact) holds when the module reaches the global object
//! or code built from a string at all:
//!
//! A member's name counts wherever the module reads it: a static or spelled computed member
//! (`x.constructor`, `x["constructor"]`), or a key of a destructuring pattern, a binding's or an
//! assignment's, nested or with a default (`const { constructor: F } = f`,
//! `({ defaultView: { eval: e } } = document)`). A computed key spells its name, read or
//! written, when it is a `const` initialized with a string (`const k = "count"; s[k] = 1`).
//!
//! - **A key the module cannot tell** (#328): it may be `constructor` (the `Function`
//!   constructor), `defaultView` (the global object), a canceller, on any receiver (every value
//!   reaches a constructor): a computed member read (`f[k]`, `document[k][j]`, `x?.[k]`; a
//!   written member is route 5's, but a logical assignment's, whose value is the member read
//!   when it short-circuits: `(document[k] ||= 0)`) or a computed key of a destructuring
//!   pattern (`const { [k]: w } = document`), whose key is neither a string the module spells
//!   or folds to (then it is that name, read: `x["constr" + "uctor"]`) nor a value that names
//!   nothing: a number, a bigint, a boolean, `null`, `undefined`, a `typeof`'s string, an
//!   arithmetic, bitwise, comparison or unary result, a concatenation of those, a symbol of
//!   the built-in `Symbol` (`x[Symbol.iterator]`, `Symbol("…")`, `Symbol.for(…)`, where
//!   [`Builtin::Symbol`] is intact), a `Math` function's result or `Number(…)`'s (R2: a
//!   number, where [`Builtin::Conversions`] is intact and the module leaves `Math` and its
//!   members alone, `Scan::math_written`), or a binding only ever holding one (declared alone with an
//!   initializer, never redeclared, every write `=`, `op=` or `++` given one: a loop's counter,
//!   `for (let i = 0; i < n; i++) x[i]`); or a choice among such keys (R1: `c ? "a" : "b"`,
//!   `k || "a"`, `k ?? "a"`, `x && "a"`, each operand that may be its value told: `&&`'s left
//!   is its value only when falsy), which names each candidate, through every route a name
//!   takes (a call's by its callee's name, `Promise` and `Symbol` on any receiver; W1 takes a
//!   single name); or (R6) a `for … of` loop's variable, never written nor redeclared, over
//!   an array literal of strings the module spells (and numbers), in place or a `const` that
//!   keeps them (never written, redeclared or exported; every reference a loop's right side, a
//!   spread, an element read or a member of [`KEEPS`]: not `push` nor `map`, whose callback
//!   gets the array, nor `sort` or `reverse`, which return it, nor a key the module cannot
//!   tell), where [`Builtin::ArrayProto`]
//!   is intact (the loop runs the array's iterator): each of those strings. Not told: a
//!   parameter (`(k) => o[k]`), a call's
//!   result, a `for … in` key, an import, a TypeScript assertion (`k as "a" | "b"`). But
//!   (R3) a read whose value is only converted, compared, tested or dropped hands what it
//!   reads to nothing, whatever its key ([`Scan::quiet`]): an operand of `!`, `typeof`,
//!   `void`, `-`, `+`, `~`, of a comparison, an arithmetic or bitwise operator, `in`'s left, an
//!   untagged template's substitution, a test (`if`, a loop's, `?:`'s, a `switch`'s and its
//!   cases), a dropped value (a statement, a sequence's but the last, a `for`'s init and
//!   update), an argument of the global `String`, `Number` or `Boolean` (where
//!   [`Builtin::Conversions`] is intact), a `?:`, `||`, `??` or `&&` so used (each operand
//!   that may be its value), and (R3b) a callback's result (not an `async` one's, nor a
//!   generator's) that a real array's `every`, `filter`, `find`, `findIndex`, `findLast`,
//!   `findLastIndex` or `some` tests (an array literal, `Array.from`/`Array.of`, a real array's
//!   `map`/`filter`, or a `const` holding one that never escapes: no `sort`, `reverse`,
//!   `fill` or `copyWithin`, which return it, no callback that may get it but an arrow with
//!   fewer parameters, [`Scan::handed`]), where
//!   [`Builtin::ArrayProto`] is intact); never one called, stored, returned, passed, spread,
//!   thrown, awaited, yielded, iterated, rendered, given to a tag or `instanceof`, or a
//!   further member's object. The same
//!   key given `Reflect.get` or `Object.getOwnPropertyDescriptor` (`Reflect.get(document,
//!   "default" + "View")`; a told one reads its name on the receiver); `Reflect`'s `get`,
//!   `getOwnPropertyDescriptor`, `apply` or `construct`, or `Object`'s `values`, `entries` or
//!   `getOwnPropertyDescriptor(s)`, held other than as a direct callee; `Object.values`,
//!   `entries` or `getOwnPropertyDescriptors` of anything but an object or array literal with
//!   no spread written in place (`Object.values(document)[0]` is `location`).
//! - **The global object**: an unresolved `globalThis`, `window`, `self`, `top`, `parent`,
//!   `frames`, `opener`, `open`, `global`, `Function`, `eval`, `event` (its `currentTarget`
//!   during a dispatch on the window), `content` or `_content` (Firefox's aliases of the
//!   window, #341 G2); `this` in a function (not an arrow, an arrow of it too) given to
//!   `setTimeout` or `setInterval`, as a global or a member, written in place or a binding
//!   (HTML's timers call it with the global object as `this`, #341 G1); but not `window`,
//!   `self`, `globalThis` or `global` read only for one spelled member (W1,
//!   [`Scan::global_read`]: `window.setTimeout(f)`, `(globalThis as any).fetch`,
//!   `window?.["innerWidth"]`), which counts as the bare global it names for every route above
//!   (`window.Promise.resolve = …` is Timer's, `const l = window.location` a navigation held):
//!   unless written in any position (`window.x ||= 1`), named by no identifier
//!   (`window["0"]`, a frame's name: a child window), or named like a route, a listener
//!   (`currentTarget`), `valueOf` (the global object), `event`, `content` or an accessor's
//!   lookup or definer; the global object's own
//!   `addEventListener`, `removeEventListener` or `dispatchEvent` read unqualified (its
//!   listener's `currentTarget`), a global `on…` handler written; a member `addEventListener`,
//!   `removeEventListener`, `dispatchEvent` or `when` on any receiver held other than as a
//!   direct callee, tested, written, read through a member other than `call`, `apply` or
//!   `bind`, or given its own object (a binding never written) as the receiver
//!   (`const f = document.addEventListener`, `.call(null, …)`, a destructuring key,
//!   `Reflect.get(el, "addEventListener")`: called unbound, it is the global object's, #342); a member a `<body>` or
//!   `<frameset>` reflects onto its window ([`WINDOW_HANDLERS`]: `document.body.onresize`,
//!   `prop:onmessage`, an object's key `"prop:onload"` for Solid's spread, or a computed key
//!   the module cannot tell that begins with `prop:` and the start of such a name, `` `prop:${k}` ``:
//!   #342, #348) written with a value that may be a function reading its `this`, a
//!   parameter or `arguments` (the window calls it with itself as `this` and an event whose
//!   `currentTarget` it is: anything but a primitive, or an arrow, a function or a function
//!   binding never written that reads none of those), or written in a pattern, a loop's head or
//!   an update; a member `defaultView`,
//!   `view` (`UIEvent.view`), `contentWindow`, `opener`, `composedPath`, `constructor` (the
//!   `Function` constructor), `eval`, `Function`, `prepareStackTrace`, `getThis` or
//!   `getFunction` (a V8 call site's receiver); a `with` statement; `this` in a possible classic script (sloppy code's `this`
//!   is the global object: [`crate::script::is_script`]); in one, a top-level `var` named like
//!   one of those globals (`var self; g(self)`, `var window`: the global object's own
//!   property, which the `var` leaves as it is, #342), counted as that global for every route,
//!   and so are `location` and the `on…` handlers, whose setters its initializer or loop head
//!   calls (`var location = u` navigates, `var onload = f` is the window's handler).
//!   F4 knows a file is a module only by its module syntax: no `import` or `export`, it may
//!   be loaded as a classic script.
//! - **Code from a string**: a member `innerHTML`, `outerHTML`, `insertAdjacentHTML`, `srcdoc`,
//!   `createContextualFragment`, `setHTMLUnsafe`, `parseHTMLUnsafe`, `parseFromString`,
//!   `execCommand`, `write` or `writeln`, or `textContent`, `innerText`, `text` or `nodeValue`
//!   written (a script element's text, an `Attr`'s); a member `attributes`,
//!   `getAttributeNode(NS)`, `setAttributeNode(NS)` or `evaluate` (an XPath result): each
//!   hands out an `Attr`, whose `value` written is the attribute's (#328:
//!   `b.toggleAttribute("onclick"); b.getAttributeNode("onclick").value = s`); the same names
//!   as JSX attributes (but `innerHTML` or `textContent` on a childless native element other
//!   than `<script>` and `<style>`, with no spread, `children` or `is` attribute, given a number
//!   or a string spelled in place with no `<`, `&` (a quoted one's, decoded) or `\`: that text
//!   alone, #232 part A, #361); `setAttribute`, `setAttributeNS`, `createAttribute(NS)` or
//!   `toggleAttribute` of a name the module does not spell, of an `on…` name (any case) or
//!   `srcdoc`; `createElement(NS)` of a tag the module does not spell; one of those seven held
//!   other than as a direct callee (`el.setAttribute.call(…)`, an alias, a destructuring key);
//!   a member `open` called with a first argument that is not a URL the module tells (as a
//!   navigation's, below: `document.open(url, "_self", "")` is `window.open`), or given three
//!   arguments or a spread where its result is not dropped by a statement (it returns a window,
//!   whatever its URL: #342); the same `open` by reflection (`x.open.call(r, u, …)` as the
//!   direct call, its arguments shifted; `.apply`, `.bind`, `Reflect.apply(x.open, …)`: any),
//!   or through a binding that holds it (#348: `const o = d.open`, `const { open } = d`, `o =
//!   w.open`, and their aliases, `const o2 = o`) called (`o(u, n, f)` as `x.open(u, n, f)` on
//!   an unknown receiver, `o.call(d, u, n, f)` as `x.open.call`; a holder only read,
//!   `props.open ? … : …`, calls nothing); the global `document`'s `open` (or a holder of it)
//!   held other than called, through `.call` or `.apply`, or as a holder's value (#348:
//!   `run(document.open, u)`: another function may call it with three arguments,
//!   `window.open`'s; an `open` read off another receiver and passed on,
//!   `setOpen(props.open)`, is left),
//!   but on a
//!   module `const` object literal that owns it (R5, [`Scan::own_open`]: no spread, no
//!   computed key, every `open` a method or a function or arrow value; never written,
//!   exported nor redeclared, every reference a member read, no function of it reading its own
//!   `this`, no member `open` written on any receiver, no key the module does not spell
//!   written); a
//!   `<script>` element; a JSX `on…` attribute (any case) given a string, or any `attr:on…`;
//!   a JSX attribute's value the compiler folds into the markup (its static evaluation, taken
//!   wide: a binding never written for its initializer, wherever it is read), under an `on…`
//!   name other than `prop:on…` (an inline handler, #274), or as a string that is code
//!   (`<a href={"javasc" + "ript:…"}>`), on any element, or where the evaluation cannot tell
//!   (past its budget, a `var` initialized twice) other than for an inert attribute (`class`,
//!   `title`, `alt`, `placeholder`, `aria-…`, any case, no namespace) of a native element (a
//!   lowercase tag with no `-`): its value is escaped into the markup, where no text runs code
//!   (past the budget its text is not read, so a timer's name or `…script:` built there goes
//!   unseen, as a string the module builds at run time outside JSX does);
//!   a JSX string's character references
//!   decoded as the compiler decodes them (`href="jav&#97;script:…"`); a JSX `on…` attribute
//!   whose name is not Solid's event (`onerror`, `ONCLICK`: `setAttribute`'s) given anything but
//!   `null`, `undefined`, a function written in place, or a binding proven to hold one where no
//!   member named `toString` or `valueOf` and no key the module does not spell is written;
//!   `setTimeout`/`setInterval` (a global or a member) read other than as a direct callee (an
//!   alias, `setTimeout.call`, `(0, setTimeout)`, an argument, a destructuring key), or called
//!   with a first argument other than a function, an arrow or a binding the module proves holds
//!   one (a function declaration with a body or a `const` initialized with a function or an
//!   arrow, never written nor redeclared; or one of the first two plain parameters of an arrow
//!   passed straight to the global `new Promise`, never written nor redeclared, where `Promise`
//!   is not assigned, no member named `Promise` and no key the module does not spell is
//!   written: the resolving functions): a whitelist, so a call, a member, a `let`, another
//!   parameter, a global or a spread is taken for a string; an `import()` of a
//!   specifier the module does not spell, or of a `data:`, `blob:` or `javascript:` one (as
//!   the URL parser reads it: leading C0 controls and spaces, tabs and newlines dropped, any
//!   case), and the same for each URL of a classic worker's `importScripts` (a global or a
//!   member, #342), or `importScripts` held other than as a direct callee; a
//!   navigation to a URL the module does not spell (`location`, `href`, `src`, `action`,
//!   `formAction` or `data`, an `<object>`'s URL (#348: Chrome 152 does not run a
//!   `javascript:` one there, other engines unverified), by name or by a `const` key, written
//!   in any position (a pattern, a loop's head, an update, a compound assignment) other than a
//!   direct `=` or a logical assignment of a string, number, boolean or `null` literal, on
//!   anything but a fresh literal (`const o = {}; o.href = f` is no element's, unless the
//!   literal is spread: `<a {...o} />`, `spread(el, o)`); `protocol` so
//!   written, or given a spelled `…script` (G6, #348: `a.href = "x:go()"; a.protocol =
//!   "javascript"; a.click()` runs `go()`, jsdom 26 and Chrome 152), as a member, an
//!   `Object.assign` key, `prop:protocol` or a spread's; `navigation.navigate(u)` given a URL
//!   the module does not tell (#348: Chrome 152 rejects a `javascript:` one, other engines
//!   unverified); `location.assign`/`replace` given
//!   anything else, or held other than as a direct callee; the global `location` or `document.location`
//!   held other than as a member's object or a written member; `setAttribute(NS)` of one of
//!   those names, `xlink:href` too, given a value the module does not spell, or
//!   `createAttribute(NS)` of one; the same names as an element's JSX attribute (a tag the
//!   compiler builds, `<My-Link>` too, or one given a `component` attribute; any case,
//!   `xlink:href`, `attr:` and `prop:` too, not `on:`, `oncapture:`, `use:`, `bool:`, `class:`
//!   or `style:`) given a value the module does not tell (#308): told is a string, number,
//!   boolean, `null` or `undefined` it folds to, following a `const` or a `let` never written
//!   but never a `var` (one declared in a branch that did not run is `undefined`), the branch
//!   a test so folded takes (either where it does not fold), the right of `&&` (its left is
//!   returned only when falsy), or a concatenation or template whose leading string has a
//!   character no scheme has once the URL parser's leading C0 controls and spaces and its tabs
//!   and newlines are dropped (`` `/user/${id}` ``, `"mailto:" + m`: no scheme or a spelled
//!   one); `<a href={url()}>` is not; never a native HTML `<img>`'s `src` (or `attr:src`,
//!   no spread, no `is`: an image's source runs no `javascript:` URL, lane B part 14,
//!   Chromium, `solid_equiv`'s `image_source_url`); an SVG `<animate>` or `<set>` of `href` (any case,
//!   `xlink:href`, or an `attributeName` the module does not spell) whose `values`, `to`,
//!   `from` or `by` is not a value it so folds to); a
//!   string holding `script:` (a `javascript:` URL), `<script`, or the tag name `script`
//!   (case, white space and control characters ignored);
//!   a `<meta>`'s `content` the module does not fold to a string, where its `http-equiv` may
//!   be `refresh` (one it does not spell, or a spread: #314);
//!   a JSX spread of an object literal on an element (#314, #283 item 3), each key as Solid
//!   2.0.4's `assignProp` writes it ([`Scan::spread_prop`]): `on` and an upper-case letter a
//!   listener (nothing), `prop:X` and `innerHTML`, `textContent`, `innerText` the member (as
//!   route 3 and the code members above), anything else `setAttribute`'s (an `on…` key given
//!   anything but `null`, `undefined` or a function, `srcdoc`, a navigation given a URL the
//!   module does not tell); a key it cannot tell is code unless every value holds a `-`, no
//!   `:` and does not begin with `on` (`` `data-${k}` ``) or names nothing; a component's
//!   spread as its attributes (`innerHTML`, an `on…` string); the same of a `const` (or a
//!   `let` never written) holding an object literal (#348: `const o = { onload: s }; <img
//!   {...o} />`), and then any key it is given that the module cannot tell (`o[k] = s`,
//!   `Object.assign(o, x)`), and each key it is given judged as the spread writes it
//!   (`o.onclick = s`, `o["prop:innerHTML"] = s`, `o["xlink:href"] = u`; review of #348; a
//!   holder aliased or handed out is not followed, as a bare spread); a spread inside the
//!   literal, or
//!   a bare spread (`<a {...p} />`), is left to a ruling (#314: +55 opaque corpus modules);
//!   Solid's DOM helpers imported by name or as a namespace from `@solidjs/web` or
//!   `solid-js/web` (or bound off that namespace, `const { spread } = web`;
//!   [`Scan::web_call`]: `setAttribute`, `setAttributeNS`, `ssrAttribute`,
//!   `ssrElementAttribute` as the element's `setAttribute`; `setProperty`,
//!   `setStatefulProperty` a member written; `spread`, `assign`, `ssrElement` of a literal, or
//!   of an arrow returning one, as a JSX spread, `ssrElement` of a tag the module does not
//!   spell; `template` of markup the module does not spell or that holds an inline handler,
//!   `ssr` so, or given any hole; their markup's text as the HTML parser decodes its
//!   character references too, #348: `href=java&#x73;cript:…`), or one held other than as a
//!   direct callee, or a namespace of the module held other than read for a member that is
//!   no helper, called, destructured or inspected by `typeof` (#348: `run(web)`, `export { web }`);
//!   `Object.assign`'s literal source where A1 does not apply, on anything but
//!   a fresh literal, with a code key (a getter's too: `{ get innerHTML() {…} }`), a
//!   navigation's or `protocol`'s not given a spelled string (#348).
//! - **An evaluator reached** (#348): Node's `vm` imported, re-exported (`export *` too),
//!   `import()`ed, or given to any call (`require("vm")`, `module.require`, `createRequire(u)`'s
//!   require, `process.getBuiltinModule`); a global `require` or `getBuiltinModule` given a
//!   specifier the module does not spell; a member `_compile` (`Module#_compile` runs its
//!   string), unless it resolves to an inline literal's own method: opaque for the groups,
//!   as the global object reached is; the DOM globals
//!   are judged by the strings the module spells, as for any evaluator.
//!
//! **The DOM globals** ([`Intrinsics::dom_global_intact`], gaps-server-rules E): whether the
//! module may install or replace one of [`INSTALLABLE`] (`document`, `window`, ...) on the global
//! object, for a rule that claims a read of one throws where no DOM is installed. Unlike the
//! groups, reaching the global object does not count: holding `globalThis`, `window` or an
//! imported global object, passing it on, or reading its members installs nothing (an unseen
//! callee that writes it is the premise's, ruling U). A name is not intact when:
//!
//! - it is written or deleted as a global (`document = …`), or declared in a possible classic
//!   script (whose top-level `var` and function are the global object's);
//! - a member named so is written on any receiver, in any write position, or by `prop:` on an
//!   element (`globalThis.document = …`, `g.document ??= …` on an imported `g`), or it is an
//!   object literal's key (a value's, a method's, a getter's or a setter's) or a class
//!   member's (a field, a method or an accessor, static or not: a descriptor copier copies the
//!   non-enumerable ones too) (a patch an unseen copier may put
//!   on the global object: `assign(globalThis, { document })`, `util._extend(globalThis, new
//!   (class { document = … })())`);
//! - a string the module spells names it as a word (code a module may evaluate: `vm`'s
//!   `runInThisContext("document = …")`);
//!
//! and every name is not intact on route 5 (`Object.assign(globalThis, …)`,
//! `Object.defineProperty(globalThis, …)`, `g[k] = …`, a prototype written: the global object
//! inherits `Object.prototype`; a string spelling `Object` or `Reflect` among them), on a member
//! or destructuring key named `Object` or `Reflect` (`globalThis.Reflect.set(…)`, `const {
//! Object: O } = globalThis`, `Reflect.get(globalThis, "Reflect")`: the statics reached where
//! route 5 cannot follow them; for the groups too), on an object's or class field's computed key
//! the module does not spell, and wherever the module runs code from a string (the second
//! list of [`Intrinsics::opaque`], and `eval`, `Function`, a member `eval`, `Function`,
//! `constructor` or `getFunction`, a `with` statement).
//!
//! Left to ruling U (unseen code installs nothing): a key built at runtime with no key the
//! module spells (`Object.fromEntries`, `JSON.parse`, a fresh object written as `o[k] = …`)
//! handed to an unseen copier. A value read through a key the module cannot tell
//! (`globalThis[k]`) is opaque (#328): it may be the `Function` constructor.
//!
//! **Not a replacement**: calling or reading a built-in (`setTimeout(fn)`, `[1, 2].map(f)`,
//! `el.addEventListener("click", f)`, `document.body`); an object's own method of an unrelated
//! name; a computed member read whose key names nothing (`xs[i]`, `x[Symbol.iterator]`); a
//! `Proxy` or an instance's own type (the receiver's question, not the built-in's); `typeof`
//! of a global, through parentheses and TypeScript's wrappers (`typeof window !==
//! "undefined"`, `typeof setTimeout`): a string naming its type, the value neither held nor
//! called (the global object's getter for it is a built-in or the premise's; `window` reached
//! otherwise, `typeof window.Array` or `window.Array.prototype[k] = …`, still counts).
//!
//! **Cost.** Two walks of the module (its declarators first), constant work per node (a JSX
//! attribute's static evaluation visits at most `FOLD_BUDGET` nodes, and its URL check as many, a binding's fold is
//! computed once, and a folded string is a constant-size summary of its names and ends, so a
//! long one is read once), and one pass over its symbols and their references.
//!
//! **Keys TypeScript tells (R4b, RW1).** A key the walk cannot tell (`xs[i]`, `m[seg.type]`,
//! `xs[t.index()]`) is told by its type where every value it admits names nothing a route
//! reads ([`Intrinsics::find_keys`], [`inert_key_name`]): a number, a bigint, a boolean,
//! `null`, `undefined`, or a string literal F4 reads as nothing. The keys are found by one more
//! walk; [`Intrinsics::find_told`] is the verdict where each is told, a third. A told read
//! names nothing; a told write (`o[i] = v`, `delete o[i]`) touches the prototypes of arrays and
//! objects and the DOM's (a number may index an array, a literal an element's own member) on
//! anything but a fresh literal, whose patch names nothing. Only keys whose type is the type of
//! every value they hold: a binding asked at its declaration (a parameter with no default, an
//! unannotated `const` whose initializer asserts nothing; never written nor redeclared), a
//! member or a method's return at its name, where no call is handed the chain's root and none
//! calls another of its methods (a user type guard narrows, `asserts x is T` too). The type
//! layer answers each where the file is checked, reports nothing, and declares the member in
//! checked code (`solid_check`'s `Ask::KeyNames`); the rules see the told verdict only then.
//!
//! The residual, every type fact's premise: a caller in JavaScript or through `as any`, a
//! declaration file that does not describe its package, a property written through a cast or
//! through a wider alias of its object (TypeScript's property covariance:
//! `const b: { i: number | string } = a; b.i = "constructor"`), a method's parameter narrower
//! than the method type it implements (method bivariance: `{ run(k: "a") {} }` as
//! `{ run(k: string): void }`), a cast in another function (`pick(s)` returning `s as "a"`),
//! an array written through a wider alias. A cast where the key's value is produced is
//! refused: an initializer's (`as T`, `<T>x`, a JSDoc `/** @type {T} */ (x)`), and an asserted
//! callee or argument of the call a callback parameter is given by (`(Object.keys(o) as K[])
//! .forEach((k) => …)`).

use std::cell::RefCell;

use oxc_ast::StaticPropertyName;
use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::{Scoping, SymbolFlags};
use oxc_span::{GetSpan, Span};
use oxc_str::JSStr;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use oxc_syntax::xml_entities::XML_ENTITIES;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::entities::decode_jsx_attribute_entities;
use crate::jsx::{is_component_tag, is_event_name};
use crate::shadowing::shadows;
use crate::static_value::format_number;

/// A group of built-ins a consumer relies on ([module documentation](self)).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Builtin {
    /// `setTimeout`, `setInterval`, `queueMicrotask`, `requestAnimationFrame`,
    /// `requestIdleCallback`, `setImmediate` and their cancellers; `Promise`'s jobs.
    Timer,
    /// `addEventListener`, `removeEventListener`, `dispatchEvent`, the `on…` properties.
    Listener,
    /// `Array` and `Array.prototype`'s methods.
    ArrayProto,
    /// `Function.prototype.call`, `apply`, `bind`.
    FunctionProto,
    /// `Object`'s and `Reflect`'s static methods.
    ObjectStatics,
    /// The `Node`, `Element`, `CharacterData` and `HTMLElement` prototypes, `document`,
    /// `customElements`, the observers.
    Dom,
    /// The conversion functions `String`, `Number`, `Boolean`, `BigInt` and `JSON.stringify`
    /// ([module documentation](self), "What the new groups prove"): intact, a call of one
    /// (not `new`) that returns gives a primitive. It may still run the argument's code.
    Conversions,
    /// `Object.prototype`: intact, it has gained or changed no key this module shows, so an
    /// object literal's absent key reads `undefined` unless another module wrote it (the
    /// premise).
    ObjectProto,
    /// The error constructors (`Error`, `TypeError`, ...), their statics and
    /// `Error.prototype`: intact, `new TypeError(m)` and `TypeError(m)` make a `TypeError`.
    Error,
    /// `Symbol`: called (`Symbol("")`, Solid's `createContext`), its statics (`Symbol.for`,
    /// the well-known symbols, a computed key's: #328).
    Symbol,
    /// The global `Proxy` (M14-P2): intact, `new Proxy(target, handler)` with an object target
    /// and handler is the realm's own and reads nothing of either (Solid's `merge` and `omit`
    /// build their views so). It has no prototype and no member Solid's code reads.
    Proxy,
    /// What Solid 2.0.4's development build runs to warn of a store write outside its setter
    /// (`warnWriteOutsideSetter`, `emitDiagnostic`, `reportDiagnostic`): `console.warn`, a
    /// `WeakMap` and `Set`s (constructed, `get`, `set`, `has`, `add`, a `Set`'s iteration's
    /// `next`), a `RegExp` literal's `test` (its `exec`) and `String.prototype.toLowerCase`
    /// (solid-js's console footer). Intact, each is the realm's own and returns. Routes 1 to
    /// 3 and 5 by those names, as `Proxy`'s, and a subclass defining one of the members.
    Diagnostics,
    /// What Solid 2.0.4's development build runs, besides [`Builtin::Diagnostics`] and the
    /// prototypes, in a store proxy's `get` trap on an untracked read of an own data key
    /// (`checkForeignRead`: the record `globalThis.Solid$$copies` shared by Solid's copies,
    /// its `copies` and `running`; `checkPostAwaitRead` while an async computation's flight is
    /// open: `attributedFlight`'s call sites' `getFunctionName`, the flights' `Map` and
    /// `WeakRef`s' `deref`). Intact, the record's two keys are Solid's own (no copy is running
    /// on an empty stack) and the others the realm's. Routes 1 to 3 and 5 by those names, and
    /// a subclass defining one of the members.
    StoreRead,
}

impl Builtin {
    pub const ALL: [Builtin; 13] = [
        Builtin::Timer,
        Builtin::Listener,
        Builtin::ArrayProto,
        Builtin::FunctionProto,
        Builtin::ObjectStatics,
        Builtin::Dom,
        Builtin::Conversions,
        Builtin::ObjectProto,
        Builtin::Error,
        Builtin::Symbol,
        Builtin::Proxy,
        Builtin::Diagnostics,
        Builtin::StoreRead,
    ];

    /// The group's bit in a `u16` set of groups (every group fits: the assertion below).
    pub(crate) const fn bit(self) -> u16 {
        1 << self as u8
    }

    /// The group's globals: written or shadowed, the group is not intact.
    fn global(self, name: &str) -> bool {
        // A name in none of the tables below, ending neither `Observer` nor `Element`, is no
        // group's: one search ([`GLOBAL_NAMES`]) instead of a scan of each table.
        if !among(&GLOBAL_NAMES, name) && !name.ends_with("Observer") && !name.ends_with("Element")
        {
            return false;
        }
        match self {
            Builtin::Timer => listed(TIMERS, name) || name == "Promise",
            Builtin::Listener => {
                listed("addEventListener removeEventListener dispatchEvent", name)
                    || listed("CustomEvent Event EventTarget", name)
            }
            Builtin::ArrayProto => name == "Array",
            Builtin::FunctionProto => name == "Function",
            Builtin::ObjectStatics => name == "Object" || name == "Reflect",
            Builtin::Dom => {
                listed(DOM_GLOBALS, name)
                    || name.ends_with("Observer")
                    || ((name.starts_with("HTML") || name.starts_with("SVG"))
                        && name.ends_with("Element"))
            }
            Builtin::Conversions => listed(CONVERSIONS, name),
            // `Object.prototype` is reached through `Object` (route 5), never a global of its
            // own: `Object = …` leaves `{}`'s prototype as it was.
            Builtin::ObjectProto => false,
            Builtin::Error => listed(ERRORS, name),
            Builtin::Symbol => name == "Symbol",
            Builtin::Proxy => name == "Proxy",
            Builtin::Diagnostics => listed(DIAGNOSTIC_GLOBALS, name),
            Builtin::StoreRead => listed(STORE_READ_GLOBALS, name),
        }
    }

    /// The group's names as members: written on any receiver, or defined by a subclass.
    fn member(self, name: &str) -> bool {
        self.global(name)
            || match self {
                Builtin::Timer => listed("catch finally then postTask", name),
                Builtin::Listener => name == "handleEvent" || handler(name),
                Builtin::ArrayProto => listed(ARRAY_MEMBERS, name),
                Builtin::FunctionProto => listed("apply bind call", name),
                Builtin::ObjectStatics => listed(OBJECT_MEMBERS, name),
                Builtin::Dom => listed(DOM_MEMBERS, name),
                Builtin::Conversions => name == "stringify",
                Builtin::ObjectProto => listed(OBJECT_PROTO_MEMBERS, name),
                Builtin::Error => listed("captureStackTrace stackTraceLimit", name),
                // A static written is a member of the global `Symbol` written (`Symbol.for =
                // …`, [`Scan::write`]); the well-known symbols are not writable.
                Builtin::Symbol => false,
                // `Proxy.revocable` aside (Solid never calls it), the global is all there is.
                Builtin::Proxy => false,
                Builtin::Diagnostics => listed(DIAGNOSTIC_MEMBERS, name),
                Builtin::StoreRead => listed(STORE_READ_MEMBERS, name),
            }
    }
}

// Every group has its bit in a `u16` (`Builtin::bit`, `ALL`, `Answers`).
const _: () = assert!(Builtin::ALL.len() < u16::BITS as usize);

const ALL: u16 = (1 << Builtin::ALL.len()) - 1;

/// F4's answers once asked, each group asked at most once: the groups asked, and those intact
/// among them (a set of `Builtin::bit`s each).
#[derive(Default)]
pub(crate) struct Answers(std::cell::Cell<(u16, u16)>);

impl Answers {
    /// Whether `group` is intact: the cached answer, else `ask`'s, cached.
    pub(crate) fn intact(&self, group: Builtin, ask: impl FnOnce(Builtin) -> bool) -> bool {
        let bit = group.bit();
        let (asked, intact) = self.0.get();
        if asked & bit != 0 {
            return intact & bit != 0;
        }
        let answer = ask(group);
        self.0
            .set((asked | bit, if answer { intact | bit } else { intact }));
        answer
    }
}

#[cfg(test)]
mod answers {
    use super::{Answers, Builtin};

    /// Each group keeps its own answer: no two groups share a bit (`Error` is the ninth, past
    /// a `u8`), whichever is asked first.
    #[test]
    fn each_group_keeps_its_own_answer() {
        for (index, &first) in Builtin::ALL.iter().enumerate() {
            for &second in &Builtin::ALL[index + 1..] {
                for (a, b) in [(first, second), (second, first)] {
                    for answer in [true, false] {
                        let answers = Answers::default();
                        assert_eq!(answers.intact(a, |_| answer), answer);
                        assert_eq!(answers.intact(b, |_| !answer), !answer, "{a:?} {b:?}");
                        assert_eq!(answers.intact(a, |_| !answer), answer, "{a:?} {b:?}");
                        assert_eq!(answers.intact(b, |_| answer), !answer, "{a:?} {b:?}");
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod text_shortcuts {
    use super::*;

    /// [`plain`] as written before its ASCII shortcut.
    fn plain_reference(text: &str) -> String {
        text.chars()
            .filter(|c| !c.is_whitespace() && !c.is_control())
            .flat_map(char::to_lowercase)
            .collect()
    }

    /// [`found`] as written before [`CAMEL_NAMES`] and [`holds`].
    fn found_reference(raw: &str, plain: &str) -> u8 {
        let mut found = 0;
        if plain.contains("script:") || plain.contains("<script") {
            found |= CODE;
        }
        if TIMERS
            .split_ascii_whitespace()
            .any(|name| raw.contains(name))
        {
            found |= TIMER_NAME;
        }
        if LISTENERS
            .split_ascii_whitespace()
            .any(|name| raw.contains(name))
        {
            found |= LISTENER_NAME;
        }
        if raw.contains("Observer") || mutation_event(raw) {
            found |= OBSERVER_NAME;
        }
        if ["prototype", "Prototype", "__proto__"]
            .iter()
            .any(|name| raw.contains(name))
        {
            found |= PROTOTYPE_NAME;
        }
        found
    }

    /// Whether `text` holds `name` as a word, as written before [`installable_words`].
    fn names_word_reference(text: &str, name: &str) -> bool {
        let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '$');
        text.match_indices(name).any(|(at, _)| {
            !word(text[..at].chars().next_back()) && !word(text[at + name.len()..].chars().next())
        })
    }

    /// [`Ends::of`] as written before its ASCII shortcut.
    fn ends_reference(text: &str) -> Ends {
        let count = text.chars().count();
        Ends {
            head: text.chars().take(SEAM).collect(),
            tail: text.chars().skip(count.saturating_sub(SEAM)).collect(),
            whole: count <= SEAM,
        }
    }

    /// [`Ends::join`] as written before its ASCII shortcut.
    fn join_reference(first: &Ends, next: &Ends) -> (Ends, String) {
        let seam = format!("{}{}", first.tail, next.head);
        let head = if first.whole {
            format!("{}{}", first.head, next.head)
        } else {
            first.head.clone()
        };
        let tail = if next.whole {
            format!("{}{}", first.tail, next.tail)
        } else {
            next.tail.clone()
        };
        let whole = first.whole && next.whole && head.chars().count() <= SEAM;
        let head: String = head.chars().take(SEAM).collect();
        let count = tail.chars().count();
        let tail = tail.chars().skip(count.saturating_sub(SEAM)).collect();
        (Ends { head, tail, whole }, seam)
    }

    /// [`Builtin::global`] as written before [`GLOBAL_NAMES`].
    fn global_reference(group: Builtin, name: &str) -> bool {
        match group {
            Builtin::Timer => listed(TIMERS, name) || name == "Promise",
            Builtin::Listener => {
                listed("addEventListener removeEventListener dispatchEvent", name)
                    || listed("CustomEvent Event EventTarget", name)
            }
            Builtin::ArrayProto => name == "Array",
            Builtin::FunctionProto => name == "Function",
            Builtin::ObjectStatics => name == "Object" || name == "Reflect",
            Builtin::Dom => {
                listed(DOM_GLOBALS, name)
                    || name.ends_with("Observer")
                    || ((name.starts_with("HTML") || name.starts_with("SVG"))
                        && name.ends_with("Element"))
            }
            Builtin::Conversions => listed(CONVERSIONS, name),
            Builtin::ObjectProto => false,
            Builtin::Error => listed(ERRORS, name),
            Builtin::Symbol => name == "Symbol",
            Builtin::Proxy => name == "Proxy",
            Builtin::Diagnostics => listed(DIAGNOSTIC_GLOBALS, name),
            Builtin::StoreRead => listed(STORE_READ_GLOBALS, name),
        }
    }

    /// [`Builtin::global`] behind [`GLOBAL_NAMES`] answers as before on every global name of
    /// every group, cased otherwise, and on names that are none.
    #[test]
    fn global_shortcuts_answer_as_before() {
        let tables = [
            TIMERS,
            LISTENERS,
            "addEventListener removeEventListener dispatchEvent CustomEvent Event EventTarget",
            DOM_GLOBALS,
            CONVERSIONS,
            ERRORS,
            DIAGNOSTIC_GLOBALS,
            STORE_READ_GLOBALS,
            "Promise Array Function Object Reflect Symbol Proxy MutationObserver fooObserver \
             HTMLDivElement SVGElement HTMLElement id name props $x _y Icon icon",
        ];
        let mut names = vec![String::new()];
        for name in tables
            .iter()
            .flat_map(|table| table.split_ascii_whitespace())
        {
            let mut flipped = name.to_owned();
            if let Some(first) = flipped.get_mut(..1) {
                if first.as_bytes()[0].is_ascii_lowercase() {
                    first.make_ascii_uppercase();
                } else {
                    first.make_ascii_lowercase();
                }
            }
            names.extend([
                name.to_owned(),
                name.to_ascii_lowercase(),
                name.to_ascii_uppercase(),
                flipped,
            ]);
        }
        for name in &names {
            for group in Builtin::ALL {
                assert_eq!(
                    group.global(name),
                    global_reference(group, name),
                    "{group:?} {name:?}"
                );
            }
        }
    }

    /// The words of `tables`, each once, sorted as [`among`] searches them.
    fn words(tables: &[&'static str]) -> Vec<&'static str> {
        let mut words: Vec<&str> = tables
            .iter()
            .flat_map(|table| table.split_ascii_whitespace())
            .collect();
        words.sort_unstable_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
        words.dedup();
        words
    }

    /// [`CAMEL_NAMES`] is every name [`found`] looks for that holds an uppercase letter, each
    /// with its first one's index and its flag, and the others are the lowercase ones it looks
    /// for apart.
    #[test]
    fn camel_names_are_the_tables() {
        let mut expected: Vec<(&str, u8)> = Vec::new();
        expected.extend(
            TIMERS
                .split_ascii_whitespace()
                .map(|name| (name, TIMER_NAME)),
        );
        expected.extend(
            LISTENERS
                .split_ascii_whitespace()
                .map(|name| (name, LISTENER_NAME)),
        );
        expected.push(("Observer", OBSERVER_NAME));
        expected.extend(MUTATION_EVENTS.map(|name| (name, OBSERVER_NAME)));
        expected.extend(["prototype", "Prototype", "__proto__"].map(|name| (name, PROTOTYPE_NAME)));
        let (camel, lower): (Vec<_>, Vec<_>) = expected
            .into_iter()
            .partition(|(name, _)| name.bytes().any(|b| b.is_ascii_uppercase()));
        let mut lower: Vec<&str> = lower.into_iter().map(|(name, _)| name).collect();
        lower.sort_unstable();
        assert_eq!(lower, ["__proto__", "prototype", "scheduler"]);
        let mut camel: Vec<(&str, usize, u8)> = camel
            .into_iter()
            .map(|(name, flag)| {
                (
                    name,
                    name.bytes().position(|b| b.is_ascii_uppercase()).unwrap(),
                    flag,
                )
            })
            .collect();
        let mut table = CAMEL_NAMES.to_vec();
        camel.sort_unstable();
        table.sort_unstable();
        assert_eq!(table, camel);
    }

    /// [`listed`] answers as splitting the table does, for every word of the tables, its
    /// prefixes, suffixes and inner parts, other cases, and names with white space or none.
    #[test]
    fn listed_answers_as_splitting() {
        let tables = [
            TIMERS,
            LISTENERS,
            DOM_GLOBALS,
            CONVERSIONS,
            ERRORS,
            CODE_ROUTES,
            CODE_MEMBERS,
            MEMBER_ROUTES,
            CANCELLERS,
            REFLECTED,
            CODE_WRITES,
            WINDOW_HANDLERS,
            EVALUATORS,
            SPELLED_CALLS,
            "a",
            "a b",
            " a ",
            "",
            "  ",
            "ab abc abcd",
            "abc ab",
        ];
        let mut names: Vec<String> = vec![
            "".into(),
            " ".into(),
            "a b".into(),
            "a".into(),
            "ab".into(),
            "b".into(),
            "abc".into(),
            "é".into(),
            "\u{e9}".into(),
        ];
        for table in tables {
            for word in table.split_ascii_whitespace() {
                names.push(word.into());
                names.push(word.to_ascii_uppercase());
                names.push(format!("{word} "));
                names.push(format!(" {word}"));
                for cut in 1..word.len() {
                    names.push(word[..cut].into());
                    names.push(word[cut..].into());
                    names.push(word[1..cut.max(1)].into());
                }
            }
        }
        for table in tables {
            for name in &names {
                assert_eq!(
                    listed(table, name),
                    table.split_ascii_whitespace().any(|word| word == name),
                    "{table:?} {name:?}"
                );
            }
        }
    }

    /// [`holds`] answers as [`str::contains`] on every needle [`found`] and
    /// [`mutation_event`] look for, in texts holding them whole, cut, repeated or beside
    /// characters beyond ASCII.
    #[test]
    fn holds_answers_as_contains() {
        let mut needles: Vec<&str> = vec![
            "script:",
            "<script",
            "Observer",
            "prototype",
            "Prototype",
            "__proto__",
            "scheduler",
            "DOM",
            "DOMAttrModified",
            "DOMNodeInserted",
            "",
            "a",
        ];
        needles.extend(TIMERS.split_ascii_whitespace());
        needles.extend(LISTENERS.split_ascii_whitespace());
        let mut texts: Vec<String> = vec![
            "".into(),
            "é".into(),
            "éscript:".into(),
            "sscript:".into(),
            "scrip".into(),
            "__proto___proto__".into(),
            "DODOM".into(),
            "KObserver".into(),
        ];
        for needle in &needles {
            texts.push((*needle).into());
            texts.push(format!("é{needle}é"));
            texts.push(format!("€{needle}"));
            texts.push(format!("a€{needle}"));
            texts.push(format!("ab€{needle}€"));
            texts.push(format!("{needle}{needle}"));
            for cut in 1..needle.len() {
                texts.push(format!("{}{}", &needle[..cut], needle));
                texts.push(needle[..cut].into());
                texts.push(format!("x{}", &needle[cut..]));
            }
        }
        for text in &texts {
            for needle in &needles {
                assert_eq!(
                    holds(text, needle),
                    text.contains(needle),
                    "{text:?} {needle:?}"
                );
            }
        }
    }

    /// [`among`] answers as a scan of its names, for each of them and other names.
    #[test]
    fn among_answers_as_a_scan() {
        let mut names: Vec<String> =
            vec!["".into(), "Z".into(), "zzzzzzzzzzzzzzzzzzzzzzzzz".into()];
        for name in GLOBAL_NAMES.iter().chain(&MENTIONED) {
            names.push((*name).into());
            names.push(name[1..].into());
            names.push(format!("{name}s"));
            names.push(name.to_ascii_lowercase());
        }
        for list in [GLOBAL_NAMES.as_slice(), MENTIONED.as_slice()] {
            for name in &names {
                assert_eq!(among(list, name), list.contains(&name.as_str()), "{name:?}");
            }
        }
    }

    /// [`GLOBAL_NAMES`] is exactly the names [`Builtin::global`]'s tables hold, sorted.
    #[test]
    fn global_names_are_the_tables() {
        let tables = [
            TIMERS,
            "addEventListener removeEventListener dispatchEvent",
            "CustomEvent Event EventTarget",
            DOM_GLOBALS,
            CONVERSIONS,
            ERRORS,
            DIAGNOSTIC_GLOBALS,
            STORE_READ_GLOBALS,
            "Promise Array Function Object Reflect Symbol Proxy",
        ];
        assert_eq!(GLOBAL_NAMES.as_slice(), words(&tables));
    }

    /// [`ATTRIBUTE_WORDS`] is exactly the words of [`AttributeName::of`]'s tables, sorted as
    /// [`among`] searches them.
    #[test]
    fn attribute_words_are_the_tables() {
        assert_eq!(
            ATTRIBUTE_WORDS.as_slice(),
            words(&[REFLECTED, CODE_MEMBERS, CODE_WRITES])
        );
    }

    /// [`MENTIONED`] is exactly the names [`Scan::mention`]'s tables hold, sorted.
    #[test]
    fn mentioned_names_are_the_tables() {
        let tables = [CODE_ROUTES, CODE_MEMBERS, MEMBER_ROUTES, CANCELLERS];
        assert_eq!(MENTIONED.as_slice(), words(&tables));
    }

    /// The shortcuts answer as the code before them on every name the scans look for, cased
    /// either way, split by white space or control characters, inside longer text, beyond
    /// ASCII, and cut at a seam's length.
    #[test]
    fn the_shortcuts_answer_as_before() {
        let mut texts: Vec<String> = [
            "",
            "a",
            "A",
            " ",
            "M40 128h176",
            "currentColor",
            "round",
            "sdt_icon_",
            "#sdt_icon_",
            "http://www.w3.org/2000/svg",
            "java\tscript:x",
            "JaVaScRiPt:alert(1)",
            "<SCRIPT>",
            "x:Script",
            "\u{212A}elvin",
            "\u{130}",
            "caf\u{e9} script:",
            "\u{7f}a\u{0}b",
            "\u{b}x\u{c}y",
            "\u{a0}scr ipt:",
            "ﬁ",
            "ẞ",
            "script",
            " S cript",
            "a:script",
            "x:SCRIPT ",
            "scripts",
            "script:",
            "<script",
            "a\u{0}:script",
        ]
        .iter()
        .map(|text| (*text).to_owned())
        .collect();
        // Long strings whose plain form is `script` or ends `:script` past a seam's length.
        texts.push(format!("{}:script", "x".repeat(40)));
        texts.push(format!("{}script", " ".repeat(40)));
        texts.push(format!("{}scr ipt{}", "\u{0}".repeat(20), " ".repeat(20)));
        texts.push(format!("{}:scrip", "y".repeat(40)));
        for name in INSTALLABLE {
            for around in [
                "", " ", "x", "_", "$", "1", "\u{e9}", ".", "-", "\u{3000}", "\u{660}",
            ] {
                texts.push(format!("{around}{name}"));
                texts.push(format!("{name}{around}"));
                texts.push(format!("{around}{name}{around}"));
                texts.push(format!("{name}{around}{name}"));
            }
            texts.push(format!("window.{name}"));
            texts.push(name.to_ascii_uppercase());
        }
        let names = [
            TIMERS,
            LISTENERS,
            "Observer prototype Prototype __proto__ DOMNodeInserted",
        ];
        for name in names
            .iter()
            .flat_map(|table| table.split_ascii_whitespace())
        {
            for name in [
                name.to_owned(),
                name.to_ascii_lowercase(),
                name.to_ascii_uppercase(),
            ] {
                texts.push(name.clone());
                texts.push(format!("x{name}y"));
                texts.push(format!(
                    "{} {}",
                    &name[..name.len() / 2],
                    &name[name.len() / 2..]
                ));
                texts.push(format!("\u{e9}{name}"));
                texts.push(format!("{}{name}{}", "a".repeat(30), "b".repeat(30)));
            }
        }
        for text in &texts {
            let plain = plain(text);
            assert_eq!(plain, plain_reference(text), "{text:?}");
            let installable = INSTALLABLE
                .iter()
                .enumerate()
                .filter(|(_, name)| names_word_reference(text, name))
                .fold(0u16, |bits, (index, _)| bits | 1 << index);
            assert_eq!(installable_words(text), installable, "{text:?}");
            // [`Named::of`] answers as the [`Text`] it no longer builds.
            let (named, summary) = (Named::of(text), Text::of(text));
            assert_eq!(
                (named.found, named.runs_code),
                (summary.found, summary.runs_code()),
                "{text:?}"
            );
            assert_eq!(
                found(text, &plain),
                found_reference(text, &plain),
                "{text:?}"
            );
            assert_eq!(Ends::of(text), ends_reference(text), "{text:?}");
        }
        for first in &texts {
            for next in texts.iter().step_by(7).chain([&String::new()]) {
                let (a, b) = (Ends::of(first), Ends::of(next));
                assert_eq!(a.join(&b), join_reference(&a, &b), "{first:?} {next:?}");
                // [`Text::join`] as written before its shortcut for an empty side.
                let (a, b) = (Text::of(first), Text::of(next));
                let (raw, raw_seam) = join_reference(&a.raw, &b.raw);
                let (plain, plain_seam) = join_reference(&a.plain, &b.plain);
                let joined = Text {
                    found: a.found | b.found | found_reference(&raw_seam, &plain_seam),
                    raw,
                    plain,
                };
                assert_eq!(a.join(&b), joined, "{first:?} {next:?}");
                assert_eq!(
                    b.join(&a),
                    {
                        let (raw, raw_seam) = join_reference(&b.raw, &a.raw);
                        let (plain, plain_seam) = join_reference(&b.plain, &a.plain);
                        Text {
                            found: a.found | b.found | found_reference(&raw_seam, &plain_seam),
                            raw,
                            plain,
                        }
                    },
                    "{next:?} {first:?}"
                );
            }
        }
    }
}

#[cfg(test)]
mod wordless_strings {
    use super::*;

    /// What [`Scan::text_but`] finds in `text` with no shortcut: its summary's names, whether
    /// it runs code, and the [`INSTALLABLE`] names it holds as words.
    fn named(text: &str) -> bool {
        let named = Named::of(text);
        named.found != 0 || named.runs_code || named.installable != 0
    }

    /// [`wordless`] is a shortcut only: a string it skips is one the full scan finds nothing
    /// in, and [`REFLECTED`] does not hold. Each name looked for is spelled whole, split by the characters [`plain`] skips,
    /// cased otherwise, and cut to its first two letters (which is wordless and names
    /// nothing).
    #[test]
    fn wordless_strings_name_nothing() {
        let names: Vec<&str> = [TIMERS, LISTENERS, "Observer prototype Prototype __proto__"]
            .iter()
            .flat_map(|table| table.split_ascii_whitespace())
            .chain(INSTALLABLE)
            .chain([
                "DOMAttrModified",
                "DOMNodeInserted",
                "script",
                "script:",
                "<script",
                "javascript:",
                "x:script",
            ])
            .collect();
        let mut texts: Vec<String> = vec![
            String::new(),
            "M40 128h176".to_owned(),
            "M144 56l72 72-72 72".to_owned(),
            "0 0 256 256".to_owned(),
            "-1.5e3".to_owned(),
            "a1b2c3".to_owned(),
            "ab cd".to_owned(),
            "\u{212A}".to_owned(),
            "\u{0130}".to_owned(),
            "sc\u{0}ri\u{7f}pt:".to_owned(),
        ];
        for name in &names {
            texts.push((*name).to_owned());
            texts.push(name.to_ascii_uppercase());
            texts.push(format!("x {name} y"));
            let split = |gap: &str| name.chars().map(String::from).collect::<Vec<_>>().join(gap);
            for gap in [" ", "\t", "\n", "\u{0}", "\u{7f}", "\u{1f}", " \r\n"] {
                texts.push(split(gap));
            }
            texts.push(name.chars().take(2).collect());
        }
        for text in &texts {
            if wordless(text) {
                assert!(
                    !named(text),
                    "{text:?} is taken for wordless, but names something"
                );
            }
        }
        // The shortcut is taken where it matters, and not on a name.
        for text in ["M40 128h176", "0 0 256 256", "-1.5e3", "a1 b2", ""] {
            assert!(wordless(text), "{text:?}");
        }
        // Skipped white space joins letters, as in the plain form: `ab cd` is `abcd`.
        assert!(!wordless("ab cd"));
        for name in &names {
            assert!(!wordless(name), "{name:?}");
            assert!(named(name), "{name:?} names nothing in the full scan");
        }
        // Nor is a reflected name wordless ([`Scan::named_in`] answers `reflected` too).
        for name in REFLECTED.split_ascii_whitespace() {
            assert!(!wordless(name), "{name:?}");
            assert!(Named::of(name).reflected, "{name:?}");
        }
    }
}

/// The conversion functions' globals ([`Builtin::Conversions`]).
const CONVERSIONS: &str = "BigInt Boolean JSON Number String";
/// [`Builtin::Diagnostics`]' globals and the members of theirs Solid's warning calls.
const DIAGNOSTIC_GLOBALS: &str = "RegExp Set WeakMap console";
const DIAGNOSTIC_MEMBERS: &str = "add exec get has next set test toLowerCase warn";
/// [`Builtin::StoreRead`]'s globals and members.
const STORE_READ_GLOBALS: &str = "Map WeakRef";
const STORE_READ_MEMBERS: &str = "copies deref getFunctionName running";
/// The error constructors ([`Builtin::Error`]).
const ERRORS: &str = "AggregateError Error EvalError RangeError ReferenceError SuppressedError \
    SyntaxError TypeError URIError";
/// `Object.prototype`'s own methods ([`Builtin::ObjectProto`]): written on any receiver (an
/// alias of it the module does not show), the group is not intact. `__proto__` and
/// `constructor` are route 5's and [`Intrinsics::opaque`]'s.
const OBJECT_PROTO_MEMBERS: &str = "__defineGetter__ __defineSetter__ __lookupGetter__ \
    __lookupSetter__ hasOwnProperty isPrototypeOf propertyIsEnumerable toLocaleString toString \
    valueOf";

const CANCELLERS: &str =
    "cancelAnimationFrame cancelIdleCallback clearImmediate clearInterval clearTimeout";
const TIMERS: &str = "cancelAnimationFrame cancelIdleCallback clearImmediate clearInterval \
    clearTimeout queueMicrotask requestAnimationFrame requestIdleCallback scheduler \
    setImmediate setInterval setTimeout";
const LISTENERS: &str = "addEventListener dispatchEvent removeEventListener";
const ARRAY_MEMBERS: &str = "at concat copyWithin entries every fill filter find findIndex \
    findLast findLastIndex flat flatMap forEach from fromAsync includes indexOf isArray join \
    keys lastIndexOf map of pop push reduce reduceRight reverse shift slice some sort splice \
    toReversed toSorted toSpliced unshift values with";
const OBJECT_MEMBERS: &str = "assign create defineProperties defineProperty deleteProperty \
    entries freeze fromEntries getOwnPropertyDescriptor getOwnPropertyDescriptors \
    getOwnPropertyNames getOwnPropertySymbols getPrototypeOf groupBy hasOwn is isExtensible \
    isFrozen isSealed keys ownKeys preventExtensions seal set setPrototypeOf values";
const DOM_GLOBALS: &str = "CharacterData Comment Document DocumentFragment Element Node \
    Range ShadowRoot Text customElements document";
const DOM_MEMBERS: &str = "adoptNode after append appendChild attachShadow before cloneNode \
    createComment createElement createElementNS createTextNode define disconnect importNode \
    insertAdjacentElement insertAdjacentText insertBefore observe prepend remove \
    removeAttribute removeChild replaceChild replaceChildren replaceWith setAttribute \
    setAttributeNS toggleAttribute";
/// Unresolved globals that are, or hand out, the global object or `Function`: `event` is the
/// current event, whose `currentTarget` is the global object during a dispatch on it; `content`
/// and `_content` are Firefox's legacy aliases of the window (#341, G2).
const GLOBAL_ROUTES: &str = "Function _content content eval event frames global globalThis open \
    opener parent self top window";
/// Members that are, or hand out, a window or `Function`.
const MEMBER_ROUTES: &str = "Function composedPath constructor contentWindow defaultView eval \
    getFunction getThis opener prepareStackTrace view";
/// The unresolved globals that are the global object itself: a spelled member read on one is
/// the bare global (W1, [`Scan::global_read`]).
const GLOBAL_OBJECTS: &str = "global globalThis self window";
/// The members of the global object whose read is not the bare global's, beyond the routes
/// and the listeners ([`Scan::global_read`]): `valueOf` returns the global object;
/// `__lookupGetter__`/`__lookupSetter__` look up the global object's own accessors (`self`'s
/// getter, called, returns it: WebIDL takes an `undefined` receiver for the global object) and
/// the definers write it; `when` (the Observable API's `EventTarget.prototype.when`, Chrome
/// 135) listens as `addEventListener` does: its events' `currentTarget` is the global object.
/// The `on…` handlers a `<body>` or `<frameset>` element reflects onto its window (HTML's
/// "Window-reflecting body element event handler set" and `WindowEventHandlers`): written on
/// one, even one `createElement` made, they are the window's, which calls them with the window
/// as `this` and gives them an event whose `currentTarget` is the window (#342; jsdom 26 and
/// the HTML standard).
const WINDOW_HANDLERS: &str = "onafterprint onbeforeprint onbeforeunload onblur onerror \
    onfocus onhashchange onlanguagechange onload onmessage onmessageerror onoffline ononline \
    onpagehide onpagereveal onpageshow onpageswap onpopstate onrejectionhandled onresize \
    onscroll onstorage onunhandledrejection onunload";
/// `EventTarget`'s methods: one called with no receiver (held, then called unbound) acts on
/// the global object (WebIDL takes an `undefined` receiver for the global object's interfaces,
/// #342): its listener's `this`, its event's `target` and `currentTarget` are the window.
/// `when` is the Observable API's (Chrome 135).
const TARGET_METHODS: &str = "addEventListener dispatchEvent removeEventListener when";
const GLOBAL_DENIED: &str =
    "__defineGetter__ __defineSetter__ __lookupGetter__ __lookupSetter__ valueOf when";
/// The routes of [`GLOBAL_ROUTES`] and [`MEMBER_ROUTES`] that run code from a string (the others
/// only reach the global object).
const CODE_ROUTES: &str = "Function constructor eval getFunction";
/// The globals [`Intrinsics::dom_global_intact`] answers for: a DOM's, absent from a server
/// runtime with no DOM installed (some runtime defines all but `document`: #88).
pub const INSTALLABLE: [&str; 9] = [
    "alert",
    "caches",
    "document",
    "localStorage",
    "location",
    "navigator",
    "self",
    "sessionStorage",
    "window",
];
/// Members that parse markup or run code from a string, however they are used (Node's
/// `Module#_compile` too, #348).
const CODE_MEMBERS: &str = "createContextualFragment execCommand innerHTML insertAdjacentHTML \
    outerHTML parseFromString parseHTMLUnsafe setHTMLUnsafe srcdoc write writeln \
    attributes evaluate getAttributeNode getAttributeNodeNS setAttributeNode setAttributeNodeNS \
    _compile";
/// Every name [`Builtin::global`] holds by its tables (its timers, listeners, DOM globals,
/// conversions, errors and single names), sorted by length, then bytes ([`among`]): a name not
/// among them, ending neither `Observer` nor `Element`, is no group's global
/// (`global_names_are_the_tables`).
const GLOBAL_NAMES: [&str; 56] = [
    "Map",
    "Set",
    "JSON",
    "Node",
    "Text",
    "Array",
    "Error",
    "Event",
    "Proxy",
    "Range",
    "BigInt",
    "Number",
    "Object",
    "RegExp",
    "String",
    "Symbol",
    "Boolean",
    "Comment",
    "Element",
    "Promise",
    "Reflect",
    "WeakMap",
    "WeakRef",
    "console",
    "Document",
    "Function",
    "URIError",
    "document",
    "EvalError",
    "TypeError",
    "scheduler",
    "RangeError",
    "ShadowRoot",
    "setTimeout",
    "CustomEvent",
    "EventTarget",
    "SyntaxError",
    "setInterval",
    "clearTimeout",
    "setImmediate",
    "CharacterData",
    "clearInterval",
    "dispatchEvent",
    "AggregateError",
    "ReferenceError",
    "clearImmediate",
    "customElements",
    "queueMicrotask",
    "SuppressedError",
    "DocumentFragment",
    "addEventListener",
    "cancelIdleCallback",
    "removeEventListener",
    "requestIdleCallback",
    "cancelAnimationFrame",
    "requestAnimationFrame",
];
/// Every name [`Scan::mention`] looks up in its tables ([`CODE_ROUTES`], [`CODE_MEMBERS`],
/// [`MEMBER_ROUTES`], [`CANCELLERS`]), sorted by length, then bytes ([`among`]): one search for
/// a name in none of them (`mentioned_names_are_the_tables`).
const MENTIONED: [&str; 34] = [
    "eval",
    "view",
    "write",
    "opener",
    "srcdoc",
    "getThis",
    "writeln",
    "Function",
    "_compile",
    "evaluate",
    "innerHTML",
    "outerHTML",
    "attributes",
    "constructor",
    "defaultView",
    "execCommand",
    "getFunction",
    "clearTimeout",
    "composedPath",
    "clearInterval",
    "contentWindow",
    "setHTMLUnsafe",
    "clearImmediate",
    "parseFromString",
    "parseHTMLUnsafe",
    "getAttributeNode",
    "setAttributeNode",
    "prepareStackTrace",
    "cancelIdleCallback",
    "getAttributeNodeNS",
    "insertAdjacentHTML",
    "setAttributeNodeNS",
    "cancelAnimationFrame",
    "createContextualFragment",
];
/// Members whose write sets a script element's text.
const CODE_WRITES: &str = "innerText nodeValue text textContent";
/// Members and globals whose write navigates (a `javascript:` URL runs code). `data` is an
/// `<object>`'s URL (#348: Chrome 152 does not run a `javascript:` one there; other engines
/// unverified, so taken as a navigation).
const NAVIGATES: &str = "action data formAction href location src";

/// A member whose write navigates ([`NAVIGATES`]), or changes the scheme of a URL that may
/// then be navigated to: `protocol` (G6, #348: `a.href = "x:go()"; a.protocol = "javascript";
/// a.click()` runs `go()`; a URL whose scheme is not special takes any other such scheme).
fn url_written(name: &str) -> bool {
    listed(NAVIGATES, name) || name == "protocol"
}

/// A spelled value of a URL member `name` that may still make code: a `protocol` naming a
/// `…script` scheme once the URL parser's tabs and newlines are dropped (`"java\tscript"`),
/// any case. (A navigation's spelled `javascript:` URL is a string the module spells: code
/// anyway.)
fn code_protocol(name: &str, text: &str) -> bool {
    name == "protocol" && plain(text).contains("script")
}
/// The key-writing statics of `Object` and `Reflect`: their first argument is written.
const KEY_WRITERS: &str =
    "assign defineProperties defineProperty deleteProperty set setPrototypeOf";
/// The key writers every object inherits: their receiver is written.
const DEFINERS: &str = "__defineGetter__ __defineSetter__";
/// The readers that hand out a prototype, or the accessor that does (`__proto__`'s getter).
/// The well-known symbols: non-writable, non-configurable statics of `Symbol`.
const WELL_KNOWN_SYMBOLS: &str = "asyncDispose asyncIterator dispose hasInstance \
    isConcatSpreadable iterator match matchAll replace search species split toPrimitive \
    toStringTag unscopables";
const PROTO_READERS: &str = "__lookupGetter__ __lookupSetter__ getPrototypeOf";
/// The keys a string spells to reach a prototype or the statics by reflection
/// (`Reflect.get(Array, "prototype")`, `Reflect.get(g, "Reflect")`, #290).
const REFLECTED: &str = "Object Reflect __proto__ prototype";
/// The timers that run a string as code.
const EVALUATORS: &str = "setInterval setTimeout";
/// The calls whose spelled arguments say whether they make code: called only directly.
/// `Math`'s functions that return a number (or throw), whatever their arguments (R2).
const MATH_NUMBERS: &str = "abs acos acosh asin asinh atan atan2 atanh cbrt ceil clz32 cos cosh \
    exp expm1 floor fround hypot imul log log10 log1p log2 max min pow random round sign sin \
    sinh sqrt tan tanh trunc";

/// What a key [harmless](harmless) relies on (R2): the global `Math` and `Number` are the
/// built-ins.
const MATH_USE: u8 = 1;
const NUMBER_USE: u8 = 2;
/// An `&&`'s left taken to name nothing (falsy: `""`, `0`, `NaN`, `null`, `undefined`,
/// `false`), but `document.all` is falsy too, and its string is its `toString`'s,
/// `valueOf`'s or `Symbol.toPrimitive`'s: none of them written (`Scan::stringifier_written`).
const FALSY_USE: u8 = 4;

/// Solid's DOM helpers ([`Scan::web_call`]) whose arguments may make code (#314).
const WEB_HELPERS: &str = "assign setAttribute setAttributeNS setProperty setStatefulProperty \
    spread ssr ssrAttribute ssrElement ssrElementAttribute template";

/// A module that evaluates strings as code (Node's `vm`, #348): imported, required or got
/// (`process.getBuiltinModule("vm")`), it may run any, so no group is intact
/// ([`Scan::reach`]). The DOM globals stay judged by the strings the module spells, which an
/// evaluator it reaches may run ([`Intrinsics::dom_global_intact`]: `vm.runInThisContext(
/// "document = …")`), as before.
fn evaluator_module(specifier: &str) -> bool {
    matches!(specifier, "vm" | "node:vm")
}

const SPELLED_CALLS: &str = "createAttribute createAttributeNS createElement createElementNS \
    setAttribute setAttributeNS toggleAttribute";

/// Whether `name` is one of the words of `table` (separated by ASCII white space): each
/// place the table holds `name`'s first byte ([`str::find`], a `memchr`) is checked for the
/// whole word, instead of splitting the table (`listed_answers_as_splitting`).
fn listed(table: &str, name: &str) -> bool {
    let bytes = table.as_bytes();
    let Some(&first) = name.as_bytes().first() else {
        return false;
    };
    // A pattern of chars, not a closure: the scan stays in `core`.
    if name.contains([' ', '\t', '\n', '\x0c', '\r']) {
        // No word of a table holds white space.
        return false;
    }
    if !first.is_ascii() {
        return table.split_ascii_whitespace().any(|word| word == name);
    }
    let mut from = 0;
    while let Some(offset) = table[from..].find(char::from(first)) {
        let start = from + offset;
        let end = start + name.len();
        if (start == 0 || bytes[start - 1].is_ascii_whitespace())
            && bytes.get(start..end) == Some(name.as_bytes())
            && bytes.get(end).is_none_or(u8::is_ascii_whitespace)
        {
            return true;
        }
        from = start + 1;
    }
    false
}

/// Whether `name` is one of `names`, sorted by length, then bytes: a probe of another length
/// is passed by comparing lengths alone.
fn among(names: &[&str], name: &str) -> bool {
    // One comparison of `(length, name)` per probe, in `core`: no region of ours that runs only
    // for a probe of the name's length, so the counted work is the same whatever the name.
    names
        .binary_search_by(|probe| (probe.len(), *probe).cmp(&(name.len(), name)))
        .is_ok()
}

/// [`str::contains`] for an ASCII `needle`, with no searcher built: each place `haystack`
/// holds the needle's first byte that is no lowercase letter (rarer in text than a
/// lowercase one: the `T` of `setTimeout`), or its first byte if all are, found by `memchr`,
/// is checked for the whole needle around it (`holds_answers_as_contains`).
fn holds(haystack: &str, needle: &str) -> bool {
    debug_assert!(needle.is_ascii());
    let bytes = haystack.as_bytes();
    let needle = needle.as_bytes();
    let at = needle
        .iter()
        .position(|byte| !byte.is_ascii_lowercase())
        .unwrap_or(0);
    let Some(&anchor) = needle.get(at) else {
        return true;
    };
    // From the start, not from `at`: a byte offset of a text beyond ASCII may fall inside a
    // character. Each anchor found is ASCII, so the next search starts on a boundary.
    let mut from = 0;
    while let Some(offset) = haystack[from..].find(char::from(anchor)) {
        let found = from + offset;
        if found >= at && bytes[found - at..].starts_with(needle) {
            return true;
        }
        from = found + 1;
    }
    false
}

/// A binding every declaration of which is an ambient `declare` (`declare const window: any`,
/// `declare function f(): void` twice): TypeScript emits none of them, so a reference to it is the
/// global's at run time (#341, G4). One declaration that is not ambient (`declare var w; var w =
/// 1`, an overload's implementation) makes it the module's.
fn ambient(scoping: &Scoping, symbol: SymbolId) -> bool {
    scoping.symbol_flags(symbol).contains(SymbolFlags::Ambient)
        && scoping
            .symbol_redeclarations(symbol)
            .iter()
            .all(|redeclaration| redeclaration.flags.contains(SymbolFlags::Ambient))
}

/// The binding `identifier` resolves to at run time: `None` for a global, an ambient one
/// ([`ambient`]) too.
fn resolved(scoping: &Scoping, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
    identifier
        .reference_id
        .get()
        .and_then(|reference| scoping.get_reference(reference).symbol_id())
        .filter(|&symbol| !ambient(scoping, symbol))
}

/// A URL whose code is its own text: `data:`, `blob:` or `javascript:` (an `import()`'s, an
/// `importScripts`'), once the URL parser's leading C0 controls and spaces are stripped and
/// its tabs and newlines removed, in any case (`" \tDa\nta:…"` is `data:`).
fn code_scheme(url: &str) -> bool {
    let url: String = url
        .trim_start_matches(|c: char| c <= ' ')
        .chars()
        .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
        .take(16)
        .collect::<String>()
        .to_ascii_lowercase();
    ["data:", "blob:", "javascript:"]
        .iter()
        .any(|scheme| url.starts_with(scheme))
}

/// HTML's named character references for an ASCII character (or a no-break space), beyond
/// the ones JSX knows (`oxc_syntax`'s `XML_ENTITIES`): `&colon;`, `&Tab;`, `&NewLine;` may
/// spell a `javascript:` URL in markup.
const ASCII_REFERENCES: &[(&str, char)] = &[
    ("Tab", '\t'),
    ("NewLine", '\n'),
    ("excl", '!'),
    ("QUOT", '"'),
    ("num", '#'),
    ("dollar", '$'),
    ("percnt", '%'),
    ("AMP", '&'),
    ("lpar", '('),
    ("rpar", ')'),
    ("ast", '*'),
    ("midast", '*'),
    ("plus", '+'),
    ("comma", ','),
    ("period", '.'),
    ("sol", '/'),
    ("colon", ':'),
    ("semi", ';'),
    ("LT", '<'),
    ("equals", '='),
    ("GT", '>'),
    ("quest", '?'),
    ("commat", '@'),
    ("lsqb", '['),
    ("lbrack", '['),
    ("bsol", '\\'),
    ("rsqb", ']'),
    ("rbrack", ']'),
    ("Hat", '^'),
    ("lowbar", '_'),
    ("UnderBar", '_'),
    ("grave", '`'),
    ("DiacriticalGrave", '`'),
    ("lcub", '{'),
    ("lbrace", '{'),
    ("verbar", '|'),
    ("vert", '|'),
    ("VerticalLine", '|'),
    ("rcub", '}'),
    ("rbrace", '}'),
    ("NonBreakingSpace", '\u{a0}'),
];

/// Markup's text as the HTML parser decodes its character references (#348: Solid's
/// `template` and `ssr` markup, `href=java&#x73;cript:…`): a numeric one, with or without its
/// `;`, any number of leading zeros, and a named one HTML spells an ASCII character with
/// ([`ASCII_REFERENCES`]) or JSX knows; another is left as written (no ASCII character).
/// Decoded wherever one may be, a name's or a tag's too: more code found, never less.
fn decode_markup(markup: &str) -> String {
    solid_kernel::work::add(markup.len());
    let mut decoded = String::with_capacity(markup.len());
    let mut rest = markup;
    while let Some(at) = rest.find('&') {
        decoded.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        if let Some(number) = rest.strip_prefix('#') {
            let (digits, radix) = match number.strip_prefix(['x', 'X']) {
                Some(hex) => (hex, 16),
                None => (number, 10),
            };
            let end = digits
                .find(|digit: char| !digit.is_digit(radix))
                .unwrap_or(digits.len());
            if end > 0 {
                // Past U+10FFFF (or a surrogate, or NUL) the parser gives U+FFFD.
                let significant = digits[..end].trim_start_matches('0');
                let code = if significant.len() > 8 {
                    None
                } else {
                    u32::from_str_radix(significant, radix).ok()
                };
                decoded.push(
                    code.filter(|&code| code != 0)
                        .and_then(char::from_u32)
                        .unwrap_or('\u{fffd}'),
                );
                let after = &digits[end..];
                rest = after.strip_prefix(';').unwrap_or(after);
                continue;
            }
        } else {
            let end = rest
                .find(|c: char| !c.is_ascii_alphanumeric())
                .unwrap_or(rest.len());
            if rest[end..].starts_with(';') {
                let name = &rest[..end];
                let character = ASCII_REFERENCES
                    .iter()
                    .find(|(reference, _)| *reference == name)
                    .map(|&(_, character)| character)
                    .or_else(|| XML_ENTITIES.get(name).copied());
                if let Some(character) = character {
                    decoded.push(character);
                    rest = &rest[end + 1..];
                    continue;
                }
            }
        }
        decoded.push('&');
    }
    decoded.push_str(rest);
    decoded
}

/// The elements whose text the HTML tokenizer reads raw (RAWTEXT, RCDATA, script data,
/// PLAINTEXT) up to their own end tag.
const RAW_TEXT_ELEMENTS: &[&str] = &[
    "script",
    "style",
    "textarea",
    "title",
    "xmp",
    "iframe",
    "noembed",
    "noframes",
    "noscript",
    "plaintext",
];

/// Whether the HTML tokenizer ends `markup` in the data state (review of #348): not inside a
/// tag or an attribute's value, a comment, a CDATA section or a raw text element. Solid's
/// server `ssr` given one argument emits its first string as another `ssr`'s hole, the markup
/// after it appended: a string that ends elsewhere lets that markup complete it
/// (`<a href="java&#x` then `73;cript:go()">`), or turns the text after it into tags. False
/// wherever unsure: any `<![CDATA[`, a raw text element whose text holds a `<` (inside
/// `<svg>` it is markup, and a script's `<!--` escapes its end tag), a tag never closed. Also
/// false for any `<svg>` or `<math>` start tag (review of f68e4d867: an open one keeps the
/// markup after it foreign, where a `<style>`'s text is tags, so compiled JSX's raw
/// `<style>{"<img src=x onerror=go()>"}</style>` runs, Chromium 159) and `<plaintext>` (it
/// never ends).
fn markup_ends_in_data(markup: &str) -> bool {
    solid_kernel::work::add(markup.len());
    let bytes = markup.as_bytes();
    let space = |b: u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0c);
    let mut at = 0;
    while let Some(found) = markup[at..].find('<') {
        let open = at + found;
        let rest = &markup[open + 1..];
        if let Some(body) = rest.strip_prefix("!--") {
            // `<!-->` and `<!--->` close at once; else the first `-->` or `--!>` (one pass
            // forward: no search to the end per comment).
            let close = if body.starts_with('>') {
                Some(1)
            } else if body.starts_with("->") {
                Some(2)
            } else {
                comment_end(body)
            };
            let Some(close) = close else { return false };
            at = open + 4 + close;
            continue;
        }
        if rest.starts_with("![CDATA[") {
            return false;
        }
        let end_tag = rest.starts_with('/');
        let name_at = open + 1 + usize::from(end_tag);
        match bytes.get(name_at) {
            None => return false,
            Some(b) if b.is_ascii_alphabetic() => {}
            // `<!…>`, `<?…>`, `</ …>`: a bogus comment, up to the first `>`.
            Some(_) if rest.starts_with(['!', '?']) || end_tag => {
                let Some(close) = markup[name_at..].find('>') else {
                    return false;
                };
                at = name_at + close + 1;
                continue;
            }
            // A `<` that opens nothing is text.
            Some(_) => {
                at = open + 1;
                continue;
            }
        }
        let mut index = name_at;
        while index < bytes.len() && !space(bytes[index]) && !matches!(bytes[index], b'/' | b'>') {
            index += 1;
        }
        let name = markup[name_at..index].to_ascii_lowercase();
        if !end_tag && matches!(name.as_str(), "svg" | "math" | "plaintext") {
            return false;
        }
        // The attributes, up to the `>` that closes the tag.
        loop {
            while index < bytes.len() && (space(bytes[index]) || bytes[index] == b'/') {
                index += 1;
            }
            match bytes.get(index) {
                None => return false,
                Some(b'>') => break,
                Some(_) => {}
            }
            // A name: its first character whatever it is (`=` too), then up to a space, `/`,
            // `>` or `=`.
            index += 1;
            while index < bytes.len()
                && !space(bytes[index])
                && !matches!(bytes[index], b'/' | b'>' | b'=')
            {
                index += 1;
            }
            while index < bytes.len() && space(bytes[index]) {
                index += 1;
            }
            if bytes.get(index) != Some(&b'=') {
                continue;
            }
            index += 1;
            while index < bytes.len() && space(bytes[index]) {
                index += 1;
            }
            match bytes.get(index) {
                None => return false,
                Some(&quote @ (b'"' | b'\'')) => {
                    let Some(close) = bytes[index + 1..].iter().position(|&b| b == quote) else {
                        return false;
                    };
                    index += close + 2;
                }
                Some(b'>') => {}
                Some(_) => {
                    while index < bytes.len() && !space(bytes[index]) && bytes[index] != b'>' {
                        index += 1;
                    }
                }
            }
        }
        at = index + 1;
        if !end_tag && RAW_TEXT_ELEMENTS.contains(&name.as_str()) {
            // Its text, with no `<` but its end tag's: `</name` and a space, `/` or `>`.
            let Some(close) = markup[at..].find('<') else {
                return false;
            };
            let tag = &markup[at + close..];
            let matches = tag.get(2..2 + name.len()).is_some_and(|spelled| {
                tag.starts_with("</") && spelled.eq_ignore_ascii_case(&name)
            }) && tag
                .as_bytes()
                .get(2 + name.len())
                .is_some_and(|&b| space(b) || matches!(b, b'/' | b'>'));
            if !matches {
                return false;
            }
            at += close;
        }
    }
    true
}

/// Where a comment's text `body` ends, past its `-->` or `--!>` (the first one).
fn comment_end(body: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(found) = body[from..].find("--") {
        let dashes = from + found;
        let after = &body[dashes + 2..];
        if after.starts_with('>') {
            return Some(dashes + 3);
        }
        if after.starts_with("!>") {
            return Some(dashes + 4);
        }
        from = dashes + 1;
    }
    None
}

/// Whether markup holds an inline handler: an attribute named `on` and letters, any case
/// (`<img onerror=go()>`, `<a/onclick="…">`), taken wherever it may be one (after white
/// space, a `/` or a quote).
fn inline_markup_handler(markup: &str) -> bool {
    solid_kernel::work::add(markup.len());
    let markup = markup.to_ascii_lowercase();
    let bytes = markup.as_bytes();
    markup.match_indices("on").any(|(at, _)| {
        at > 0
            && matches!(
                bytes[at - 1],
                b' ' | b'\t' | b'\n' | b'\r' | 0x0c | b'/' | b'"' | b'\''
            )
            && {
                let rest = &bytes[at + 2..];
                let letters = rest.iter().take_while(|b| b.is_ascii_alphabetic()).count();
                letters > 0
                    && rest[letters..]
                        .iter()
                        .find(|b| !b.is_ascii_whitespace())
                        .is_some_and(|&b| b == b'=')
            }
    })
}

/// An `on…` handler property (`onclick`; not a component's `onClick`).
fn handler(name: &str) -> bool {
    name.strip_prefix("on")
        .is_some_and(|rest| rest.starts_with(|first: char| first.is_ascii_lowercase()))
}

fn starts_on(name: &str) -> bool {
    name.get(..2)
        .is_some_and(|on| on.eq_ignore_ascii_case("on"))
}

/// The bit of [`INSTALLABLE`]' `name` in [`Intrinsics::installed`].
fn dom_bit(name: &str) -> Option<u16> {
    let index = INSTALLABLE.iter().position(|global| *global == name)?;
    Some(1 << index)
}

/// Which of [`INSTALLABLE`] `text` holds as a word (bit `i` the `i`th): with no identifier
/// character (a letter or digit of any script, `_`, `$`) on either side. Those names are made
/// of identifier characters only, so each such one is a whole run of them: the runs are
/// compared, in one pass over the text.
fn installable_words(text: &str) -> u16 {
    solid_kernel::work::add(text.len());
    let mut found = 0;
    for word in text.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$')) {
        if let Some(index) = INSTALLABLE.iter().position(|name| *name == word) {
            found |= 1 << index;
        }
    }
    found
}

/// Whether a string is ASCII and holds no three letters in a row once its white space and
/// control characters are skipped (as [`plain`] skips them). Every name [`found`] and
/// [`Text::runs_code`] look for (in the string or its plain form) and every one of
/// [`INSTALLABLE`] spells at least three letters in a row (`DOM`, `script`, `self`), so
/// [`Scan::text_but`] finds nothing in such a string and skips its scans (the SVG paths of an
/// icon module: `d="M40 128h176"`). A shortcut only: `wordless_strings_name_nothing` checks
/// it against the full scan.
fn wordless(text: &str) -> bool {
    let mut run = 0;
    for &byte in text.as_bytes() {
        if byte.is_ascii_alphabetic() {
            run += 1;
            if run >= 3 {
                return false;
            }
        } else if !byte.is_ascii() {
            // A character beyond ASCII may lowercase to letters (`K`, the Kelvin sign, to `k`).
            return false;
        } else if byte > b' ' && byte != 0x7f {
            run = 0;
        }
    }
    true
}

/// What [`Scan::text_but`] finds in a string: its [`Text`]'s names and whether it runs code,
/// and which of [`INSTALLABLE`] it holds as words (bit `i` the `i`th); and whether
/// [`Scan::reflected`] takes it.
#[derive(Clone, Copy)]
struct Named {
    found: u8,
    runs_code: bool,
    installable: u16,
    /// The string is one of [`REFLECTED`] ([`Scan::reflected`]).
    reflected: bool,
}

impl Named {
    fn of(text: &str) -> Named {
        // [`Text::of`]'s names and [`Text::runs_code`], without its ends: the plain form is the
        // whole of `script` (a whole plain end is the string), or ends `:script` (shorter than
        // a seam, so its tail does too).
        let plain = plain(text);
        let found = found(text, &plain);
        let runs_code = found & CODE != 0 || plain == "script" || plain.ends_with(":script");
        Named {
            found,
            runs_code,
            installable: installable_words(text),
            reflected: listed(REFLECTED, text),
        }
    }
}

/// What a JSX attribute's name alone says to [`Scan::visit_jsx_attribute`].
#[derive(Clone, Copy)]
struct AttributeName {
    /// One of [`REFLECTED`] ([`Scan::reflected`]).
    reflected: bool,
    /// One of [`CODE_MEMBERS`].
    code_member: bool,
    /// One of [`CODE_WRITES`].
    code_write: bool,
    /// `innerHTML`, `outerHTML` or `srcdoc`, in any case.
    markup: bool,
}

/// Every word of [`REFLECTED`], [`CODE_MEMBERS`] and [`CODE_WRITES`], sorted by length, then
/// bytes ([`among`]): an attribute's name among none of them is in none of the three tables
/// (`attribute_words_are_the_tables`).
const ATTRIBUTE_WORDS: [&str; 26] = [
    "text",
    "write",
    "Object",
    "srcdoc",
    "Reflect",
    "writeln",
    "_compile",
    "evaluate",
    "__proto__",
    "innerHTML",
    "innerText",
    "nodeValue",
    "outerHTML",
    "prototype",
    "attributes",
    "execCommand",
    "textContent",
    "setHTMLUnsafe",
    "parseFromString",
    "parseHTMLUnsafe",
    "getAttributeNode",
    "setAttributeNode",
    "getAttributeNodeNS",
    "insertAdjacentHTML",
    "setAttributeNodeNS",
    "createContextualFragment",
];

impl AttributeName {
    fn of(name: &str) -> AttributeName {
        let markup = "innerhtml outerhtml srcdoc"
            .split(' ')
            .any(|code| name.eq_ignore_ascii_case(code));
        if !among(&ATTRIBUTE_WORDS, name) {
            return AttributeName {
                reflected: false,
                code_member: false,
                code_write: false,
                markup,
            };
        }
        AttributeName {
            reflected: listed(REFLECTED, name),
            code_member: listed(CODE_MEMBERS, name),
            code_write: listed(CODE_WRITES, name),
            markup,
        }
    }
}

/// What [`Scan::text`] looks for in a string, as bits of [`Text::found`].
const CODE: u8 = 1;
const TIMER_NAME: u8 = 2;
const LISTENER_NAME: u8 = 4;
const OBSERVER_NAME: u8 = 8;
const PROTOTYPE_NAME: u8 = 16;

/// A string as code reads it: case, white space and control characters ignored.
fn plain(text: &str) -> String {
    solid_kernel::work::add(text.len());
    // ASCII with no white space or control character: its lowercase (the same characters).
    if text.is_ascii()
        && !text.as_bytes().contains(&b' ')
        && !text.as_bytes().iter().any(u8::is_ascii_control)
    {
        return text.to_ascii_lowercase();
    }
    text.chars()
        .filter(|c| !c.is_whitespace() && !c.is_control())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The names found anywhere in a string (`raw`, and `plain` its [plain](plain) form): a
/// `javascript:` (or any `…script:`) URL or markup with a script, a timer's, a listener's or an
/// observer's name, a prototype's (`prototype`, `Prototype`, `__proto__`).
fn found(raw: &str, plain: &str) -> u8 {
    solid_kernel::work::add(raw.len() + plain.len());
    let mut found = 0;
    if holds(plain, "script:") || holds(plain, "<script") {
        found |= CODE;
    }
    // The names with no uppercase letter (`camel_names_are_the_tables`).
    if holds(raw, "scheduler") {
        found |= TIMER_NAME;
    }
    if holds(raw, "prototype") || holds(raw, "__proto__") {
        found |= PROTOTYPE_NAME;
    }
    // Every other name holds an uppercase letter ([`CAMEL_NAMES`]): where it is in `raw`, its
    // first one is one of `raw`'s, so each of those is checked for the names around it, in
    // one pass.
    let bytes = raw.as_bytes();
    for (index, &byte) in bytes.iter().enumerate() {
        if !byte.is_ascii_uppercase() {
            continue;
        }
        for &(name, at, flag) in &CAMEL_NAMES {
            if found & flag == 0
                && name.as_bytes()[at] == byte
                && index >= at
                && bytes[index - at..].starts_with(name.as_bytes())
            {
                found |= flag;
            }
        }
    }
    found
}

/// The index of `name`'s first uppercase ASCII letter (its length if none).
const fn first_upper(name: &str) -> usize {
    let bytes = name.as_bytes();
    let mut index = 0;
    while index < bytes.len() && !bytes[index].is_ascii_uppercase() {
        index += 1;
    }
    index
}

/// The names [`found`] looks for that hold an uppercase letter, each with the index of its
/// first one and the name's flag: [`TIMERS`] but `scheduler`, [`LISTENERS`], `Observer`,
/// [`mutation_event`]'s, and `Prototype` (`camel_names_are_the_tables`).
const CAMEL_NAMES: [(&str, usize, u8); 23] = {
    const NAMES: [(&str, u8); 23] = [
        ("cancelAnimationFrame", TIMER_NAME),
        ("cancelIdleCallback", TIMER_NAME),
        ("clearImmediate", TIMER_NAME),
        ("clearInterval", TIMER_NAME),
        ("clearTimeout", TIMER_NAME),
        ("queueMicrotask", TIMER_NAME),
        ("requestAnimationFrame", TIMER_NAME),
        ("requestIdleCallback", TIMER_NAME),
        ("setImmediate", TIMER_NAME),
        ("setInterval", TIMER_NAME),
        ("setTimeout", TIMER_NAME),
        ("addEventListener", LISTENER_NAME),
        ("dispatchEvent", LISTENER_NAME),
        ("removeEventListener", LISTENER_NAME),
        ("Observer", OBSERVER_NAME),
        ("DOMAttrModified", OBSERVER_NAME),
        ("DOMAttributeNameChanged", OBSERVER_NAME),
        ("DOMCharacterDataModified", OBSERVER_NAME),
        ("DOMElementNameChanged", OBSERVER_NAME),
        ("DOMNodeInserted", OBSERVER_NAME),
        ("DOMNodeRemoved", OBSERVER_NAME),
        ("DOMSubtreeModified", OBSERVER_NAME),
        ("Prototype", PROTOTYPE_NAME),
    ];
    let mut names = [("", 0, 0); 23];
    let mut index = 0;
    while index < NAMES.len() {
        let (name, flag) = NAMES[index];
        names[index] = (name, first_upper(name), flag);
        index += 1;
    }
    names
};

/// Whether `text` holds a legacy mutation event's name (`DOMAttrModified`, `DOMNodeInserted`,
/// ...): its listener sees the DOM's writes synchronously and in order with no built-in
/// replaced, an observer as a `MutationObserver` is (route 7; #350 review).
fn mutation_event(text: &str) -> bool {
    holds(text, "DOM") && MUTATION_EVENTS.iter().any(|name| holds(text, name))
}

/// The legacy mutation events' names ([`mutation_event`]).
const MUTATION_EVENTS: [&str; 7] = [
    "DOMAttrModified",
    "DOMAttributeNameChanged",
    "DOMCharacterDataModified",
    "DOMElementNameChanged",
    "DOMNodeInserted",
    "DOMNodeRemoved",
    "DOMSubtreeModified",
];

/// The characters a string's ends keep: more than the longest name [`found`] looks for
/// (`requestAnimationFrame`), so a name across the seam of a concatenation is in the ends.
const SEAM: usize = 32;

/// A string's first and last [`SEAM`] characters.
#[derive(Clone, Debug, PartialEq)]
struct Ends {
    head: String,
    tail: String,
    /// `head` is the whole string.
    whole: bool,
}

/// The first `count` characters of `text` (sliced where it is ASCII).
fn first_chars(text: &str, count: usize) -> String {
    if text.is_ascii() {
        text[..text.len().min(count)].to_owned()
    } else {
        text.chars().take(count).collect()
    }
}

/// The last `count` characters of `text` (sliced where it is ASCII).
fn last_chars(text: &str, count: usize) -> String {
    if text.is_ascii() {
        text[text.len().saturating_sub(count)..].to_owned()
    } else {
        let all = text.chars().count();
        text.chars().skip(all.saturating_sub(count)).collect()
    }
}

/// How many characters `text` has.
fn chars(text: &str) -> usize {
    if text.is_ascii() {
        text.len()
    } else {
        text.chars().count()
    }
}

impl Ends {
    fn of(text: &str) -> Ends {
        Ends {
            head: first_chars(text, SEAM),
            tail: last_chars(text, SEAM),
            whole: chars(text) <= SEAM,
        }
    }

    /// `self` then `next`, and the seam between them (`self`'s tail and `next`'s head).
    fn join(&self, next: &Ends) -> (Ends, String) {
        let seam = format!("{}{}", self.tail, next.head);
        let head = if self.whole {
            format!("{}{}", self.head, next.head)
        } else {
            self.head.clone()
        };
        let tail = if next.whole {
            format!("{}{}", self.tail, next.tail)
        } else {
            next.tail.clone()
        };
        let whole = self.whole && next.whole && chars(&head) <= SEAM;
        let head = first_chars(&head, SEAM);
        let tail = last_chars(&tail, SEAM);
        (Ends { head, tail, whole }, seam)
    }
}

/// A folded string in constant space: what [`found`] finds in it, and its ends as written and
/// [plain](plain), enough for a concatenation's.
#[derive(Clone, Debug, PartialEq)]
struct Text {
    found: u8,
    raw: Ends,
    plain: Ends,
}

impl Text {
    fn of(text: &str) -> Text {
        let plain = plain(text);
        Text {
            found: found(text, &plain),
            raw: Ends::of(text),
            plain: Ends::of(&plain),
        }
    }

    fn join(&self, next: &Text) -> Text {
        // Joined to an empty string, a text is itself: the seam is a part of it, whose names
        // it already holds ([`found`] finds in a part only what it finds in the whole).
        if self.is_empty() {
            return next.clone();
        }
        if next.is_empty() {
            return self.clone();
        }
        let (raw, raw_seam) = self.raw.join(&next.raw);
        let (plain, plain_seam) = self.plain.join(&next.plain);
        Text {
            found: self.found | next.found | found(&raw_seam, &plain_seam),
            raw,
            plain,
        }
    }

    fn is_empty(&self) -> bool {
        self.raw.whole && self.raw.head.is_empty()
    }

    /// Whether the string is or makes code: [`CODE`], or a script's tag name.
    fn runs_code(&self) -> bool {
        self.found & CODE != 0
            || (self.plain.whole && self.plain.head == "script")
            || self.plain.tail.ends_with(":script")
    }
}

/// R4b: what calls do with a binding a user type guard may narrow ([`Scan::guarded`]).
enum Guarded {
    /// Every call on it calls this one method of it (a key's own: `t.index()`).
    Method(String),
    /// A call takes it, calls a computed member of it, or two methods of it.
    Other,
}

/// A key the module cannot tell that TypeScript may (R4b, [`Intrinsics::find_keys`]): a
/// computed member's key (read or written), a destructuring pattern's or a patch's, where the
/// type layer is asked whether its value is a number, a bigint, a boolean, `null`,
/// `undefined` or a string [`inert_key_name`] accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TypedKey {
    /// The key (its inner expression, under parentheses and TypeScript's wrappers: `k as
    /// "a"`, `k!` are asked at `k`): what [`Intrinsics::find_told`] takes as told.
    pub site: Span,
    /// Where to ask: a binding's declaration (a parameter's or a `const`'s name, whose type no
    /// control flow narrows), a static member's name, or a called identifier's or member's
    /// name.
    pub token: Span,
    /// The value is what a call of the token's value returns (each call signature's).
    pub called: bool,
    /// The token names a member or a callee: its declaration's own file must be one
    /// TypeScript checks (not a package's declaration file).
    pub declared: bool,
}

/// A key the walk could not tell ([`TypedKey`]), and what keeps the type at its token honest,
/// checked once the walk is done.
struct Candidate {
    site: Span,
    key: TypedKey,
    shape: Shape,
}

enum Shape {
    /// An identifier key: its binding must be a parameter with no default or a `const` with
    /// no annotation, and no assertion may produce its value.
    Binding(SymbolId),
    /// A member or call key: no call may take the chain's root as an argument or call a
    /// method on it (a user type guard), but the key's own method (`method`).
    Member {
        root: Option<SymbolId>,
        method: Option<String>,
    },
}

/// The binding at the root of a static member chain (`a` in `a.b.c`, `a?.b`), or `None`.
fn chain_root(expression: &Expression<'_>, scoping: &Scoping) -> Option<SymbolId> {
    match expression.get_inner_expression() {
        Expression::Identifier(identifier) => resolved(scoping, identifier),
        Expression::StaticMemberExpression(member) => chain_root(&member.object, scoping),
        Expression::ChainExpression(chain) => match &chain.expression {
            ChainElement::StaticMemberExpression(member) => chain_root(&member.object, scoping),
            _ => None,
        },
        _ => None,
    }
}

/// A member `open` read (`d.open`, `d["open"]`, `d?.open`), the value held.
fn member_open(expression: &Expression<'_>) -> bool {
    let expression = expression.get_inner_expression();
    let member = match expression {
        Expression::ChainExpression(chain) => chain.expression.as_member_expression(),
        expression => expression.as_member_expression(),
    };
    member.is_some_and(|member| {
        member
            .static_property_name()
            .is_some_and(|name| name == "open")
    })
}

/// #348: the global `document`: unresolved (or ambient), or read off an unresolved `window`,
/// `self`, `globalThis` or `global` (`window.document`).
fn global_document(expression: &Expression<'_>, scoping: &Scoping) -> bool {
    let unresolved =
        |expression: &Expression<'_>, names: &str| match expression.get_inner_expression() {
            Expression::Identifier(identifier) => {
                listed(names, &identifier.name) && resolved(scoping, identifier).is_none()
            }
            _ => false,
        };
    match expression.get_inner_expression() {
        expression @ Expression::Identifier(_) => unresolved(expression, "document"),
        Expression::StaticMemberExpression(member) => {
            member.property.name == "document" && unresolved(&member.object, GLOBAL_OBJECTS)
        }
        _ => false,
    }
}

/// Whether `expression` holds a TypeScript assertion other than `as const` (`x as T`,
/// `<T>x`): a value TypeScript did not check against the type it then carries.
fn asserts(expression: &Expression<'_>) -> bool {
    struct Finds(bool);
    impl<'a> Visit<'a> for Finds {
        fn visit_ts_as_expression(&mut self, expression: &TSAsExpression<'a>) {
            let constant = matches!(&expression.type_annotation, TSType::TSTypeReference(reference)
                if matches!(&reference.type_name, TSTypeName::IdentifierReference(name) if name.name == "const"));
            self.0 |= !constant;
            walk::walk_ts_as_expression(self, expression);
        }
        fn visit_ts_type_assertion(&mut self, expression: &TSTypeAssertion<'a>) {
            self.0 = true;
            walk::walk_ts_type_assertion(self, expression);
        }
    }
    let mut finds = Finds(false);
    finds.visit_expression(expression);
    finds.0
}

/// What the module may replace or reach ([module documentation](self)), computed once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Intrinsics {
    /// The groups some route touches, by [`Builtin::bit`].
    touched: u16,
    opaque: bool,
    /// A member named `toString`, `valueOf` or `toJSON` written on any receiver, or a key the
    /// module does not spell (the scan's `stringifier_written` and `json_written`).
    stringifier: bool,
    /// The [`INSTALLABLE`] the module may install or replace, by [`dom_bit`].
    installed: u16,
}

impl Intrinsics {
    /// Two walks of `program` (its declarators, then the routes) and one pass over its symbols.
    pub fn find<'a>(program: &Program<'a>, scoping: &Scoping) -> Intrinsics {
        Self::scan(program, scoping, &FxHashSet::default(), None)
    }

    /// [`Intrinsics::find`], with the keys it could not tell that the type layer may (R4b,
    /// [`TypedKey`]): [`Intrinsics::find_told`] given their sites is the verdict where each
    /// is told.
    pub fn find_keys<'a>(program: &Program<'a>, scoping: &Scoping) -> (Intrinsics, Vec<TypedKey>) {
        let mut keys = Vec::new();
        let found = Self::scan(program, scoping, &FxHashSet::default(), Some(&mut keys));
        (found, keys)
    }

    /// [`Intrinsics::find`] where each key at `told` (a [`TypedKey::site`]) is one the type
    /// layer tells (R4b): its value is a number, a bigint, a boolean, `null`, `undefined` or
    /// a string [`inert_key_name`] accepts. Read, it names nothing (as `xs[0]`); written on
    /// anything but a fresh literal (RW1), it touches [`Builtin::ArrayProto`],
    /// [`Builtin::ObjectProto`] and [`Builtin::Dom`] only (an array's hole, `({})[0]`, a DOM
    /// collection's index) instead of every group; a fresh literal's patch through it names
    /// nothing.
    pub fn find_told<'a>(
        program: &Program<'a>,
        scoping: &Scoping,
        told: &FxHashSet<Span>,
    ) -> Intrinsics {
        Self::scan(program, scoping, told, None)
    }

    fn scan<'a>(
        program: &Program<'a>,
        scoping: &Scoping,
        told: &FxHashSet<Span>,
        keys: Option<&mut Vec<TypedKey>>,
    ) -> Intrinsics {
        let mut declarators = Declarators {
            scoping,
            found: FxHashMap::default(),
            plain: FxHashMap::default(),
            written: FxHashSet::default(),
            key_bindings: FxHashSet::default(),
            asserted: FxHashSet::default(),
            // A JSDoc cast (`/** @type {T} */ (x)`, checked JavaScript's `x as T`): every
            // comment naming a type tag, whose declarator then counts as asserting.
            casts: program
                .comments
                .iter()
                .filter(|comment| {
                    let text = comment.span.source_text(program.source_text);
                    text.contains("@type") || text.contains("@satisfies")
                })
                .map(|comment| comment.span)
                .collect(),
            assertions: std::collections::BTreeSet::new(),
            open_held: FxHashSet::default(),
            alias_edges: Vec::new(),
            document_open: FxHashSet::default(),
            open_inits: FxHashSet::default(),
            added: FxHashMap::default(),
        };
        declarators.visit_program(program);
        declarators.aliases();
        let mut scan = Scan {
            told,
            asking: keys.is_some(),
            candidates: Vec::new(),
            guarded: FxHashMap::default(),
            told_receivers: Vec::new(),
            scoping,
            script: crate::script::is_script(program),
            found: Intrinsics::default(),
            consumed: FxHashSet::default(),
            fresh: FxHashMap::default(),
            receivers: Vec::new(),
            callees: FxHashSet::default(),
            constructed: FxHashSet::default(),
            places: FxHashSet::default(),
            code: Vec::new(),
            functions: FxHashSet::default(),
            declarators: declarators.found,
            keyed: Vec::new(),
            targets: FxHashSet::default(),
            logical: FxHashSet::default(),
            symbol_keyed: false,
            resolvers: FxHashSet::default(),
            promise_written: false,
            stringified: Vec::new(),
            stringifier_written: false,
            json_written: false,
            written: FxHashSet::default(),
            folds: RefCell::default(),
            strict: false,
            animated: false,
            image: false,
            spelled_targets: FxHashSet::default(),
            specifier: None,
            inert: FxHashSet::default(),
            texts: FxHashMap::default(),
            named: FxHashMap::default(),
            attribute_names: FxHashMap::default(),
            native: false,
            text_sink: false,
            element: false,
            scripted: false,
            owners: Vec::new(),
            uses_this: FxHashSet::default(),
            function_spans: FxHashMap::default(),
            timer_this: Vec::new(),
            patch_keyed: Vec::new(),
            patch_symbol: false,
            members_written: std::mem::take(&mut declarators.written),
            held_objects: FxHashSet::default(),
            open_receivers: Vec::new(),
            open_written: false,
            member_reads: FxHashMap::default(),
            exported: FxHashSet::default(),
            key_uses: 0,
            patch_uses: 0,
            math_written: false,
            assigned: false,
            quiet: FxHashMap::default(),
            tested_sets: vec![Vec::new()],
            quiet_uses: 0,
            tagged: FxHashSet::default(),
            tested_receivers: Vec::new(),
            loop_keys: FxHashMap::default(),
            iterated: FxHashMap::default(),
            kept_reads: FxHashMap::default(),
            loop_arrays: Vec::new(),
            looped: false,
            handed: FxHashSet::default(),
            closed: FxHashSet::default(),
            dropped_statements: FxHashSet::default(),
            dropped: FxHashSet::default(),
            handlers: Vec::new(),
            sees_call: FxHashSet::default(),
            handler_checked: FxHashSet::default(),
            member_objects: FxHashMap::default(),
            self_bound: FxHashMap::default(),
            bound_receivers: Vec::new(),
            target_member_read: false,
            script_globals: FxHashSet::default(),
            head_declarations: FxHashSet::default(),
            web_helpers: FxHashMap::default(),
            web_namespaces: FxHashSet::default(),
            web_calls: FxHashMap::default(),
            web_namespace_uses: FxHashMap::default(),
            open_held: std::mem::take(&mut declarators.open_held),
            document_open: std::mem::take(&mut declarators.document_open),
            open_inits: std::mem::take(&mut declarators.open_inits),
            open_uses: FxHashMap::default(),
            spread_holders: FxHashSet::default(),
            fresh_writes: FxHashMap::default(),
            fresh_checked: FxHashSet::default(),
            added: std::mem::take(&mut declarators.added),
            entries_holders: FxHashSet::default(),
            fresh_urls: FxHashSet::default(),
            member_object_refs: FxHashMap::default(),
            evaluators: FxHashSet::default(),
            spelled_evaluations: FxHashMap::default(),
        };
        // Solid's DOM helpers imported (#314), and Node's evaluator (#348).
        for statement in &program.body {
            let Statement::ImportDeclaration(declaration) = statement else {
                continue;
            };
            let source = declaration.source.value.as_str();
            if source.is_some_and(evaluator_module) {
                scan.reach();
                // Each binding it gives is followed: a string the module does not spell, run
                // there, may install a DOM global.
                for specifier in declaration.specifiers.iter().flatten() {
                    scan.evaluators.extend(specifier.local().symbol_id.get());
                }
            }
            if !matches!(source, Some("@solidjs/web" | "solid-js/web")) {
                continue;
            }
            for specifier in declaration.specifiers.iter().flatten() {
                match specifier {
                    ImportDeclarationSpecifier::ImportSpecifier(specifier) => {
                        if let Some(symbol) = specifier.local.symbol_id.get()
                            && let imported = specifier.imported.name().as_str()
                            && listed(WEB_HELPERS, imported)
                        {
                            scan.web_helpers.insert(symbol, imported.to_owned());
                        }
                    }
                    ImportDeclarationSpecifier::ImportNamespaceSpecifier(specifier) => {
                        scan.web_namespaces.extend(specifier.local.symbol_id.get());
                    }
                    ImportDeclarationSpecifier::ImportDefaultSpecifier(_) => {}
                }
            }
        }
        for symbol in scoping.symbol_ids() {
            for reference in scoping.get_resolved_references(symbol) {
                solid_kernel::work::tick();
                if reference.is_write() {
                    scan.written.insert(symbol);
                    break;
                }
            }
            // A classic script's top-level `var self` (`window`, `globalThis`, …) declares
            // nothing new: the name is the global object's property (#342). So does a function
            // a block of sloppy code declares (Annex B's `var`: `if (c) { function self() {} }`
            // leaves `self` the window until the block runs), and, taken for one, a top-level
            // function (review of #342). The code routes' names too (`var setTimeout;
            // setTimeout(s)` runs `s`).
            let name = scoping.symbol_name(symbol);
            if scan.script
                && scoping.symbol_scope_id(symbol) == scoping.root_scope_id()
                && scoping
                    .symbol_flags(symbol)
                    .intersects(SymbolFlags::FunctionScopedVariable | SymbolFlags::Function)
                && (listed(GLOBAL_ROUTES, name)
                    || listed(EVALUATORS, name)
                    || name == "importScripts"
                    || name == "location"
                    || handler(name))
            {
                scan.script_globals.insert(symbol);
            }
            if shadows(scoping, symbol) {
                let name = scoping.symbol_name(symbol);
                // A classic script's top-level `var` or function is the global object's.
                if scan.script {
                    scan.install(name);
                }
                for group in Builtin::ALL {
                    if group.global(name) {
                        scan.touch(group);
                    }
                }
            }
        }
        scan.visit_program(program);
        // Node's `vm` reached (#348): the DOM globals stay judged by the strings the module
        // spells only where every use of it runs one.
        if scan.evaluators.iter().any(|&symbol| {
            scan.spelled_evaluations.get(&symbol).copied()
                != Some(scoping.get_resolved_references(symbol).count())
        }) {
            scan.found.installed = u16::MAX;
        }
        if scan.fresh_urls.iter().any(|&symbol| {
            scan.exported.contains(&symbol)
                || scan.member_object_refs.get(&symbol).copied()
                    != Some(scoping.get_resolved_references(symbol).count())
        }) {
            scan.opaque();
        }
        // A namespace held (#348: `run(web)`, `export { web }`, `const s = web.spread`), as a
        // helper held.
        for &symbol in &scan.web_namespaces {
            // A type's reference runs nothing (`typeof web.render`, review of #348).
            let references = scoping
                .get_resolved_references(symbol)
                .filter(|reference| reference.flags().is_value())
                .count();
            if scan.web_namespace_uses.get(&symbol).copied().unwrap_or(0) != references {
                scan.found.opaque = true;
                scan.found.installed = u16::MAX;
            }
        }
        // A helper held other than as a direct callee (`const set = setAttribute`, an
        // argument, an export) may be called with anything.
        for &symbol in scan.web_helpers.keys() {
            let references = scoping.get_resolved_references(symbol).count();
            if scan.web_calls.get(&symbol).copied().unwrap_or(0) != references {
                scan.found.opaque = true;
                scan.found.installed = u16::MAX;
            }
        }
        // A1: `Object.assign` taken for named writes is the built-in only where the module
        // leaves `Object`'s statics alone (`Object = …`, `x.assign = …`): otherwise it is any
        // key writer, route 5's.
        if scan.assigned && scan.found.touched & Builtin::ObjectStatics.bit() != 0 {
            scan.all();
        }
        let mut key_uses = scan.key_uses;
        if !harmless_bindings(
            std::mem::take(&mut scan.keyed),
            &mut key_uses,
            scoping,
            &scan.declarators,
            &declarators.plain,
        ) {
            scan.opaque();
        }
        // #348: pairs `Object.fromEntries` is given, a key the module cannot tell written on
        // their binding (`Object.assign(pairs, x)`): any pair.
        if !scan.entries_holders.is_empty()
            && scan
                .receivers
                .iter()
                .any(|symbol| scan.entries_holders.contains(symbol))
        {
            scan.patch_any();
        }
        // #348: a spread literal's binding given an `on…` key that may be a string, or a key
        // the module cannot tell (`o[k] = s`, `Object.assign(o, x)`: `innerHTML` maybe).
        // Each key written on it is judged as the spread writes it (review of #348:
        // `o["prop:innerHTML"] = s`, `o["xlink:href"] = u`).
        if !scan.spread_holders.is_empty() {
            let keyed: FxHashSet<SymbolId> = scan.receivers.iter().copied().collect();
            let mut holders: Vec<(SymbolId, bool)> = std::mem::take(&mut scan.spread_holders)
                .into_iter()
                .collect();
            holders.sort_unstable();
            let writes = std::mem::take(&mut scan.fresh_writes);
            for (symbol, element) in holders {
                if keyed.contains(&symbol) {
                    scan.opaque();
                }
                let outer = std::mem::replace(&mut scan.element, element);
                for (name, value) in writes.get(&symbol).into_iter().flatten() {
                    solid_kernel::work::tick();
                    scan.spread_prop(name, *value, false);
                }
                scan.element = outer;
            }
        }
        for symbol in std::mem::take(&mut scan.receivers) {
            match scan.fresh.get(&symbol) {
                Some(true) => scan.touch(Builtin::ArrayProto),
                Some(false) => {}
                None => scan.all(),
            }
        }
        // RW1: a binding written through a key the type layer tells.
        for symbol in std::mem::take(&mut scan.told_receivers) {
            match scan.fresh.get(&symbol) {
                Some(true) => scan.touch(Builtin::ArrayProto),
                Some(false) => {}
                None => scan.told_write(),
            }
        }
        let clean = |symbol: &SymbolId| {
            scoping.symbol_redeclarations(*symbol).is_empty() && !scan.written.contains(symbol)
        };
        let function = |symbol: &SymbolId| scan.functions.contains(symbol) && clean(symbol);
        let resolver = |symbol: &SymbolId| {
            scan.resolvers.contains(symbol) && !scan.promise_written && clean(symbol)
        };
        if !scan
            .code
            .iter()
            .all(|symbol| function(symbol) || resolver(symbol))
            || (!scan.stringified.is_empty()
                && (scan.stringifier_written || !scan.stringified.iter().all(function)))
        {
            scan.opaque();
        }
        if scan.symbol_keyed && scan.found.touched & Builtin::Symbol.bit() != 0 {
            scan.opaque();
        }
        // A patch's computed key named nothing only if its bindings hold no string and its
        // symbols are the built-in `Symbol`'s (#333).
        let mut patch_uses = scan.patch_uses;
        if !harmless_bindings(
            std::mem::take(&mut scan.patch_keyed),
            &mut patch_uses,
            scoping,
            &scan.declarators,
            &declarators.plain,
        ) || (scan.patch_symbol && scan.found.touched & Builtin::Symbol.bit() != 0)
        {
            scan.patch_any();
        }
        // #348: a holder of the global `document`'s `open` passed on (`const o = document.open;
        // run(o, u)`): every reference calls it or gives it to an alias, itself followed.
        if !scan.document_open.is_empty() {
            let mut aliased: FxHashMap<SymbolId, usize> = FxHashMap::default();
            for &(from, _) in &declarators.alias_edges {
                *aliased.entry(from).or_default() += 1;
            }
            if scan.document_open.iter().any(|symbol| {
                scan.open_uses.get(symbol).copied().unwrap_or(0)
                    + aliased.get(symbol).copied().unwrap_or(0)
                    != scoping
                        .get_resolved_references(*symbol)
                        .inspect(|_| solid_kernel::work::tick())
                        .count()
            }) {
                scan.reach();
            }
        }
        // R5: a member `open` called on a literal of the module's that owns it.
        for symbol in std::mem::take(&mut scan.open_receivers) {
            if !scan.own_open(symbol) {
                scan.opaque();
            }
        }
        // A function a timer is given whose own `this` it reads: the timer calls it with the
        // global object (#341, G1).
        for callback in std::mem::take(&mut scan.timer_this) {
            let function = match callback {
                Ok(span) => Some(span),
                Err(symbol) => scan.function_spans.get(&symbol).copied(),
            };
            if function.is_some_and(|span| scan.uses_this.contains(&span)) {
                scan.reach();
            }
        }
        // An `EventTarget` method's member read, where the module writes a prototype a getter
        // returning its receiver may sit on (`Function.prototype.me`, review of #342).
        if scan.target_member_read
            && scan.found.touched & (Builtin::FunctionProto.bit() | Builtin::ObjectProto.bit()) != 0
        {
            scan.reach();
        }
        // An `EventTarget` method bound to its own object's binding, never written (#342).
        for symbol in std::mem::take(&mut scan.bound_receivers) {
            if scan.written.contains(&symbol) || !scoping.symbol_redeclarations(symbol).is_empty() {
                scan.reach();
            }
        }
        // A function written to a window-reflecting handler that reads its `this`, its
        // parameters or `arguments`: the window calls it with itself as `this` and an event
        // whose `currentTarget` it is (#342).
        for value in std::mem::take(&mut scan.handlers) {
            let function = match value {
                Ok(span) => Some(span),
                Err(symbol) => scan.function_spans.get(&symbol).copied().filter(|_| {
                    scoping.symbol_redeclarations(symbol).is_empty()
                        && !scan.written.contains(&symbol)
                }),
            };
            if function
                .is_none_or(|span| scan.uses_this.contains(&span) || scan.sees_call.contains(&span))
            {
                scan.reach();
            }
        }
        // R6: a loop's array keeps the strings it was taken for, iterated by the built-in.
        for symbol in std::mem::take(&mut scan.loop_arrays) {
            if !scan.kept_array(symbol) {
                scan.opaque();
            }
        }
        if scan.looped && scan.found.touched & Builtin::ArrayProto.bit() != 0 {
            scan.opaque();
        }
        // R3b: a filter's receiver taken for a real array is one.
        for symbol in std::mem::take(&mut scan.tested_receivers) {
            if !scan.real_binding(symbol) {
                scan.opaque();
            }
        }
        // R3: a quiet read's conversion is the realm's, a callback's test the array's.
        if (scan.quiet_uses & QUIET_CONVERTED != 0
            && scan.found.touched & Builtin::Conversions.bit() != 0)
            || (scan.quiet_uses & QUIET_TESTED != 0
                && scan.found.touched & Builtin::ArrayProto.bit() != 0)
        {
            scan.opaque();
        }
        // R2: a key a `Math` or `Number` call gives is a number only where it is the built-in
        // (checked last: `Scan::all` and `Scan::patch_any` above may write it).
        // An `&&`'s falsy left names nothing only where `document.all`'s string is its own.
        let replaced = |scan: &Scan<'_, '_>, uses: u8| {
            (uses & MATH_USE != 0 && scan.math_written)
                || (uses & NUMBER_USE != 0 && scan.found.touched & Builtin::Conversions.bit() != 0)
                || (uses & FALSY_USE != 0 && scan.stringifier_written)
        };
        if replaced(&scan, patch_uses) {
            scan.patch_any();
        }
        if replaced(&scan, key_uses) {
            scan.opaque();
        }
        scan.found.stringifier = scan.stringifier_written || scan.json_written;
        if let Some(keys) = keys {
            let mut seen = FxHashSet::default();
            for candidate in std::mem::take(&mut scan.candidates) {
                solid_kernel::work::tick();
                if seen.contains(&candidate.site) {
                    continue;
                }
                let asked = match candidate.shape {
                    // Asked at its declaration (the declared type, which no guard narrows):
                    // a parameter with no default, or a `const` with no annotation whose
                    // initializer holds no assertion (its inferred type is the initializer's).
                    Shape::Binding(symbol) => {
                        declarators.key_bindings.contains(&symbol)
                            && !declarators.asserted.contains(&symbol)
                            && !scan.written.contains(&symbol)
                            && scoping.symbol_redeclarations(symbol).is_empty()
                    }
                    // A user type guard (`x is T`, `asserts x is T`, `this is T`) narrows what
                    // a call takes or is called on: none may, but the key's own method.
                    Shape::Member { root, ref method } => {
                        root.is_some_and(|root| match scan.guarded.get(&root) {
                            None => true,
                            Some(Guarded::Method(called)) => method.as_ref() == Some(called),
                            Some(Guarded::Other) => false,
                        })
                    }
                };
                if asked {
                    seen.insert(candidate.site);
                    keys.push(candidate.key);
                }
            }
        }
        scan.found
    }

    /// Nothing proven: every group not intact and the module opaque (a module too deep to
    /// walk).
    pub fn unknown() -> Intrinsics {
        Intrinsics {
            touched: ALL,
            opaque: true,
            stringifier: true,
            installed: u16::MAX,
        }
    }

    /// Whether the module visibly installs or replaces the global `name` ([module
    /// documentation](self), "The DOM globals"): `false` when it may, and for a name not in
    /// [`INSTALLABLE`]. Reaching the global object alone ([`Intrinsics::opaque`]'s first list)
    /// leaves it intact.
    pub fn dom_global_intact(&self, name: &str) -> bool {
        dom_bit(name).is_some_and(|bit| self.installed & bit == 0)
    }

    /// Whether the module may replace or observe `group`'s built-ins: `false` when it is
    /// [opaque](Intrinsics::opaque) or a route of the [module documentation](self) touches it.
    pub fn intact(&self, group: Builtin) -> bool {
        !self.opaque && self.touched & group.bit() == 0
    }

    /// The module reaches the global object or code from a string at all: nothing is intact.
    pub fn opaque(&self) -> bool {
        self.opaque
    }

    /// Whether the module may replace a conversion method: it writes a member named
    /// `toString`, `valueOf` or `toJSON` on any receiver (a prototype route 5 does not see: an
    /// unseen value's, `imported.toString = …`), or a key it does not spell
    /// (`Symbol.toPrimitive`), or is opaque.
    pub fn conversions_written(&self) -> bool {
        self.opaque || self.stringifier
    }
}

/// The first walk: each binding declared alone by a declarator with an initializer, its
/// declaration's kind, and the initializer (`None` when several declarators initialize it: a
/// `var`).
struct Declarators<'s, 'a> {
    scoping: &'s Scoping,
    found: FxHashMap<SymbolId, (VariableDeclarationKind, Option<&'a Expression<'a>>)>,
    /// Each binding's plain writes ([`harmless_bindings`]): how many (`x = e`, `x op= e`,
    /// `x++`), and the right sides whose value it may then hold (`=`, a logical assignment's,
    /// `+=`'s; another arithmetic operator's result is a number whatever its operands).
    plain: FxHashMap<SymbolId, (usize, Vec<&'a Expression<'a>>)>,
    /// The members in a write position, by span (through TypeScript's wrappers): an assignment's
    /// target (any operator, logical ones too; in a pattern, a `for … in/of` head), an update's,
    /// a `delete`'s operand (through an optional chain): no global-object read (W1).
    written: FxHashSet<Span>,
    /// R4b: the bindings whose declared type is the type of every value they hold: a
    /// parameter with no default, a `const` with no annotation (its type is its
    /// initializer's).
    key_bindings: FxHashSet<SymbolId>,
    /// R4b: the bindings a TypeScript assertion may produce: a `const`'s initializer holds
    /// one ([`asserts`]). (A written binding is never asked.)
    asserted: FxHashSet<SymbolId>,
    /// R4b: the comments a JSDoc cast may be (`/** @type {T} */ (x)`): a declarator holding
    /// one asserts.
    casts: Vec<Span>,
    /// R4b: where each TypeScript assertion other than `as const` starts, for
    /// [`Declarators::asserting`].
    assertions: std::collections::BTreeSet<u32>,
    /// #348: the bindings that may hold a member `open` read off its object (`const o =
    /// document.open`, `const { open } = d`, `o = w.open`): called, it is that `open`
    /// called unbound ([`Scan::open_call`]).
    open_held: FxHashSet<SymbolId>,
    /// #348: a binding given another's value (`const o2 = o`, `o2 = o`): `(from, to)`, so a
    /// holder's alias holds its `open` too, in either order ([`Declarators::aliases`]).
    alias_edges: Vec<(SymbolId, SymbolId)>,
    /// #348: the holders whose `open` is the global `document`'s ([`global_document`]):
    /// passed on, another function may call it with a URL and three arguments.
    document_open: FxHashSet<SymbolId>,
    /// #348: the members `open` (by span) a holder is initialized or assigned with.
    open_inits: FxHashSet<Span>,
    /// #348: the elements each binding is given by a call of its `push`, `unshift` or
    /// `splice` (`pairs.push([k, f])`), and by a direct `=` to a computed member
    /// (`pairs[i] = [k, f]`; `None`: another write): the pairs `Object.fromEntries` may get.
    added: FxHashMap<SymbolId, Vec<Added<'a>>>,
}

/// An element a binding is given ([`Declarators::added`]).
#[derive(Clone, Copy)]
enum Added<'a> {
    /// A call of its `push`, `unshift` or `splice`: its arguments from this index.
    Call(&'a CallExpression<'a>, usize),
    /// A computed member given this value by `=`; `None`: in another write.
    Element(Option<&'a Expression<'a>>),
}

impl Declarators<'_, '_> {
    /// R4b: whether `span` holds an assertion (a TypeScript one already visited, or a JSDoc
    /// cast's comment).
    fn asserting(&self, span: Span) -> bool {
        self.assertions.range(span.start..span.end).next().is_some()
            || self
                .casts
                .iter()
                .any(|cast| span.start <= cast.start && cast.end <= span.end)
    }
}

impl<'a> Declarators<'_, 'a> {
    /// #348: `symbol` given `value` (a declarator's initializer or a direct `=`): a member
    /// `open` read makes it a holder ([`Declarators::open_held`]), the global `document`'s a
    /// [`Declarators::document_open`] one; another binding an alias, followed once the walk
    /// is done.
    fn holder(&mut self, symbol: SymbolId, value: &Expression<'a>) {
        let value = value.get_inner_expression();
        if member_open(value) {
            self.open_held.insert(symbol);
            self.open_inits.insert(value.span());
            let member = match value {
                Expression::ChainExpression(chain) => chain.expression.as_member_expression(),
                value => value.as_member_expression(),
            };
            if member.is_some_and(|member| global_document(member.object(), self.scoping)) {
                self.document_open.insert(symbol);
            }
        } else if let Expression::Identifier(identifier) = value
            && let Some(from) = resolved(self.scoping, identifier)
        {
            self.alias_edges.push((from, symbol));
        }
    }

    /// #348: each alias of a holder holds its `open` too (`const o2 = o`), however the
    /// aliases are ordered: a walk over the edges from the holders.
    fn aliases(&mut self) {
        if self.alias_edges.is_empty() {
            return;
        }
        let mut next: FxHashMap<SymbolId, Vec<SymbolId>> = FxHashMap::default();
        for &(from, to) in &self.alias_edges {
            solid_kernel::work::tick();
            next.entry(from).or_default().push(to);
        }
        let follow = |set: &mut FxHashSet<SymbolId>| {
            let mut work: Vec<SymbolId> = set.iter().copied().collect();
            while let Some(symbol) = work.pop() {
                solid_kernel::work::tick();
                for &to in next.get(&symbol).into_iter().flatten() {
                    if set.insert(to) {
                        work.push(to);
                    }
                }
            }
        };
        follow(&mut self.open_held);
        follow(&mut self.document_open);
        // A `document` holder holds a member `open`.
        self.open_held.extend(self.document_open.iter().copied());
    }

    fn plain_write(
        &mut self,
        identifier: &IdentifierReference<'a>,
        value: Option<&'a Expression<'a>>,
    ) {
        let Some(symbol) = identifier
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
        else {
            return;
        };
        let (count, values) = self.plain.entry(symbol).or_default();
        *count += 1;
        values.extend(value);
    }
}

impl<'a> Visit<'a> for Declarators<'_, 'a> {
    fn visit_ts_as_expression(&mut self, expression: &TSAsExpression<'a>) {
        let constant = matches!(&expression.type_annotation, TSType::TSTypeReference(reference)
            if matches!(&reference.type_name, TSTypeName::IdentifierReference(name) if name.name == "const"));
        if !constant {
            self.assertions.insert(expression.span.start);
        }
        walk::walk_ts_as_expression(self, expression);
    }

    fn visit_ts_type_assertion(&mut self, expression: &TSTypeAssertion<'a>) {
        self.assertions.insert(expression.span.start);
        walk::walk_ts_type_assertion(self, expression);
    }

    /// R4b: a callback's parameters hold what the call gives them, whose type an assertion in
    /// the callee or another argument may state unchecked (`(Object.keys(o) as K[]).forEach((k)
    /// => …)`, `Array.from(s as Set<K>, (k) => …)`): taken as asserted.
    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        walk::walk_call_expression(self, call);
        let callback = |argument: &Argument<'a>| {
            matches!(
                argument,
                Argument::ArrowFunctionExpression(_) | Argument::FunctionExpression(_)
            )
        };
        if !call.arguments.iter().any(callback) {
            return;
        }
        let asserted = self.asserting(call.callee.span())
            || call
                .arguments
                .iter()
                .any(|argument| !callback(argument) && self.asserting(argument.span()));
        if !asserted {
            return;
        }
        for argument in &call.arguments {
            let parameters = match argument {
                Argument::ArrowFunctionExpression(arrow) => &arrow.params,
                Argument::FunctionExpression(function) => &function.params,
                _ => continue,
            };
            for parameter in &parameters.items {
                if let BindingPattern::BindingIdentifier(binding) = &parameter.pattern
                    && let Some(symbol) = binding.symbol_id.get()
                {
                    self.asserted.insert(symbol);
                }
            }
        }
    }

    fn visit_simple_assignment_target(&mut self, target: &SimpleAssignmentTarget<'a>) {
        if let Some(member) = target_member(target) {
            self.written.insert(member.span());
        }
        walk::walk_simple_assignment_target(self, target);
    }

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        if unary.operator == UnaryOperator::Delete
            && let Some(member) = unchained_member(&unary.argument)
        {
            self.written.insert(member.span());
        }
        walk::walk_unary_expression(self, unary);
    }

    fn enter_node(&mut self, kind: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
        match kind {
            oxc_ast::AstKind::FormalParameter(parameter) => {
                if let BindingPattern::BindingIdentifier(binding) = &parameter.pattern
                    && parameter.initializer.is_none()
                    && let Some(symbol) = binding.symbol_id.get()
                {
                    self.key_bindings.insert(symbol);
                }
            }
            oxc_ast::AstKind::VariableDeclaration(declaration) => {
                let kind = declaration.kind;
                for declarator in &declaration.declarations {
                    if let BindingPattern::BindingIdentifier(binding) = &declarator.id
                        && let Some(symbol) = binding.symbol_id.get()
                        && let Some(init) = &declarator.init
                    {
                        if kind == VariableDeclarationKind::Const
                            && declarator.type_annotation.is_none()
                        {
                            self.key_bindings.insert(symbol);
                        }
                        if asserts(init)
                            || self.casts.iter().any(|cast| {
                                declarator.span.start <= cast.start
                                    && cast.end <= declarator.span.end
                            })
                        {
                            self.asserted.insert(symbol);
                        }
                    }
                    if let BindingPattern::BindingIdentifier(binding) = &declarator.id
                        && let Some(symbol) = binding.symbol_id.get()
                        && let Some(init) = &declarator.init
                    {
                        self.holder(symbol, init);
                    }
                    // `const { open } = document` (#348): the global `document`'s `open`.
                    if let BindingPattern::ObjectPattern(pattern) = &declarator.id
                        && declarator
                            .init
                            .as_ref()
                            .is_some_and(|init| global_document(init, self.scoping))
                    {
                        for property in &pattern.properties {
                            if property
                                .key
                                .static_name()
                                .is_some_and(|name| name == "open")
                            {
                                let binding = match &property.value {
                                    BindingPattern::BindingIdentifier(binding) => Some(binding),
                                    BindingPattern::AssignmentPattern(pattern) => {
                                        match &pattern.left {
                                            BindingPattern::BindingIdentifier(binding) => {
                                                Some(binding)
                                            }
                                            _ => None,
                                        }
                                    }
                                    _ => None,
                                };
                                self.document_open
                                    .extend(binding.and_then(|binding| binding.symbol_id.get()));
                            }
                        }
                    }
                    if let BindingPattern::BindingIdentifier(binding) = &declarator.id
                        && let Some(symbol) = binding.symbol_id.get()
                        && let Some(init) = &declarator.init
                    {
                        self.found
                            .entry(symbol)
                            .and_modify(|(_, init)| *init = None)
                            .or_insert((kind, Some(init)));
                    }
                }
            }
            // `const { open } = document`, `({ open: o }) => …` (#348).
            oxc_ast::AstKind::BindingProperty(property) => {
                if property
                    .key
                    .static_name()
                    .is_some_and(|name| name == "open")
                {
                    let binding = match &property.value {
                        BindingPattern::BindingIdentifier(binding) => Some(binding),
                        BindingPattern::AssignmentPattern(pattern) => match &pattern.left {
                            BindingPattern::BindingIdentifier(binding) => Some(binding),
                            _ => None,
                        },
                        _ => None,
                    };
                    self.open_held
                        .extend(binding.and_then(|binding| binding.symbol_id.get()));
                }
            }
            // `pairs.push([k, f])`, `pairs.splice(0, 0, [k, f])` (#348).
            oxc_ast::AstKind::CallExpression(call) => {
                if let Some(member) = call.callee.get_inner_expression().as_member_expression()
                    && let Expression::Identifier(object) = member.object().get_inner_expression()
                    && let Some(name) = member.static_property_name()
                    && let Some(from) = match name.as_str() {
                        Some("push" | "unshift") => Some(0),
                        Some("splice") => Some(2),
                        _ => None,
                    }
                    && let Some(symbol) = resolved(self.scoping, object)
                {
                    self.added
                        .entry(symbol)
                        .or_default()
                        .push(Added::Call(call, from));
                }
            }
            oxc_ast::AstKind::AssignmentExpression(assignment) => {
                // `pairs[i] = [k, f]` (#348).
                if let AssignmentTarget::ComputedMemberExpression(member) = &assignment.left
                    && let Expression::Identifier(object) = member.object.get_inner_expression()
                    && let Some(symbol) = resolved(self.scoping, object)
                {
                    let value = (assignment.operator == AssignmentOperator::Assign)
                        .then_some(&assignment.right);
                    self.added
                        .entry(symbol)
                        .or_default()
                        .push(Added::Element(value));
                }
                if let AssignmentTarget::AssignmentTargetIdentifier(identifier) = &assignment.left
                    && assignment.operator == AssignmentOperator::Assign
                    && let Some(symbol) = identifier
                        .reference_id
                        .get()
                        .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
                {
                    self.holder(symbol, &assignment.right);
                }
                if let AssignmentTarget::AssignmentTargetIdentifier(identifier) = &assignment.left {
                    let kept = matches!(
                        assignment.operator,
                        AssignmentOperator::Assign
                            | AssignmentOperator::Addition
                            | AssignmentOperator::LogicalOr
                            | AssignmentOperator::LogicalAnd
                            | AssignmentOperator::LogicalNullish
                    );
                    self.plain_write(identifier, kept.then_some(&assignment.right));
                }
            }
            oxc_ast::AstKind::UpdateExpression(update) => {
                if let SimpleAssignmentTarget::AssignmentTargetIdentifier(identifier) =
                    &update.argument
                {
                    self.plain_write(identifier, None);
                }
            }
            _ => {}
        }
    }
}

/// Whether `expression`'s value, as a property key, names no built-in whatever its operands
/// (#328): a number, a bigint, a boolean, `null`, `undefined` or a `typeof` string, or a
/// concatenation of those. A binding it reads is pushed on `bindings`, each to be proven so
/// once the walk knows its writes ([`harmless_bindings`]).
fn harmless(
    expression: &Expression<'_>,
    scoping: &Scoping,
    bindings: &mut Vec<SymbolId>,
    uses: &mut u8,
) -> bool {
    solid_kernel::work::tick();
    match expression.get_inner_expression() {
        Expression::NumericLiteral(_)
        | Expression::BigIntLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_)
        // A number, whatever its operand.
        | Expression::UpdateExpression(_) => true,
        // `-`, `+`, `~`: a number or a bigint; `!`, `delete`: a boolean; `typeof`: a type's
        // name; `void`: `undefined`.
        Expression::UnaryExpression(_) => true,
        // `+` of two such values is one (`"undefined1"`, `"functionobject"` name nothing);
        // every other operator gives a number, a bigint or a boolean.
        Expression::BinaryExpression(binary) => {
            binary.operator != BinaryOperator::Addition
                || (harmless(&binary.left, scoping, bindings, uses)
                    && harmless(&binary.right, scoping, bindings, uses))
        }
        Expression::ConditionalExpression(conditional) => {
            harmless(&conditional.consequent, scoping, bindings, uses)
                && harmless(&conditional.alternate, scoping, bindings, uses)
        }
        // `&&` returns its left side only when falsy: `""`, `0`, `NaN`, `null`, … name nothing
        // (`document.all` aside: [`FALSY_USE`]).
        Expression::LogicalExpression(logical) => {
            (logical.operator == LogicalOperator::And && {
                *uses |= FALSY_USE;
                true
            } || harmless(&logical.left, scoping, bindings, uses))
                && harmless(&logical.right, scoping, bindings, uses)
        }
        Expression::SequenceExpression(sequence) => sequence
            .expressions
            .last()
            .is_some_and(|last| harmless(last, scoping, bindings, uses)),
        Expression::Identifier(identifier) => {
            match identifier
                .reference_id
                .get()
                .and_then(|reference| scoping.get_reference(reference).symbol_id())
            {
                Some(symbol) => {
                    bindings.push(symbol);
                    true
                }
                None => matches!(identifier.name.as_str(), "undefined" | "NaN" | "Infinity"),
            }
        }
        // R2: a number, where the global `Math` or `Number` is the built-in (the caller's
        // check, by `uses`): `Math.floor(x)`, `Math.random()`, `Number(s)`. An argument's
        // conversion may run code or throw; no key is read then.
        Expression::CallExpression(call) => {
            let unresolved = |expression: &Expression<'_>, name: &str| {
                matches!(expression.get_inner_expression(), Expression::Identifier(identifier)
                    if identifier.name == name
                        && identifier
                            .reference_id
                            .get()
                            .and_then(|reference| scoping.get_reference(reference).symbol_id())
                            .is_none())
            };
            match call.callee.get_inner_expression() {
                Expression::StaticMemberExpression(member)
                    if unresolved(&member.object, "Math")
                        && listed(MATH_NUMBERS, &member.property.name) =>
                {
                    *uses |= MATH_USE;
                    true
                }
                callee if unresolved(callee, "Number") => {
                    *uses |= NUMBER_USE;
                    true
                }
                _ => false,
            }
        }
        _ => false,
    }
}

/// Whether each of `bindings`, and each binding their values read, only ever holds a
/// [harmless](harmless) value: declared alone with an initializer (no redeclaration), every
/// write a plain one ([`Declarators::plain`]) whose kept right side is harmless. A loop's
/// counter (`for (let i = 0; i < n; i++)`) is.
fn harmless_bindings(
    bindings: Vec<SymbolId>,
    uses: &mut u8,
    scoping: &Scoping,
    declarators: &FxHashMap<SymbolId, (VariableDeclarationKind, Option<&Expression<'_>>)>,
    plain: &FxHashMap<SymbolId, (usize, Vec<&Expression<'_>>)>,
) -> bool {
    let mut seen = FxHashSet::default();
    let mut pending = bindings;
    while let Some(symbol) = pending.pop() {
        if !seen.insert(symbol) {
            continue;
        }
        let Some(&(_, Some(init))) = declarators.get(&symbol) else {
            return false;
        };
        if !scoping.symbol_redeclarations(symbol).is_empty() {
            return false;
        }
        let writes = scoping
            .get_resolved_references(symbol)
            .filter(|reference| {
                solid_kernel::work::tick();
                reference.is_write()
            })
            .count();
        let (count, values) = plain
            .get(&symbol)
            .map_or((0, &[][..]), |(count, values)| (*count, values.as_slice()));
        if writes != count
            || !harmless(init, scoping, &mut pending, uses)
            || !values
                .iter()
                .all(|value| harmless(value, scoping, &mut pending, uses))
        {
            return false;
        }
    }
    true
}

/// What an expression folds to under the JSX transform's static evaluation
/// (`solid_plan::confident`, Babel's `evaluateAndInline`), over-approximated: [`Folded::Any`]
/// where this module cannot tell.
#[derive(Clone, Debug, PartialEq)]
enum Folded {
    Text(Text),
    Number(f64),
    Flag(bool),
    Nullish,
    Object,
    Any,
}

impl Folded {
    fn truthy(&self) -> Option<bool> {
        Some(match self {
            Folded::Text(text) => !text.is_empty(),
            Folded::Number(value) => *value != 0.0 && !value.is_nan(),
            Folded::Flag(value) => *value,
            Folded::Nullish => false,
            Folded::Object => true,
            Folded::Any => return None,
        })
    }

    /// Its text in a template or a concatenation: `None` where the evaluation gives up.
    fn text(self) -> Option<Folded> {
        match self {
            Folded::Text(_) | Folded::Any => Some(self),
            Folded::Number(value) => Some(Folded::Text(Text::of(&format_number(value)))),
            Folded::Flag(_) | Folded::Nullish | Folded::Object => None,
        }
    }

    /// One of two branches, either of which may be taken.
    fn either(first: Option<Folded>, second: Option<Folded>) -> Option<Folded> {
        match (first, second) {
            (None, None) => None,
            (Some(first), Some(second)) if first == second => Some(first),
            _ => Some(Folded::Any),
        }
    }
}

/// The nodes one attribute's evaluation may visit, bindings' initializers included: past it,
/// the value is [`Folded::Any`].
const FOLD_BUDGET: u32 = 64;

struct Scan<'s, 'a> {
    /// R4b: the keys (by [`TypedKey::site`]) the type layer tells.
    told: &'s FxHashSet<Span>,
    /// R4b: the walk collects the keys it cannot tell ([`Intrinsics::find_keys`]).
    asking: bool,
    candidates: Vec<Candidate>,
    /// R4b: each binding a call takes as an argument or calls a method on (directly or as a
    /// static member chain's root), where a user type guard may narrow it: one method's name,
    /// or anything else ([`Guarded`], constant size however many calls).
    guarded: FxHashMap<SymbolId, Guarded>,
    /// RW1: the bindings written through by a told key: each a fresh literal, else
    /// [`Scan::told_write`].
    told_receivers: Vec<SymbolId>,
    scoping: &'s Scoping,
    /// The file may be a classic script, whose `this` may be the global object.
    script: bool,
    found: Intrinsics,
    /// The prototypes, `Object`s and `Reflect`s read through `.name`, by span.
    consumed: FxHashSet<Span>,
    /// The `const`s initialized with an object (`false`) or array (`true`) literal.
    fresh: FxHashMap<SymbolId, bool>,
    /// The bindings written through by a key the module does not spell: each must be fresh.
    receivers: Vec<SymbolId>,
    /// The callees of calls (their inner expression), by span: called directly.
    callees: FxHashSet<Span>,
    /// The callees of `new` (their inner expression), by span.
    constructed: FxHashSet<Span>,
    /// The objects of members (their inner expression) and the members written, by span: a
    /// `location` there is not held as a value.
    places: FxHashSet<Span>,
    /// The bindings a timer is given: each must be one of `functions`, never written.
    code: Vec<SymbolId>,
    /// The function declarations with a body, and the `const`s initialized with a function or
    /// an arrow.
    functions: FxHashSet<SymbolId>,
    /// The first walk's declarators ([`Declarators`]).
    declarators: FxHashMap<SymbolId, (VariableDeclarationKind, Option<&'a Expression<'a>>)>,
    /// The bindings a computed key reads, each to be proven [harmless](harmless_bindings).
    keyed: Vec<SymbolId>,
    /// The members written, updated or deleted, by span: not read by a computed key, unless a
    /// logical assignment's (`(document[k] ||= 0)` is the value read when it is truthy).
    targets: FxHashSet<Span>,
    /// The members a logical assignment targets, by span.
    logical: FxHashSet<Span>,
    /// A computed key is a symbol ([`Scan::computed_key`]): `Symbol` must be intact.
    symbol_keyed: bool,
    /// The first two plain parameters of an arrow passed straight to `new Promise`: the
    /// resolving functions, whatever the executor does.
    resolvers: FxHashSet<SymbolId>,
    /// The global `Promise` may be written: assigned, a member named so written on any
    /// receiver (an alias of the global object), or a key the module does not spell written.
    /// `new Promise` may then call its executor with anything.
    promise_written: bool,
    /// The bindings given to `setAttribute` as an `on…` attribute's value: each must be one of
    /// `functions`, whose string is its own source.
    stringified: Vec<SymbolId>,
    /// A member named `toString` or `valueOf` written, or a key the module does not spell: a
    /// function's string may be anything.
    stringifier_written: bool,
    /// A member named `toJSON` written ([`Intrinsics::conversions_written`] only: a function's
    /// string does not read it).
    json_written: bool,
    /// The bindings some reference writes (one pass over the references).
    written: FxHashSet<SymbolId>,
    /// Each binding's fold, once ([`Scan::fold_binding`]).
    folds: RefCell<FxHashMap<(SymbolId, bool), Option<Folded>>>,
    /// The fold follows only a `const` or a `let` ([`Scan::url_known`]): a `var` read where its
    /// declarator never ran (`if (DEV) { var on = true; }`) is `undefined`, not its
    /// initializer.
    strict: bool,
    /// The targets (a member's span, or a global's) a direct `=`, `||=`, `&&=` or `??=` gives a
    /// string the module spells: any other write of a navigating name may be a URL.
    spelled_targets: FxHashSet<Span>,
    /// The module specifier being visited (an import's or export's source): a path, not code.
    specifier: Option<Span>,
    /// The expressions whose string cannot become a key: an operand of `===`, `!==`, `==`, `!=`
    /// or `in`, a `case`'s test, and the key of a member [`Scan::prototype_member`] already
    /// recognizes (`Array["prototype"]`).
    inert: FxHashSet<Span>,
    /// Each concatenation's or template's text, composed after its parts, kept until its own
    /// concatenation takes it ([`Scan::concatenated`]).
    texts: FxHashMap<Span, Text>,
    /// What [`Scan::text_but`] found in each string it scanned, by the string ([`Named`]): a
    /// module repeats its strings (`stroke="currentColor"` on every icon), each scanned once.
    named: FxHashMap<Box<str>, Named>,
    /// What each JSX attribute's name alone says ([`AttributeName`]), by the name: a module
    /// repeats its attributes (`stroke-width` on every path).
    attribute_names: FxHashMap<&'a str, AttributeName>,
    /// The attributes being visited are a native element's ([`inert`]).
    native: bool,
    /// This JSX element has no children. Narrowed while its opening tag is visited to where
    /// a content property can be checked for markup-free text: a [native](Scan::native)
    /// element's whose content is not code (any tag but `script` and `style`, any case), with
    /// no spread and no `children` or `is` attribute. Its `innerHTML` or `textContent` spelled
    /// as markup-free text writes that text and nothing else (#232 part A, #361).
    text_sink: bool,
    /// The attributes being visited may be an element's, written as its attributes or members
    /// ([`navigating`]): a lowercase tag (a custom element's too), a namespaced tag, or a tag
    /// given a `component` attribute (`<Dynamic component="a" href={…}>`).
    element: bool,
    /// The attributes being visited may be a `<script>`'s, whose `text`, `textContent` or
    /// `innerText` is code: an [element](Scan::element)'s, or a component's given any spread
    /// (`<D {...p} text={c} />`, `D` an alias of `Dynamic` and `p.component` maybe `"script"`).
    /// A component's prop otherwise is a key of its props object (M11 review).
    scripted: bool,
    /// The attributes being visited are an SVG `<animate>`'s or `<set>`'s of `href`
    /// ([`Scan::attribute_value`]).
    animated: bool,
    /// The attributes being visited are a native HTML `<img>`'s, with no spread and no `is`:
    /// its `src` loads an image and never runs a `javascript:` URL, in the markup, through
    /// `setAttribute` or through the member (lane B part 14, `solid_equiv`'s
    /// `image_source_url`, Chromium), so a URL it is given is not code.
    image: bool,
    /// The functions (not arrows) being visited, innermost last, by span: whose `this` a
    /// `this` reads.
    owners: Vec<Span>,
    /// The functions (not arrows) whose own `this` is read, by span: in their body or an arrow
    /// of it.
    uses_this: FxHashSet<Span>,
    /// Each function declaration's, and each `const` initialized with a function expression's,
    /// function, by span.
    function_spans: FxHashMap<SymbolId, Span>,
    /// The callbacks given to `setTimeout` or `setInterval` (a global or a member), each a
    /// function written in place (`Ok`, by span) or a binding (`Err`): HTML's timers call it
    /// with the global object as `this` (#341, G1).
    timer_this: Vec<Result<Span, SymbolId>>,
    /// The bindings a patch's computed key reads ([`Scan::patch_key`]), each to be proven
    /// [harmless](harmless_bindings): else the key may name anything.
    patch_keyed: Vec<SymbolId>,
    /// A patch's computed key is a symbol: `Symbol` must be intact.
    patch_symbol: bool,
    /// The members in a write position ([`Declarators::written`]).
    members_written: FxHashSet<Span>,
    /// The global objects (`window`, …) read only for such a member, by span: not reached.
    held_objects: FxHashSet<Span>,
    /// The bindings a member `open` is called on with a URL the module does not tell (R5):
    /// each must be [its own literal's](Scan::own_open), else opaque.
    open_receivers: Vec<SymbolId>,
    /// A member named `open` written on any receiver (`this.open = …` in a literal's method),
    /// or a key the module does not spell ([`Scan::all`]): no literal's `open` is its own.
    open_written: bool,
    /// Each binding's references that are a member's object, read (not in a write position):
    /// `o.x`, `o["x"]`, `o.x()`.
    member_reads: FxHashMap<SymbolId, usize>,
    /// The bindings an `export` declaration declares (`export const o = …`): an importer
    /// holds them, with no reference here.
    exported: FxHashSet<SymbolId>,
    /// The built-ins a read's computed key relies on to name nothing ([`harmless`]'s
    /// [`MATH_USE`], [`NUMBER_USE`]), its bindings' included once proven.
    key_uses: u8,
    /// [`Scan::key_uses`] for a patch's key.
    patch_uses: u8,
    /// The global `Math` may not be the built-in, or one of its members may be replaced: it is
    /// written or deleted, a member named `Math` is written or is a patch's key on any
    /// receiver (`globalThis.Math = …`, `{ Math }`), a member is written on it (`Math.round =
    /// …`, `g.Math.round = …`), it is held other than as a member's object (`const M = Math`,
    /// `Object.assign(Math, …)`, `const { round } = Math`), or a key the module does not spell
    /// is written ([`Scan::all`]).
    math_written: bool,
    /// An `Object.assign` taken for its literal sources' named writes ([`Scan::assign_writes`]):
    /// it relies on `Object.assign` being the built-in, checked once the walk is done.
    assigned: bool,
    /// R3: the expressions whose value is only converted, compared, tested or dropped, by
    /// span (their inner expression's), each with what that relies on ([`QUIET_CONVERTED`]:
    /// a conversion's call, [`QUIET_TESTED`]: an array method's callback test): a computed
    /// read there whose key the module cannot tell hands the value it reads to nothing.
    /// The second is the index in [`Scan::tested_sets`] of the bindings a tested callback's
    /// receiver relies on (`0`: none).
    quiet: FxHashMap<Span, (u8, usize)>,
    /// The bindings each tested callback's receiver ([`Scan::real_array`]) relies on, by
    /// index; the first empty.
    tested_sets: Vec<Vec<SymbolId>>,
    /// What the quiet reads accepted relied on ([`Scan::quiet`]'s bits).
    quiet_uses: u8,
    /// The templates a tag is given (`` tag`${x}` ``): their substitutions are the tag's
    /// arguments, not converted.
    tagged: FxHashSet<Span>,
    /// The bindings R3b takes for real arrays (a filter's receiver): each must be
    /// [one](Scan::real_binding) once the walk is done.
    tested_receivers: Vec<SymbolId>,
    /// The bindings a member read may hand out (R3b): one of [`RETURNS_ARRAY`], one of
    /// [`CALLBACK_METHODS`] whose callback is not [closed](Scan::closed), or a key the module
    /// cannot tell. Another module's code may give the array an own `filter`.
    handed: FxHashSet<SymbolId>,
    /// The callees (by span) of a [`CALLBACK_METHODS`] call whose callback is
    /// [closed](Scan::closed).
    closed: FxHashSet<Span>,
    /// The expressions (by inner span) an expression statement drops.
    dropped_statements: FxHashSet<Span>,
    /// The callees (by span) of a [`RETURNS_ARRAY`] call whose result a statement drops
    /// (`K.sort();`): the array is not handed out.
    dropped: FxHashSet<Span>,
    /// The values written to a [`WINDOW_HANDLERS`] member (#342): a function or arrow in
    /// place (its span), or a binding, checked once the walk knows which functions see their
    /// call ([`Scan::sees_call`], [`Scan::uses_this`]).
    handlers: Vec<Result<Span, SymbolId>>,
    /// The functions and arrows (by span) that read what their caller gives them: a
    /// parameter that is referenced, destructured or a rest, or `arguments`.
    sees_call: FxHashSet<Span>,
    /// The [`WINDOW_HANDLERS`] members (by span) a direct `=` or a logical or compound
    /// assignment writes, whose value [`Scan::handler_value`] checks.
    handler_checked: FxHashSet<Span>,
    /// The members (by span) that are a further static member's object, and whether that
    /// member is `call`, `apply` or `bind` (`x.addEventListener.name` reads the method,
    /// `x.addEventListener.call(…)` calls it with a receiver it is given).
    member_objects: FxHashMap<Span, bool>,
    /// The `EventTarget` methods (by span) given their own object as the receiver
    /// (`el.removeEventListener.bind(el, …)`): the binding, which must never be written.
    self_bound: FxHashMap<Span, SymbolId>,
    /// [`Scan::self_bound`]'s bindings an `EventTarget` method was held for: written, the
    /// receiver may be another value (`null`: the global object).
    bound_receivers: Vec<SymbolId>,
    /// An `EventTarget` method's member read (`x.when._h`): a getter the module installs on
    /// `Function.prototype` or `Object.prototype` may return the method itself.
    target_member_read: bool,
    /// A possible classic script's top-level `var`s named like a global object or a route
    /// to it ([`GLOBAL_ROUTES`]): the global object's own property, not a binding of the
    /// module (#342: `var self; self` is the window; `var window = x` keeps the unforgeable
    /// window).
    script_globals: FxHashSet<SymbolId>,
    /// The declarations (by span) a `for … in/of` head makes: each iteration writes them.
    head_declarations: FxHashSet<Span>,
    /// #314: the bindings of Solid's DOM helpers ([`WEB_HELPERS`]) imported by name, each its
    /// imported name; the namespaces imported from Solid's web module; and how many direct
    /// calls each helper binding has.
    web_helpers: FxHashMap<SymbolId, String>,
    web_namespaces: FxHashSet<SymbolId>,
    web_calls: FxHashMap<SymbolId, usize>,
    /// #348: how many references of each namespace read a member other than a helper held
    /// (`web.render`, `web.spread(…)`, `web.isServer`), are destructured (`const { spread }
    /// = web`), or are inspected by `typeof`. Other uses hold the namespace and its helpers
    /// (`run(web)`, `export { web }`).
    web_namespace_uses: FxHashMap<SymbolId, usize>,
    /// #348: the bindings that may hold a member `open` ([`Declarators::open_held`]).
    open_held: FxHashSet<SymbolId>,
    /// #348: the holders of the global `document`'s `open` ([`Declarators::document_open`]),
    /// the members `open` a holder is given ([`Declarators::open_inits`]) or a tagged
    /// template calls, and how many
    /// references of each holder call it (`o(…)`, `o.call(…)`, `o.apply(…)`) or give it to
    /// an alias, which is followed: any other reference passes it on.
    document_open: FxHashSet<SymbolId>,
    open_inits: FxHashSet<Span>,
    open_uses: FxHashMap<SymbolId, usize>,
    /// #348: the bindings a spread is given, followed to an object literal
    /// ([`Scan::spread_argument`]), and whether the spread is an element's: their literal's
    /// keys are judged as a spread's, and the keys written on them later
    /// ([`Scan::fresh_writes`]) too, which must be told.
    spread_holders: FxHashSet<(SymbolId, bool)>,
    /// #348: the told keys written on each fresh object literal's binding, with the value of a
    /// direct `=` (`None`: any value, as a pattern's or an update's): judged as a spread's keys
    /// where the binding is spread ([`Scan::spread_holders`]).
    fresh_writes: FxHashMap<SymbolId, Vec<(String, Option<&'a Expression<'a>>)>>,
    /// #348: the members (by span) whose `=` [`Scan::fresh_writes`] took.
    fresh_checked: FxHashSet<Span>,
    /// #348: [`Declarators::added`].
    added: FxHashMap<SymbolId, Vec<Added<'a>>>,
    /// #348: the bindings whose pairs `Object.fromEntries` is given, followed once each; a key
    /// the module cannot tell written on one ([`Scan::receivers`]) may add any pair.
    entries_holders: FxHashSet<SymbolId>,
    /// The fresh literals' bindings given a navigation the module does not spell (`const o =
    /// {}; o.href = u`): exempt only while every reference reads or writes a member of the
    /// literal ([`Scan::member_object_refs`]), so it is never spread onto an element (`<a
    /// {...o} />`, `spread(el, o)`: Solid's `assignProp` writes the navigation there),
    /// aliased or handed out.
    fresh_urls: FxHashSet<SymbolId>,
    /// #348: the bindings an import of Node's `vm` gives, and how many of their references
    /// run code the module spells (`vm.runInThisContext("…")`, `new vm.Script("…")`,
    /// `runInThisContext("…")`): any other may run a string it does not, which may install a
    /// DOM global ([`Scan::evaluator_use`]).
    evaluators: FxHashSet<SymbolId>,
    spelled_evaluations: FxHashMap<SymbolId, usize>,
    /// How many references of each binding are a member's object, the member not `valueOf`
    /// (which returns the object itself).
    member_object_refs: FxHashMap<SymbolId, usize>,
    /// R6: each `for … of` loop's variable over an array of strings the module spells, with
    /// those strings and the array's binding (`None`: a literal in place).
    loop_keys: FxHashMap<SymbolId, (Vec<String>, Option<SymbolId>)>,
    /// R6: each binding's references that are a `for … of`'s right side or spread (`[...K]`,
    /// `f(...K)`, `{ ...K }`: its elements read, the array not handed out).
    iterated: FxHashMap<SymbolId, usize>,
    /// R6: each binding's member reads that write no element and hand the array to no
    /// callback ([`KEEPS`], or an element).
    kept_reads: FxHashMap<SymbolId, usize>,
    /// R6: the arrays whose strings a computed key was taken for: each must
    /// [keep them](Scan::kept_array) once the walk is done.
    loop_arrays: Vec<SymbolId>,
    /// R6: a computed key was taken for a loop's strings: [`Builtin::ArrayProto`] (the
    /// array's iterator) must be intact.
    looped: bool,
}

/// [`Scan::quiet`]: a value converted by the global `String`, `Number` or `Boolean`
/// ([`Builtin::Conversions`] intact), or returned by a callback a real array's filtering
/// method tests ([`Builtin::ArrayProto`] intact).
const QUIET_CONVERTED: u8 = 1;
const QUIET_TESTED: u8 = 2;
/// The operand of `typeof` or `!`: no coercion hook can receive its value.
const QUIET_TYPE_OR_BOOL: u8 = 4;
/// An operand that is plainly quiet: a test, a comparison, an operator's conversion, a
/// statement's dropped value.
const QUIET: u8 = 0;

/// The array members that leave its elements as they are and hand the array to no callback
/// (R6): `pop` and `shift` keep only its own elements. Not `sort` nor `reverse`: each returns
/// the array itself (`K.sort().push(s)`), as `fill` and `copyWithin` do ([`RETURNS_ARRAY`]).
const KEEPS: &str = "at concat entries flat includes indexOf join keys lastIndexOf length pop \
    shift slice toLocaleString toReversed toSorted toSpliced toString values with";

/// The array methods whose result holds the receiver's elements (and `concat`'s, `toSpliced`'s
/// and `with`'s arguments' ones): the pairs `Object.fromEntries` may get (#348).
const ENTRIES_KEEP: &str =
    "concat filter flat reverse slice sort toReversed toSorted toSpliced with";

/// The array methods that return the array itself: its holder hands it out (R3b, R6).
const RETURNS_ARRAY: &str = "copyWithin fill reverse sort";

/// The array methods whose callback gets the array as its third argument (`reduce`'s and
/// `reduceRight`'s as their fourth): its holder hands it out unless the callback is an arrow
/// with fewer parameters and no rest (R3b, [`Scan::closed`]).
const CALLBACK_METHODS: &str = "every filter find findIndex findLast findLastIndex flatMap \
    forEach map reduce reduceRight some";

/// The array methods that only test their callback's result (R3b).
const TESTERS: &str = "every filter find findIndex findLast findLastIndex some";

/// Whether a function body reads its own `arguments` (an arrow's in it is its; a nested
/// function's is not) (R3b).
struct ReadsArguments {
    found: bool,
}

impl<'a> Visit<'a> for ReadsArguments {
    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        solid_kernel::work::tick();
        self.found |= identifier.name == "arguments";
    }
    fn visit_function(&mut self, _: &Function<'a>, _: ScopeFlags) {}
}

/// The `return` arguments of a function body, not of a function nested in it (R3b).
/// Each one's inner expression's span.
struct Returns<'r> {
    found: &'r mut Vec<Span>,
}

impl<'a> Visit<'a> for Returns<'_> {
    fn visit_return_statement(&mut self, statement: &ReturnStatement<'a>) {
        solid_kernel::work::tick();
        if let Some(argument) = &statement.argument {
            self.found.push(argument.get_inner_expression().span());
        }
    }
    fn visit_function(&mut self, _: &Function<'a>, _: ScopeFlags) {}
    fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}
    fn visit_class(&mut self, _: &Class<'a>) {}
}

/// A JSX attribute that navigates to its value ([`NAVIGATES`], `xlink:href` too, any case), as
/// `setAttribute` of its name or a write of its member: not a Solid namespace whose value is
/// not the attribute's (`on:`, `oncapture:`, `use:`, `bool:`, `class:`, `style:`).
fn navigating(namespace: Option<&str>, name: &str) -> bool {
    !matches!(
        namespace,
        Some("on" | "oncapture" | "use" | "bool" | "class" | "style")
    ) && NAVIGATES
        .split_ascii_whitespace()
        .any(|navigates| name.eq_ignore_ascii_case(navigates))
}

/// An attribute whose value, on a native element, runs no code and reaches nothing whatever
/// its text (no URL, no handler, no markup, no style, no element's identity: `id` and `name`
/// clobber `window`'s and `document`'s members), any case: its folded value need not be known.
fn inert(name: &str) -> bool {
    ["class", "title", "alt", "placeholder"]
        .iter()
        .any(|inert| name.eq_ignore_ascii_case(inert))
        || name
            .get(..5)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("aria-"))
}

/// The text a concatenation (`+`) or a template with substitutions begins with, as the module
/// spells it: its leftmost string literal, or its first quasi.
fn leading_text<'t>(expression: &'t Expression<'_>) -> Option<&'t str> {
    let mut expression = expression.get_inner_expression();
    loop {
        match expression {
            Expression::BinaryExpression(binary) if binary.operator == BinaryOperator::Addition => {
                expression = binary.left.get_inner_expression();
                if let Expression::StringLiteral(literal) = expression {
                    return literal.value.as_str();
                }
            }
            Expression::TemplateLiteral(template) if !template.expressions.is_empty() => {
                return template.quasis.first()?.value.cooked?.as_str();
            }
            _ => return None,
        }
    }
}

/// Whether every string `expression` may give holds a character that is not an identifier's
/// (`` `data-${k}` ``, `"aria-" + k`): a concatenation (`+`) one of whose operands, through
/// nested concatenations, is a string literal or a template with such a character in its text,
/// or such a template. The result holds that text, so it names no built-in (#333).
fn names_no_identifier(expression: &Expression<'_>) -> bool {
    solid_kernel::work::tick();
    let marked = |text: &str| {
        text.chars()
            .any(|c| !(c.is_ascii_alphanumeric() || c == '_' || c == '$'))
    };
    match expression.get_inner_expression() {
        Expression::StringLiteral(literal) => literal.value.as_str().is_some_and(marked),
        Expression::TemplateLiteral(template) => template.quasis.iter().any(|quasi| {
            quasi
                .value
                .cooked
                .and_then(|cooked| cooked.as_str())
                .is_some_and(marked)
        }),
        Expression::BinaryExpression(binary) if binary.operator == BinaryOperator::Addition => {
            names_no_identifier(&binary.left) || names_no_identifier(&binary.right)
        }
        _ => false,
    }
}

/// The member `expression` is, through parentheses, TypeScript's wrappers and an optional chain
/// (`(Object?.getPrototypeOf)`).
fn unchained_member<'t, 'a>(expression: &'t Expression<'a>) -> Option<&'t MemberExpression<'a>> {
    match expression.get_inner_expression() {
        Expression::ChainExpression(chain) => chain.expression.as_member_expression(),
        expression => expression.as_member_expression(),
    }
}

/// The member a simple assignment target writes, through TypeScript's wrappers.
fn target_member<'t, 'a>(
    target: &'t SimpleAssignmentTarget<'a>,
) -> Option<&'t MemberExpression<'a>> {
    target.as_member_expression().or_else(|| {
        target
            .get_expression()
            .and_then(|expression| expression.get_inner_expression().as_member_expression())
    })
}

impl<'a> Scan<'_, 'a> {
    /// A computed key that is a `const` initialized with a string (`const k = "count"`), as
    /// the name it spells.
    fn spelled_key(&self, key: &Expression<'a>) -> Option<JSStr<'a>> {
        let Expression::Identifier(identifier) = key.get_inner_expression() else {
            return None;
        };
        let &(VariableDeclarationKind::Const, Some(init)) =
            self.declarators.get(&self.symbol(identifier)?)?
        else {
            return None;
        };
        match init.get_inner_expression() {
            Expression::StringLiteral(literal) => Some(literal.value),
            Expression::TemplateLiteral(template) => template.single_quasi(),
            _ => None,
        }
    }

    /// A member's name: static, or a [spelled key](Scan::spelled_key).
    fn member_name(&self, member: &MemberExpression<'a>) -> Option<JSStr<'a>> {
        member.static_property_name().or_else(|| match member {
            MemberExpression::ComputedMemberExpression(computed) => {
                self.spelled_key(&computed.expression)
            }
            _ => None,
        })
    }

    /// A computed key's name where the module spells or folds it to one string (a [spelled
    /// key](Scan::spelled_key), `x["constr" + "uctor"]`, `` x[`set${"Timeout"}`] ``).
    fn told_key(&self, key: &Expression<'a>) -> Option<String> {
        if let Some(name) = self.spelled_key(key) {
            return name.as_str().map(str::to_owned);
        }
        let mut budget = FOLD_BUDGET;
        match self.fold(key.get_inner_expression(), &mut budget) {
            Some(Folded::Text(text)) if text.raw.whole => Some(text.raw.head),
            _ => None,
        }
    }

    /// A member's name: static, or a computed key the module spells or folds to one string
    /// ([`Scan::told_key`]).
    fn told_name(&self, member: &MemberExpression<'a>) -> Option<String> {
        if let Some(name) = member.static_property_name() {
            return name.as_str().map(str::to_owned);
        }
        match member {
            MemberExpression::ComputedMemberExpression(computed) => {
                self.told_key(&computed.expression)
            }
            _ => None,
        }
    }

    /// `expression` is the unresolved global `name`, or a member so named on any receiver
    /// (`g.Promise`, `g?.["Symbol"]`): an alias of the global object's (#341, G3).
    fn names(&self, expression: &Expression<'a>, name: &str) -> bool {
        self.is_global(expression, name)
            || unchained_member(expression).is_some_and(|member| {
                match member.static_property_name() {
                    Some(static_name) => static_name.as_str() == Some(name),
                    // R1: any name a choice of keys may give (`g[c ? "Promise" : "x"]`).
                    None => self.told_names(member).iter().any(|told| told == name),
                }
            })
    }

    /// A property key's name: static, or a [spelled key](Scan::spelled_key).
    fn key_name(&self, key: &PropertyKey<'a>) -> Option<StaticPropertyName<'a>> {
        key.static_name().or_else(|| {
            self.spelled_key(key.as_expression()?)
                .map(StaticPropertyName::from)
        })
    }

    /// What a computed key (a member's, a pattern's) may name (#328): `Some(names)` the names
    /// the module spells (a string, a `const` holding one, a concatenation or a template it
    /// folds to one), none ([harmless](harmless): a number, a boolean, …), or, R1, a choice
    /// among keys so told (`c ? "a" : "b"`, `k || "a"` where `k` is told, `a && "b"`: every
    /// candidate is named); `None` any (`k`, `["default", "View"].join("")`, a call's result,
    /// a parameter, `k || "a"` where `k` is not told).
    fn computed_key(&mut self, key: &Expression<'a>) -> Option<Vec<String>> {
        let mut names = Vec::new();
        self.key_names(key, &mut names).then_some(names)
    }

    /// [`Scan::computed_key`], its names pushed on `names`: whether every value is told.
    fn key_names(&mut self, key: &Expression<'a>, names: &mut Vec<String>) -> bool {
        solid_kernel::work::tick();
        // R6: a loop's variable over strings the module spells is each of them.
        if let Some((strings, array)) = self.loop_strings(key).cloned() {
            names.extend(strings);
            self.loop_arrays.extend(array);
            self.looped = true;
            return true;
        }
        if let Some(name) = self.one_key(key) {
            names.extend(name);
            return true;
        }
        // R1: a choice among told keys. Each operand that may be the value is told: `?:`'s
        // branches (its test is no key), `||`'s and `??`'s both sides (the left is the value
        // when truthy or not nullish), `&&`'s right (its left is the value only when falsy:
        // `""`, `0`, `NaN`, `null`, … name nothing, as [`harmless`] takes it).
        match key.get_inner_expression() {
            Expression::ConditionalExpression(conditional) => {
                self.key_names(&conditional.consequent, names)
                    && self.key_names(&conditional.alternate, names)
            }
            Expression::LogicalExpression(logical) => {
                (logical.operator == LogicalOperator::And && {
                    self.key_uses |= FALSY_USE;
                    true
                } || self.key_names(&logical.left, names))
                    && self.key_names(&logical.right, names)
            }
            _ => false,
        }
    }

    /// One computed key's value as [`Scan::computed_key`] tells it without a choice:
    /// `Some(Some(name))`, `Some(None)` no name, `None` not told.
    fn one_key(&mut self, key: &Expression<'a>) -> Option<Option<String>> {
        if let Some(name) = self.spelled_key(key) {
            return Some(name.as_str().map(str::to_owned));
        }
        let mut budget = FOLD_BUDGET;
        match self.fold(key.get_inner_expression(), &mut budget) {
            Some(Folded::Text(text)) if text.raw.whole => return Some(Some(text.raw.head)),
            Some(Folded::Number(_) | Folded::Flag(_) | Folded::Nullish) => return Some(None),
            _ => {}
        }
        // R4b: a key the type layer tells names nothing a route reads.
        if self.typed(key) {
            return Some(None);
        }
        // A symbol names no string key: `Symbol.iterator` (the well-known ones are not
        // writable), `Symbol("x")`, `Symbol.for("x")`, where `Symbol` is the built-in.
        let symbol = match key.get_inner_expression() {
            // A well-known one only: `Symbol.for` is a function, whose `toString` the module
            // may write (`Symbol.for.toString = () => "constructor"`).
            Expression::StaticMemberExpression(member) => {
                listed(WELL_KNOWN_SYMBOLS, &member.property.name)
                    && self.is_global(&member.object, "Symbol")
            }
            Expression::CallExpression(call) => {
                self.is_global(&call.callee, "Symbol")
                    || call
                        .callee
                        .get_inner_expression()
                        .as_member_expression()
                        .is_some_and(|member| {
                            member
                                .static_property_name()
                                .is_some_and(|name| name == "for")
                                && self.is_global(member.object(), "Symbol")
                        })
            }
            _ => false,
        };
        if symbol {
            self.symbol_keyed = true;
            return Some(None);
        }
        let mut bindings = Vec::new();
        if harmless(key, self.scoping, &mut bindings, &mut self.key_uses) {
            // A binding not proven harmless makes the module opaque once the walk is done.
            if !bindings.is_empty() {
                self.candidate(key);
            }
            self.keyed.extend(bindings);
            return Some(None);
        }
        self.candidate(key);
        None
    }

    /// The names a member may have where its key is a choice (R1, [`Scan::computed_key`]):
    /// its static or told name, else each string a `?:`, `||`, `??` or `&&` over its key may
    /// give that the module spells or folds to. A candidate not told makes the read opaque
    /// ([`Scan::computed_key`]), so the names here need not be complete for one.
    fn told_names(&self, member: &MemberExpression<'a>) -> Vec<String> {
        if let Some(name) = self.told_name(member) {
            return vec![name];
        }
        let mut names = Vec::new();
        if let MemberExpression::ComputedMemberExpression(computed) = member {
            self.candidate_names(&computed.expression, &mut names);
        }
        names
    }

    /// [`Scan::told_names`]' strings of a key, pushed on `names`.
    fn candidate_names(&self, key: &Expression<'a>, names: &mut Vec<String>) {
        solid_kernel::work::tick();
        if let Some((strings, _)) = self.loop_strings(key) {
            names.extend(strings.iter().cloned());
            return;
        }
        if let Some(name) = self.told_key(key) {
            names.push(name);
            return;
        }
        match key.get_inner_expression() {
            Expression::ConditionalExpression(conditional) => {
                self.candidate_names(&conditional.consequent, names);
                self.candidate_names(&conditional.alternate, names);
            }
            Expression::LogicalExpression(logical) => {
                self.candidate_names(&logical.left, names);
                self.candidate_names(&logical.right, names);
            }
            _ => {}
        }
    }

    /// What a JSX attribute's expression folds to in the markup (`solid_plan`'s `fold`): a
    /// string, a number or a boolean, or [`Folded::Any`]; `None` when it is written at runtime.
    fn folds(&self, expression: &Expression<'a>) -> Option<Folded> {
        let mut budget = FOLD_BUDGET;
        self.fold(expression, &mut budget)
            .filter(|folded| !matches!(folded, Folded::Nullish | Folded::Object))
    }

    /// A binding's fold, computed once: its initializer's, unless a reference writes it (never
    /// known) or several declarators initialize it (either). [`Scan::strict`]: not a `var`'s
    /// (nor a `using`'s).
    fn fold_binding(&self, symbol: SymbolId, budget: &mut u32) -> Option<Folded> {
        if let Some(folded) = self.folds.borrow().get(&(symbol, self.strict)) {
            return folded.clone();
        }
        let &(kind, init) = self.declarators.get(&symbol)?;
        if self.written.contains(&symbol)
            || (self.strict
                && !matches!(
                    kind,
                    VariableDeclarationKind::Const | VariableDeclarationKind::Let
                ))
        {
            return None;
        }
        let folded = match init {
            Some(init) => self.fold(init, budget),
            None => Some(Folded::Any),
        };
        self.folds
            .borrow_mut()
            .insert((symbol, self.strict), folded.clone());
        folded
    }

    /// `evaluate_confident`, over-approximated: a binding never written is taken for its
    /// initializer wherever it is read, and TypeScript's wrappers are looked through.
    fn fold(&self, expression: &Expression<'a>, budget: &mut u32) -> Option<Folded> {
        solid_kernel::work::tick();
        if *budget == 0 {
            return Some(Folded::Any);
        }
        *budget -= 1;
        Some(match expression {
            Expression::StringLiteral(literal) => Folded::Text(Text::of(literal.value.as_str()?)),
            Expression::NumericLiteral(literal) => Folded::Number(literal.value),
            Expression::BooleanLiteral(literal) => Folded::Flag(literal.value),
            Expression::NullLiteral(_) => Folded::Nullish,
            Expression::Identifier(identifier) => {
                let symbol = self.symbol(identifier);
                match identifier.name.as_str() {
                    // By name, as the compiler reads them (`NaN` and `Infinity` at any depth;
                    // `undefined` only where it does not resolve: an initializer's binding
                    // table answers a local `undefined`).
                    "undefined" if symbol.is_none() => Folded::Nullish,
                    "NaN" => Folded::Number(f64::NAN),
                    "Infinity" => Folded::Number(f64::INFINITY),
                    _ => return self.fold_binding(symbol?, budget),
                }
            }
            Expression::TemplateLiteral(template) => {
                let (mut text, mut any) = (Text::of(""), false);
                let mut expressions = template.expressions.iter();
                for (index, quasi) in template.quasis.iter().enumerate() {
                    text = text.join(&Text::of(match quasi.value.cooked {
                        Some(cooked) => cooked.as_str()?,
                        None => quasi.value.raw.as_str(),
                    }));
                    if index + 1 < template.quasis.len() {
                        match self.fold(expressions.next()?, budget)?.text()? {
                            Folded::Text(part) => text = text.join(&part),
                            _ => any = true,
                        }
                    }
                }
                if any { Folded::Any } else { Folded::Text(text) }
            }
            Expression::BinaryExpression(binary) => {
                let left = self.fold(&binary.left, budget)?;
                let right = self.fold(&binary.right, budget)?;
                match (binary.operator, left, right) {
                    (operator, Folded::Number(left), Folded::Number(right)) => {
                        Folded::Number(match operator {
                            BinaryOperator::Addition => left + right,
                            BinaryOperator::Subtraction => left - right,
                            BinaryOperator::Multiplication => left * right,
                            BinaryOperator::Division => left / right,
                            _ => return None,
                        })
                    }
                    (BinaryOperator::Addition, left, right) => {
                        match (left.text()?, right.text()?) {
                            (Folded::Text(left), Folded::Text(right)) => {
                                Folded::Text(left.join(&right))
                            }
                            _ => Folded::Any,
                        }
                    }
                    (
                        BinaryOperator::Subtraction
                        | BinaryOperator::Multiplication
                        | BinaryOperator::Division,
                        left,
                        right,
                    ) if left == Folded::Any || right == Folded::Any => Folded::Any,
                    _ => return None,
                }
            }
            Expression::UnaryExpression(unary) => {
                let value = self.fold(&unary.argument, budget)?;
                match unary.operator {
                    UnaryOperator::LogicalNot => value
                        .truthy()
                        .map_or(Folded::Any, |truthy| Folded::Flag(!truthy)),
                    // `+` folds in a binding's initializer (`static_value`).
                    UnaryOperator::UnaryNegation | UnaryOperator::UnaryPlus => match value {
                        Folded::Number(value) if unary.operator == UnaryOperator::UnaryPlus => {
                            Folded::Number(value)
                        }
                        Folded::Number(value) => Folded::Number(-value),
                        Folded::Any => Folded::Any,
                        _ => return None,
                    },
                    UnaryOperator::Void => Folded::Nullish,
                    // A string: which one does not matter here.
                    UnaryOperator::Typeof => Folded::Any,
                    _ => return None,
                }
            }
            Expression::ParenthesizedExpression(_)
            | Expression::TSAsExpression(_)
            | Expression::TSSatisfiesExpression(_)
            | Expression::TSNonNullExpression(_)
            | Expression::TSTypeAssertion(_)
            | Expression::TSInstantiationExpression(_) => {
                return self.fold(expression.get_inner_expression(), budget);
            }
            Expression::ConditionalExpression(conditional) => {
                return match self.fold(&conditional.test, budget)?.truthy() {
                    Some(true) => self.fold(&conditional.consequent, budget),
                    Some(false) => self.fold(&conditional.alternate, budget),
                    None => Folded::either(
                        self.fold(&conditional.consequent, budget),
                        self.fold(&conditional.alternate, budget),
                    ),
                };
            }
            Expression::LogicalExpression(logical) => {
                let left = self.fold(&logical.left, budget)?;
                let right = match logical.operator {
                    LogicalOperator::Or => left.truthy().map(|truthy| !truthy),
                    LogicalOperator::And => left.truthy(),
                    LogicalOperator::Coalesce => match left {
                        Folded::Any => None,
                        ref left => Some(*left == Folded::Nullish),
                    },
                };
                return match right {
                    Some(true) => self.fold(&logical.right, budget),
                    Some(false) => Some(left),
                    None => Folded::either(Some(left), self.fold(&logical.right, budget)),
                };
            }
            // Its members may not fold: taken for one that does.
            Expression::ObjectExpression(_) | Expression::ArrayExpression(_) => Folded::Object,
            _ => return None,
        })
    }

    fn touch(&mut self, group: Builtin) {
        self.found.touched |= group.bit();
    }

    /// RW1: a member written through a key the type layer tells, on anything but a fresh
    /// literal. A number, a boolean, `null` or `undefined` written as a key is seen only by
    /// what reads that key: an array's hole (`Array.prototype[0]`), `({})[0]`
    /// (`Object.prototype`), a DOM collection's index past its end; an inert name
    /// ([`inert_key_name`]) touches nothing, as `o.name = v` does.
    fn told_write(&mut self) {
        self.touch(Builtin::ArrayProto);
        self.touch(Builtin::ObjectProto);
        self.touch(Builtin::Dom);
    }

    /// R4b: `key` is told by the type layer ([`Scan::told`]).
    fn typed(&self, key: &Expression<'_>) -> bool {
        !self.told.is_empty() && self.told.contains(&key.get_inner_expression().span())
    }

    /// R4b: records `key`, a key the walk cannot tell, where the type layer may tell it: an
    /// identifier (asked at its binding's declaration), a static member (at its name), a call
    /// of an identifier or a static member (at the callee's name, of what it returns).
    fn candidate(&mut self, key: &Expression<'a>) {
        if !self.asking {
            return;
        }
        let inner = key.get_inner_expression();
        let site = inner.span();
        let member = |member: &StaticMemberExpression<'_>, scoping: &Scoping| {
            (member.property.span, chain_root(&member.object, scoping))
        };
        let (token, called, shape) = match inner {
            Expression::Identifier(identifier) => {
                let Some(symbol) = self.symbol(identifier) else {
                    return;
                };
                (
                    self.scoping.symbol_span(symbol),
                    false,
                    Shape::Binding(symbol),
                )
            }
            Expression::StaticMemberExpression(static_member) => {
                let (token, root) = member(static_member, self.scoping);
                (token, false, Shape::Member { root, method: None })
            }
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::StaticMemberExpression(static_member) => {
                    let (token, root) = member(static_member, self.scoping);
                    (token, false, Shape::Member { root, method: None })
                }
                _ => return,
            },
            Expression::CallExpression(call) => match call.callee.get_inner_expression() {
                Expression::Identifier(identifier) => {
                    let root = self.symbol(identifier);
                    (identifier.span, true, Shape::Member { root, method: None })
                }
                Expression::StaticMemberExpression(static_member) => {
                    let (token, root) = member(static_member, self.scoping);
                    let method = Some(static_member.property.name.to_string());
                    (token, true, Shape::Member { root, method })
                }
                _ => return,
            },
            _ => return,
        };
        let declared = matches!(shape, Shape::Member { .. });
        self.candidates.push(Candidate {
            site,
            key: TypedKey {
                site,
                token,
                called,
                declared,
            },
            shape,
        });
    }

    fn all(&mut self) {
        self.found.touched = ALL;
        // A key the module does not spell may be `Promise`, on an alias of the global object,
        // or a function's `toString`.
        self.promise_written = true;
        self.stringifier_written = true;
        // Or `open` (R5), or `Math` (R2).
        self.open_written = true;
        self.math_written = true;
        // A key the module does not spell may be `document`, on the global object.
        self.found.installed = u16::MAX;
    }

    /// Code from a string: nothing is intact, the DOM globals included.
    fn opaque(&mut self) {
        self.found.opaque = true;
        self.found.installed = u16::MAX;
    }

    /// The global object reached: no group is intact, but no DOM global is installed by it.
    fn reach(&mut self) {
        self.found.opaque = true;
    }

    /// `name` installed or replaced, if one of [`INSTALLABLE`].
    fn install(&mut self, name: &str) {
        if let Some(bit) = dom_bit(name) {
            self.found.installed |= bit;
        }
    }

    /// The binding `identifier` resolves to; `None` for a global, an ambient binding's too
    /// ([`resolved`]).
    fn symbol(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        resolved(self.scoping, identifier).filter(|symbol| !self.script_globals.contains(symbol))
    }

    /// `expression` is the unresolved global `name`, or a read of that name on the global
    /// object ([`Scan::global_read`]: `window.Promise`, `(globalThis as any)?.["Symbol"]`).
    fn is_global(&self, expression: &Expression<'a>, name: &str) -> bool {
        match expression.get_inner_expression() {
            Expression::Identifier(identifier) => {
                identifier.name == name && self.symbol(identifier).is_none()
            }
            expression => unchained_member(expression)
                .is_some_and(|member| self.global_read(member).as_deref() == Some(name)),
        }
    }

    /// The unresolved global `expression` names: an identifier's, or a global-object read's.
    fn global_name(&self, expression: &Expression<'a>) -> Option<String> {
        match expression.get_inner_expression() {
            Expression::Identifier(identifier) if self.symbol(identifier).is_none() => {
                Some(identifier.name.to_string())
            }
            expression => unchained_member(expression).and_then(|member| self.global_read(member)),
        }
    }

    /// W1: a member read on the unshadowed global object that is the bare global it names
    /// (`window.setTimeout`, `globalThis["fetch"]`, `(window as any)?.innerWidth`), its name.
    /// The object is an unresolved (or ambient) `window`, `self`, `globalThis` or `global`,
    /// through parentheses and TypeScript's wrappers; the member is in no write position
    /// ([`Declarators::written`]); its name is spelled or folded ([`Scan::told_name`]), an
    /// identifier (`window["0"]` and `window["my-frame"]` are child windows no bare name
    /// reaches), and none of the routes ([`GLOBAL_ROUTES`], [`MEMBER_ROUTES`], [`CODE_ROUTES`]),
    /// the listeners nor [`GLOBAL_DENIED`]: the global environment's object record reads that
    /// property for the bare name, and only the receiver differs, which the global object's
    /// own operations take for an `undefined` one (WebIDL), ECMAScript's functions ignore, and
    /// `Object.prototype`'s methods other than the denied return primitives of.
    fn global_read(&self, member: &MemberExpression<'a>) -> Option<String> {
        if matches!(member, MemberExpression::PrivateFieldExpression(_)) {
            return None;
        }
        self.global_object_read(member.object(), member.span(), || self.told_name(member))
    }

    /// [`Scan::global_read`] of the member at `span` on `object`, `name` its told name.
    fn global_object_read(
        &self,
        object: &Expression<'a>,
        span: Span,
        name: impl FnOnce() -> Option<String>,
    ) -> Option<String> {
        let Expression::Identifier(object) = object.get_inner_expression() else {
            return None;
        };
        if !listed(GLOBAL_OBJECTS, &object.name)
            || self.symbol(object).is_some()
            || self.members_written.contains(&span)
        {
            return None;
        }
        let name = name()?;
        let identifier = name
            .chars()
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic() || first == '_' || first == '$')
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$');
        let denied = [
            GLOBAL_ROUTES,
            MEMBER_ROUTES,
            CODE_ROUTES,
            LISTENERS,
            GLOBAL_DENIED,
        ]
        .iter()
        .any(|table| listed(table, &name));
        (identifier && !denied).then_some(name)
    }

    /// A global-object read visited (on `object`, `read` whether it is one): its object is
    /// not reached ([`Scan::held_objects`]).
    fn global_member(&mut self, object: &Expression<'a>, read: bool) {
        if read {
            self.held_objects
                .insert(object.get_inner_expression().span());
        }
    }

    /// A built-in prototype as a value: `G.prototype` (`G` a global), `x.__proto__`,
    /// `Object.getPrototypeOf(x)`, `Reflect.getPrototypeOf(x)`.
    /// An optional chain's too (`Array?.prototype`, `Object.getPrototypeOf?.(x)`, review of
    /// #290, B1).
    fn is_prototype(&self, expression: &Expression<'a>) -> bool {
        let prototype_call = |call: &CallExpression<'a>| {
            unchained_member(&call.callee)
                .and_then(|member| self.member_name(member))
                .is_some_and(|name| name == "getPrototypeOf")
        };
        let prototype_member = |member: &MemberExpression<'a>| {
            self.member_name(member)
                .is_some_and(|name| self.prototype_member(member.object(), name.as_str()))
        };
        match expression.get_inner_expression() {
            Expression::CallExpression(call) => prototype_call(call),
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::CallExpression(call) => prototype_call(call),
                ChainElement::TSNonNullExpression(non_null) => {
                    self.is_prototype(&non_null.expression)
                }
                element => element.as_member_expression().is_some_and(prototype_member),
            },
            expression => expression
                .as_member_expression()
                .is_some_and(prototype_member),
        }
    }

    /// A member `name` of `object` that is a built-in prototype: `__proto__` on any receiver,
    /// `prototype` on a global.
    fn prototype_member(&self, object: &Expression<'a>, name: Option<&str>) -> bool {
        name == Some("__proto__")
            || (name == Some("prototype") && self.global_name(object).is_some())
    }

    /// `object.prototype` is the module's own: `object` is a class or a function the module
    /// declares, never written nor redeclared (`class A {}`, `function F() {}`), or a global
    /// ([`Scan::prototype_member`]: a built-in's, followed).
    fn own_prototype(&self, object: &Expression<'a>) -> bool {
        if self.global_name(object).is_some() {
            return true;
        }
        let Expression::Identifier(identifier) = object.get_inner_expression() else {
            return false;
        };
        let Some(symbol) = self.symbol(identifier) else {
            return true;
        };
        let flags = self.scoping.symbol_flags(symbol);
        (flags.is_class() || flags.is_function())
            && self.scoping.symbol_redeclarations(symbol).is_empty()
            && !self.written.contains(&symbol)
    }

    /// The text of a concatenation (`+`) or a template with substitutions, from its parts'
    /// (visited before it): a string, a number, a template with none, a binding's fold, or a
    /// concatenation's own text taken from [`Scan::texts`]. `None` for anything else, or for
    /// anything but a concatenation.
    fn concatenated(&mut self, expression: &Expression<'a>) -> Option<Text> {
        let mut part = |part: &Expression<'a>| -> Option<Text> {
            let part = part.get_inner_expression();
            if let Some(text) = self.texts.remove(&part.span()) {
                return Some(text);
            }
            let folded = match part {
                Expression::StringLiteral(_)
                | Expression::NumericLiteral(_)
                | Expression::TemplateLiteral(_)
                | Expression::Identifier(_) => {
                    let mut budget = FOLD_BUDGET;
                    self.fold(part, &mut budget)?
                }
                _ => return None,
            };
            match folded.text()? {
                Folded::Text(text) => Some(text),
                _ => None,
            }
        };
        match expression {
            Expression::BinaryExpression(binary) if binary.operator == BinaryOperator::Addition => {
                let (left, right) = (part(&binary.left), part(&binary.right));
                Some(left?.join(&right?))
            }
            Expression::TemplateLiteral(template) if !template.expressions.is_empty() => {
                let parts: Vec<Option<Text>> = template.expressions.iter().map(&mut part).collect();
                let mut parts = parts.into_iter();
                let mut text = Text::of("");
                for (index, quasi) in template.quasis.iter().enumerate() {
                    text = text.join(&Text::of(match quasi.value.cooked {
                        Some(cooked) => cooked.as_str()?,
                        None => quasi.value.raw.as_str(),
                    }));
                    if index + 1 < template.quasis.len() {
                        text = text.join(&parts.next()??);
                    }
                }
                Some(text)
            }
            _ => None,
        }
    }

    /// A string the module spells (`span` its expression's): naming a prototype's key or the
    /// statics ([`REFLECTED`]), it may reach one by reflection (`Reflect.get(Array,
    /// "prototype")`, `x.__lookupGetter__("__proto__")`, `Object.getOwnPropertyDescriptor(A,
    /// "prototype").value`, `Reflect.get(g, ...["Reflect"])`), whose use the walk does not
    /// follow: every group (#290). Not where it cannot become a key ([`Scan::inert`]).
    fn reflected(&mut self, span: Span, text: &str) {
        if listed(REFLECTED, text) && !self.inert.contains(&span) {
            self.all();
        }
    }

    /// Whether writing any key of `target` leaves the built-ins alone: a fresh literal, or a
    /// binding checked once the walk knows the fresh `const`s. An array's own key may shadow
    /// one of `Array.prototype`'s methods (`a[k] = f`, `k` being `"map"`): [`Builtin::ArrayProto`]
    /// is touched.
    fn fresh(&mut self, target: Option<&Expression<'_>>) -> bool {
        match target.map(Expression::get_inner_expression) {
            Some(Expression::ObjectExpression(_)) => true,
            Some(Expression::ArrayExpression(_)) => {
                self.touch(Builtin::ArrayProto);
                true
            }
            Some(Expression::Identifier(identifier)) => match self.symbol(identifier) {
                Some(symbol) => {
                    self.receivers.push(symbol);
                    true
                }
                None => false,
            },
            _ => false,
        }
    }

    /// A target [`Scan::fresh`] leaves alone where a named write may not: an object or array
    /// literal in place, or a `const` initialized with one.
    fn fresh_literal(&self, target: &Expression<'a>) -> bool {
        match target.get_inner_expression() {
            Expression::ObjectExpression(_) | Expression::ArrayExpression(_) => true,
            Expression::Identifier(identifier) => self.symbol(identifier).is_some_and(|symbol| {
                matches!(
                    self.declarators.get(&symbol),
                    Some(&(VariableDeclarationKind::Const, Some(init)))
                        if matches!(
                            init.get_inner_expression(),
                            Expression::ObjectExpression(_) | Expression::ArrayExpression(_)
                        )
                )
            }),
            _ => false,
        }
    }

    /// A1: `Object.assign(t, L1, …, Ln)` whose every source is an object literal written in
    /// place, each property a plain one (no spread, method, getter or setter) whose key the
    /// module spells ([`Scan::key_name`]) and is neither `__proto__` (an own `__proto__` key
    /// is set through `Object.prototype`'s setter: `t`'s prototype) nor `prototype` (it may
    /// repoint a function's, which [`Scan::own_prototype`] would then follow): the writes
    /// `t.k = v`, in order, each judged as route 3 judges a member written by its name, on
    /// any receiver ([`Scan::write`], [`Scan::named`]; a window-reflecting handler's value, a
    /// navigation's). Whether it applies: otherwise the call is route 5's. Relies on
    /// `Object.assign` being the built-in ([`Scan::assigned`]).
    fn assign_writes(&mut self, call: &CallExpression<'a>, target: &Expression<'a>) -> bool {
        if call.arguments.len() < 2 {
            return false;
        }
        let mut writes = Vec::new();
        for source in call.arguments.iter().skip(1) {
            let Some(Expression::ObjectExpression(object)) =
                source.as_expression().map(Expression::get_inner_expression)
            else {
                return false;
            };
            for property in &object.properties {
                solid_kernel::work::tick();
                let ObjectPropertyKind::ObjectProperty(property) = property else {
                    return false;
                };
                let Some(name) = self.key_name(&property.key) else {
                    return false;
                };
                if name == "__proto__" || name == "prototype" {
                    return false;
                }
                writes.push((property.key.span(), name, &property.value));
            }
        }
        self.assigned = true;
        if self.is_prototype(target) {
            self.all();
        }
        if self.names(target, "Promise") {
            self.touch(Builtin::Timer);
        }
        if self.names(target, "Symbol") {
            self.touch(Builtin::Symbol);
        }
        self.math_written |= self.names(target, "Math");
        for (span, name, value) in writes {
            // A name with a lone surrogate names no built-in.
            let Some(name) = name.as_str() else {
                continue;
            };
            self.write_named(name);
            self.named(span, target, name);
            if listed(WINDOW_HANDLERS, name) {
                self.handler_value(value);
            }
            if url_written(name)
                && Self::spelled_text(value).is_none_or(|text| code_protocol(name, text))
            {
                self.opaque();
            }
        }
        true
    }

    /// `Object.assign`'s literal sources where A1 does not apply ([`Scan::assign_writes`]): a
    /// key that writes code (`innerHTML`, `textContent`, …), a navigation or a `protocol` is
    /// code unless its value is a plain property's string the module spells (not `protocol`'s
    /// `…script`); a getter's or a setter's value is not told (#348).
    fn assign_sources_code(&mut self, call: &CallExpression<'a>) {
        for source in call.arguments.iter().skip(1) {
            let Some(Expression::ObjectExpression(object)) =
                source.as_expression().map(Expression::get_inner_expression)
            else {
                continue;
            };
            for property in &object.properties {
                solid_kernel::work::tick();
                let (key, value) = match property {
                    ObjectPropertyKind::ObjectProperty(property) => {
                        (&property.key, Some(&property.value))
                    }
                    ObjectPropertyKind::MethodProperty(method) => (&method.key, None),
                    ObjectPropertyKind::SpreadProperty(_) => continue,
                };
                let Some(name) = self.key_name(key) else {
                    continue;
                };
                let Some(name) = name.as_str() else {
                    continue;
                };
                let spelled = value
                    .and_then(Self::spelled_text)
                    .is_some_and(|text| !code_protocol(name, text));
                if listed(CODE_MEMBERS, name)
                    || listed(CODE_WRITES, name)
                    || (url_written(name) && !spelled)
                {
                    self.opaque();
                }
                if listed(WINDOW_HANDLERS, name) {
                    match value {
                        Some(value) => self.handler_value(value),
                        None => self.reach(),
                    }
                }
            }
        }
    }

    /// An object or array literal written in place with no spread: its own values are the
    /// module's expressions, each walked.
    fn literal(&self, expression: &Expression<'a>) -> bool {
        match expression.get_inner_expression() {
            Expression::ObjectExpression(object) => object
                .properties
                .iter()
                .all(|property| matches!(property, ObjectPropertyKind::ObjectProperty(_))),
            Expression::ArrayExpression(array) => array
                .elements
                .iter()
                .all(|element| !matches!(element, ArrayExpressionElement::SpreadElement(_))),
            _ => false,
        }
    }

    /// A member written, updated or deleted (`delete`; routes 3, 5, 6 and code writes).
    fn write(&mut self, member: &MemberExpression<'a>, delete: bool) {
        // A number key names no built-in (through TypeScript's runtime-free wrappers too:
        // `o[0 as const] = v`, review 3 of lane B, F2).
        if let MemberExpression::ComputedMemberExpression(computed) = member
            && matches!(
                computed.expression.get_inner_expression(),
                Expression::NumericLiteral(_)
            )
        {
            return;
        }
        if self.is_prototype(member.object()) {
            self.all();
        }
        // A member of `Promise` or `Symbol` written (`Promise.resolve = …`), on any receiver
        // (`g.Promise.resolve = …`, `g` an alias of the global object: #341, G3).
        if self.names(member.object(), "Promise") {
            self.touch(Builtin::Timer);
        }
        if self.names(member.object(), "Symbol") {
            self.touch(Builtin::Symbol);
        }
        // `Math.round = …`, `g.Math.round = …` (R2).
        self.math_written |= self.names(member.object(), "Math");
        match self.member_name(member).map(JSStr::as_str) {
            Some(Some(name)) => self.write_named(name),
            // A name with a lone surrogate names no built-in.
            Some(None) => {}
            None => {
                let MemberExpression::ComputedMemberExpression(computed) = member else {
                    return;
                };
                // A key the module folds to is its name (`o["set" + "Timeout"] = f`).
                if let Some(name) = self.told_key(&computed.expression) {
                    self.write_named(&name);
                } else if self.typed(&computed.expression) {
                    // RW1: a key the type layer tells. A fresh literal's patch through it names
                    // nothing ([`Scan::patch_key`]).
                    match member.object().get_inner_expression() {
                        Expression::ObjectExpression(_) => {}
                        Expression::ArrayExpression(_) => self.touch(Builtin::ArrayProto),
                        Expression::Identifier(identifier) => match self.symbol(identifier) {
                            Some(symbol) => self.told_receivers.push(symbol),
                            None => self.told_write(),
                        },
                        _ => self.told_write(),
                    }
                } else if !{
                    self.candidate(&computed.expression);
                    self.fresh(Some(member.object()))
                } {
                    self.all();
                } else if !delete {
                    // A fresh literal written by a key the module cannot tell is a patch
                    // (`const o = {}; o[k] = f`, as `{ [k]: f }` is: #333); a key deleted
                    // puts nothing.
                    self.patch(Some(&computed.expression));
                }
            }
        }
    }

    /// A member written by its name, on any receiver (route 3).
    fn write_named(&mut self, name: &str) {
        for group in Builtin::ALL {
            if group.member(name) {
                self.touch(group);
            }
        }
        self.install(name);
        // On any receiver: an alias of the global object (`import g from "global"`).
        self.promise_written |= name == "Promise";
        self.stringifier_written |= name == "toString" || name == "valueOf";
        self.json_written |= name == "toJSON";
        self.open_written |= name == "open";
        self.math_written |= name == "Math";
        if name == "__proto__" {
            self.all();
        }
        if listed(CODE_WRITES, name) {
            self.opaque();
        }
    }

    /// A member mentioned, read or written (routes 6, 7 and the opaque members).
    fn mention(&mut self, name: &str) {
        // A name in none of the tables is looked up in none ([`MENTIONED`]).
        if among(&MENTIONED, name) {
            if listed(CODE_ROUTES, name) || listed(CODE_MEMBERS, name) {
                self.opaque();
            } else if listed(MEMBER_ROUTES, name) {
                self.reach();
            }
            if listed(CANCELLERS, name) {
                self.touch(Builtin::Timer);
            }
        }
        if name.ends_with("Observer") || name == "customElements" {
            self.touch(Builtin::Dom);
        }
    }

    /// A string anywhere: code, or a timer's, listener's or observer's name.
    fn text(&mut self, text: &str) {
        self.text_but(text, 0);
    }

    /// [`Scan::text`], the names of `but` ignored.
    fn text_but(&mut self, text: &str, but: u8) {
        // A string with no word in it (an SVG path's `d="M40 128h176"`, a number) names
        // nothing: no scan ([`wordless`]).
        if let Some(named) = self.named_in(text) {
            self.text_named(named, but);
        }
    }

    /// What [`Scan::text_but`] finds in `text`, scanned once per string ([`Scan::named`]);
    /// `None` for a [wordless] string, which names nothing.
    fn named_in(&mut self, text: &str) -> Option<Named> {
        if wordless(text) {
            return None;
        }
        Some(match self.named.get(text) {
            Some(&named) => named,
            None => {
                let named = Named::of(text);
                self.named.insert(text.into(), named);
                named
            }
        })
    }

    /// [`Scan::text_but`] of a string [`Scan::named_in`] found `named` in.
    fn text_named(&mut self, named: Named, but: u8) {
        self.found_in(named.found & !but, named.runs_code);
        for (index, name) in INSTALLABLE.iter().enumerate() {
            if named.installable & (1 << index) != 0 {
                self.install(name);
            }
        }
    }

    /// What a string [summarized](Text) is: code, or a timer's, listener's, observer's or
    /// prototype's name.
    fn summary(&mut self, text: &Text) {
        self.found_in(text.found, text.runs_code());
    }

    /// [`Scan::summary`] of a string whose [`Text::found`] is `found` and which runs code or
    /// not.
    fn found_in(&mut self, found: u8, runs_code: bool) {
        if runs_code {
            self.opaque();
        }
        if found & TIMER_NAME != 0 {
            self.touch(Builtin::Timer);
        }
        if found & LISTENER_NAME != 0 {
            self.touch(Builtin::Listener);
        }
        if found & OBSERVER_NAME != 0 {
            self.touch(Builtin::Dom);
        }
        if found & PROTOTYPE_NAME != 0 {
            self.touch(Builtin::ObjectProto);
        }
    }

    /// The `index`th argument of `call` as a string the module spells.
    fn spelled<'c>(call: &'c CallExpression<'_>, index: usize) -> Option<&'c str> {
        Self::spelled_text(call.arguments.get(index)?.as_expression()?)
    }

    /// `expression` as a string the module spells: a literal, or a template with no
    /// substitution.
    fn spelled_text<'c>(expression: &'c Expression<'_>) -> Option<&'c str> {
        match expression.get_inner_expression() {
            Expression::StringLiteral(literal) => literal.value.as_str(),
            Expression::TemplateLiteral(template) => template.single_quasi()?.as_str(),
            _ => None,
        }
    }

    /// A timer's first argument: a function, an arrow, or a binding checked once the walk
    /// knows the module's functions; anything else may be a string, run as code. A function's
    /// `this` is the global object ([`Scan::timer_this`]).
    fn callback(&mut self, call: &CallExpression<'_>) {
        let Some(first) = call.arguments.first() else {
            return;
        };
        match first.as_expression().map(Expression::get_inner_expression) {
            Some(Expression::ArrowFunctionExpression(_)) => {}
            Some(Expression::FunctionExpression(function)) => {
                self.timer_this.push(Ok(function.span));
            }
            Some(Expression::Identifier(identifier)) => match self.symbol(identifier) {
                Some(symbol) => {
                    self.code.push(symbol);
                    self.timer_this.push(Err(symbol));
                }
                None => self.opaque(),
            },
            _ => self.opaque(),
        }
    }

    /// `location`, or a member named so (`document.location`).
    fn is_location(&self, expression: &Expression<'a>) -> bool {
        let expression = expression.get_inner_expression();
        self.is_global(expression, "location")
            || expression
                .as_member_expression()
                .and_then(|member| self.member_name(member))
                .is_some_and(|name| name == "location")
    }

    /// A JSX attribute's value other than a string. Folded into the markup (the compiler's
    /// static evaluation), its text may be a URL that runs code, and under an `on…` name it is
    /// an inline handler. Written at runtime, an `on…` name that is not Solid's event
    /// (`onerror`, `ONCLICK`) is `setAttribute`'s: given anything but `null`, `undefined` or a
    /// function (whose string is its own source, which only makes the function), a string or a
    /// value whose string is one (a component's element, a fragment).
    fn attribute_value(
        &mut self,
        namespace: Option<&str>,
        name: &str,
        value: &JSXAttributeValue<'a>,
    ) {
        // An inline handler's name is `on` and an event's (`on` alone is a prop).
        let handler = name.len() > 2 && starts_on(name) && namespace != Some("prop");
        let mut written = true;
        if let JSXAttributeValue::ExpressionContainer(container) = value {
            let Some(expression) = container.expression.as_expression() else {
                return;
            };
            match self.folds(expression) {
                Some(Folded::Text(text)) => {
                    self.summary(&text);
                    if handler {
                        self.opaque();
                    }
                }
                // An inert attribute of a native element: whatever its text, escaped into the
                // markup, it is the attribute's value, which runs nothing.
                Some(Folded::Any) if !(self.native && namespace.is_none() && inert(name)) => {
                    self.opaque()
                }
                Some(Folded::Any) => {}
                Some(_) if handler => self.opaque(),
                _ => {}
            }
            // A navigating attribute of an element (`href`, `src`, `action`, `formaction`,
            // `xlink:href`) written at runtime with a value the module does not tell
            // (`<a href={url()}>`, a `let` built by `+=`, an array whose string is its items'):
            // a URL that may run code, as `setAttribute("href", u)` or `a.href = u` (#308).
            if self.element
                && navigating(namespace, name)
                && !(self.image
                    && name.eq_ignore_ascii_case("src")
                    && namespace.is_none_or(|namespace| namespace == "attr"))
            {
                let mut budget = FOLD_BUDGET;
                self.strict = true;
                let known = self.url_known(expression, &mut budget);
                self.strict = false;
                if !known {
                    self.opaque();
                }
            }
            // An SVG `<animate>` or `<set>` of `href` (`attributeName="href"`, `xlink:href`):
            // its `values`, `to`, `from` and `by` become the URL; `values` is a list, so only a
            // value it folds to is told.
            if self.animated
                && !matches!(namespace, Some(namespace) if namespace != "attr")
                && ["values", "to", "from", "by"]
                    .iter()
                    .any(|animated| name.eq_ignore_ascii_case(animated))
            {
                let mut budget = FOLD_BUDGET;
                self.strict = true;
                let folded = self.fold(expression, &mut budget);
                self.strict = false;
                match folded {
                    Some(Folded::Text(text)) => self.summary(&text),
                    Some(Folded::Number(_) | Folded::Flag(_) | Folded::Nullish) => {}
                    _ => self.opaque(),
                }
            }
            if handler && !is_event_name(name) {
                written = self.inline_handler(expression);
            }
        }
        if handler && !is_event_name(name) && written {
            self.opaque();
        }
    }

    /// Whether `value`, given `setAttribute` as an inline handler's (`onerror`), may be a
    /// string (code): anything but `null`, `undefined`, a function written in place, or a
    /// binding proven to hold one (checked once the walk is done: [`Scan::stringified`]).
    fn inline_handler(&mut self, value: &Expression<'a>) -> bool {
        match value.get_inner_expression() {
            Expression::NullLiteral(_)
            | Expression::ArrowFunctionExpression(_)
            | Expression::FunctionExpression(_) => false,
            Expression::UnaryExpression(unary) => unary.operator != UnaryOperator::Void,
            Expression::Identifier(identifier) => match self.symbol(identifier) {
                Some(symbol) => {
                    self.stringified.push(symbol);
                    false
                }
                None => identifier.name != "undefined",
            },
            _ => true,
        }
    }

    /// A JSX spread's object literal (`<img {...{ onerror: s }} />`, #314, #283 item 3), or
    /// the props an imported `spread`/`assign`/`ssrElement` is given: each key Solid's
    /// `assignProp` writes ([`Scan::spread_prop`]). A key the module cannot tell may be
    /// `innerHTML` or an inline handler: opaque, unless every value it may take holds a `-`
    /// and no `:` and does not begin with `on` (`` `data-${k}` ``: an attribute no code reads)
    /// or names nothing (a number, a boolean). A spread inside (`{ ...p }`) is a bare spread's,
    /// left as `<a {...p} />` is (#314: a ruling first).
    fn spread_props(&mut self, object: &ObjectExpression<'a>) {
        for property in &object.properties {
            solid_kernel::work::tick();
            let (key, value) = match property {
                ObjectPropertyKind::ObjectProperty(property) => {
                    (&property.key, Some(&property.value))
                }
                // A method's value is a function (its source an inline handler's, which only
                // makes the function); a getter's or setter's is not the module's to tell.
                ObjectPropertyKind::MethodProperty(method) => (&method.key, None),
                ObjectPropertyKind::SpreadProperty(_) => continue,
            };
            match self.key_name(key) {
                Some(name) => {
                    if let Some(name) = name.as_str() {
                        let method = matches!(property, ObjectPropertyKind::MethodProperty(method)
                            if method.kind == ObjectMethodKind::Method);
                        self.spread_prop(name, value, method);
                    }
                }
                None => {
                    let Some(key) = key.as_expression() else {
                        continue;
                    };
                    let told = matches!(self.folds(key), Some(Folded::Number(_) | Folded::Flag(_)))
                        || leading_text(key).is_some_and(|text| {
                            text.contains('-') && !text.contains(':') && !starts_on(text)
                        });
                    if !told {
                        self.opaque();
                    }
                }
            }
        }
    }

    /// A call or a construction of `callee` given `arguments`: where `callee` is a binding of
    /// Node's `vm` or one's member (`vm.runInThisContext`, `vm.Script`) and the first argument
    /// a string the module spells, a spelled evaluation ([`Scan::evaluators`]).
    fn evaluator_use(&mut self, callee: &Expression<'a>, arguments: &[Argument<'a>]) {
        let binding = match callee.get_inner_expression() {
            Expression::Identifier(identifier) => Some(identifier),
            Expression::StaticMemberExpression(member) => {
                match member.object.get_inner_expression() {
                    Expression::Identifier(identifier) => Some(identifier),
                    _ => None,
                }
            }
            _ => None,
        };
        if let Some(symbol) = binding.and_then(|identifier| self.symbol(identifier))
            && self.evaluators.contains(&symbol)
            && arguments
                .first()
                .and_then(Argument::as_expression)
                .and_then(Self::spelled_text)
                .is_some()
        {
            *self.spelled_evaluations.entry(symbol).or_default() += 1;
        }
    }

    /// #348: a member of a namespace of Solid's web module read: a use unless a helper is held
    /// (`web.spread` not called) or the key is not told ([`Scan::web_namespace_uses`]).
    fn web_namespace_member(&mut self, span: Span, object: &Expression<'a>, name: Option<&str>) {
        if let Expression::Identifier(identifier) = object
            && let Some(symbol) = self.symbol(identifier)
            && self.web_namespaces.contains(&symbol)
            && name.is_some_and(|name| !listed(WEB_HELPERS, name) || self.callees.contains(&span))
        {
            *self.web_namespace_uses.entry(symbol).or_default() += 1;
        }
    }

    /// A reference that is a member's object ([`Scan::member_object_refs`]).
    fn member_object(&mut self, object: &Expression<'a>) {
        if let Expression::Identifier(identifier) = object
            && let Some(symbol) = self.symbol(identifier)
        {
            *self.member_object_refs.entry(symbol).or_default() += 1;
        }
    }

    /// A spread's props (`<a {...props} />`, `spread(el, props)`): an object literal written
    /// in place, or returned by an arrow written in place (`spread(el, () => ({ … }))`: Solid
    /// reads it in an effect), each key judged ([`Scan::spread_props`]).
    fn spread_argument(&mut self, props: &Expression<'a>) {
        let mut props = props.get_inner_expression();
        if let Expression::ArrowFunctionExpression(arrow) = props
            && let Some(body) = arrow.get_expression()
        {
            props = body.get_inner_expression();
        }
        // `const o = { onload: s }; <img {...o} />` (#348): the literal it holds, judged as
        // one written in place, and the keys written on it later ([`Scan::fresh_writes`],
        // [`Scan::receivers`]); a binding not followed is a bare spread's.
        let mut holder = None;
        for _ in 0..4 {
            let Expression::Identifier(identifier) = props else {
                break;
            };
            let Some(symbol) = self.symbol(identifier) else {
                break;
            };
            match self.declarators.get(&symbol) {
                Some(&(
                    VariableDeclarationKind::Const | VariableDeclarationKind::Let,
                    Some(init),
                )) if !self.written.contains(&symbol)
                    && self.scoping.symbol_redeclarations(symbol).is_empty() =>
                {
                    holder = Some(symbol);
                    props = init.get_inner_expression();
                }
                _ => break,
            }
        }
        if let Expression::ObjectExpression(object) = props {
            let element = self.element;
            self.spread_holders
                .extend(holder.map(|holder| (holder, element)));
            self.spread_props(object);
        }
    }

    /// #348: a member of a fresh object literal's binding (a `const`, or a `let` never
    /// written) written (`o.onclick = s`): its key, with the value of a direct `=` (`None`:
    /// any), judged as a spread's where the binding is spread ([`Scan::fresh_writes`]).
    fn fresh_member_written(
        &mut self,
        member: &MemberExpression<'a>,
        value: Option<&'a Expression<'a>>,
    ) {
        let Expression::Identifier(identifier) = member.object().get_inner_expression() else {
            return;
        };
        let Some(symbol) = self.symbol(identifier) else {
            return;
        };
        let fresh_object = match self.declarators.get(&symbol) {
            Some(&(VariableDeclarationKind::Const, Some(init))) => {
                matches!(init.get_inner_expression(), Expression::ObjectExpression(_))
            }
            Some(&(VariableDeclarationKind::Let, Some(init))) => {
                matches!(init.get_inner_expression(), Expression::ObjectExpression(_))
                    && !self.written.contains(&symbol)
                    && self.scoping.symbol_redeclarations(symbol).is_empty()
            }
            _ => false,
        };
        if !fresh_object {
            return;
        }
        // A key the module cannot tell is [`Scan::receivers`]' (route 5's on a fresh literal).
        let Some(name) = self.told_name(member) else {
            return;
        };
        solid_kernel::work::tick();
        self.fresh_writes
            .entry(symbol)
            .or_default()
            .push((name, value));
    }

    /// One key of a spread's props, as Solid 2.0.4's `assignProp` writes it on an element:
    /// `on` and an upper-case letter is a listener (no code); `prop:X` and the child
    /// properties (`innerHTML`, `textContent`, `innerText`) the member; `style`, `class`,
    /// `ref` their own; anything else `setAttribute`'s (an `xlink:` one `setAttributeNS`'s):
    /// an inline handler given a string runs it, a navigation a URL the module does not tell
    /// may run code, `srcdoc` is markup. `value` is `None` for a method, getter or setter
    /// (`method`: a method, whose value is a function).
    fn spread_prop(&mut self, name: &str, value: Option<&Expression<'a>>, method: bool) {
        // A component's spread is its props, judged as its attributes are (`<A innerHTML={s}
        // />`, `<A onerror="go()" />`).
        if !self.element {
            let string = value.is_some_and(|value| Self::spelled_text(value).is_some());
            if listed(CODE_MEMBERS, name)
                || "innerhtml outerhtml srcdoc"
                    .split(' ')
                    .any(|code| name.eq_ignore_ascii_case(code))
                || (starts_on(name) && string)
            {
                self.opaque();
            }
            return;
        }
        if !name.contains(':')
            && name.len() > 2
            && name.starts_with("on")
            && name.as_bytes()[2].is_ascii_uppercase()
        {
            return;
        }
        // `<Dynamic {...{ component: "x-foo" }} />`: a custom element, as `component="x-foo"`.
        if name == "component" {
            if value
                .and_then(Self::spelled_text)
                .is_none_or(|tag| tag.contains('-'))
            {
                self.touch(Builtin::Dom);
            }
            return;
        }
        if listed("style class ref children", name) {
            return;
        }
        let member = name
            .strip_prefix("prop:")
            .or_else(|| listed("innerHTML textContent innerText", name).then_some(name));
        let url_known = |scan: &mut Self, value: Option<&Expression<'a>>| {
            value.is_some_and(|value| {
                let mut budget = FOLD_BUDGET;
                scan.strict = true;
                let known = scan.url_known(value, &mut budget);
                scan.strict = false;
                known
            })
        };
        if let Some(member) = member {
            // `node[member] = value`, as `prop:member={value}` (route 3's).
            self.write_named(member);
            self.mention(member);
            if url_written(member)
                && (!url_known(self, value)
                    || value
                        .and_then(Self::spelled_text)
                        .is_some_and(|text| code_protocol(member, text)))
            {
                self.opaque();
            }
            return;
        }
        let local = name.rsplit(':').next().unwrap_or(name);
        let navigates = NAVIGATES
            .split_ascii_whitespace()
            .any(|navigates| local.eq_ignore_ascii_case(navigates));
        if (starts_on(name) && !method && value.is_none_or(|value| self.inline_handler(value)))
            || name.eq_ignore_ascii_case("srcdoc")
            || (navigates && !url_known(self, value))
        {
            self.opaque();
        }
        if name == "is" || name == "slot" {
            self.touch(Builtin::Dom);
        }
    }

    /// Whether every value `expression` may give a navigating attribute is a URL the module
    /// tells: a string, number, boolean, `null` or `undefined` it folds to (a string's text
    /// summarized: `javascript:` is code), the branch a conditional's folded test takes (either
    /// where it does not fold), the right side of
    /// `&&` (its left is returned only when falsy: no URL), or a concatenation or template
    /// whose leading string rules out a scheme (`` `/user/${id()}` ``, `"https://x/" + p`: a
    /// character other than a scheme's, `:` included, once the URL parser's leading C0
    /// controls and spaces are stripped and its tabs and newlines removed; a `javascript:` it
    /// spells is a string the module spells, code anyway). Anything else, or past `budget`
    /// nodes: not known.
    fn url_known(&mut self, expression: &Expression<'a>, budget: &mut u32) -> bool {
        solid_kernel::work::tick();
        if *budget == 0 {
            return false;
        }
        *budget -= 1;
        let expression = expression.get_inner_expression();
        match expression {
            // The branch the test folds to, as the compiler takes it, else either.
            Expression::ConditionalExpression(conditional) => {
                return match self
                    .fold(&conditional.test, budget)
                    .and_then(|test| test.truthy())
                {
                    Some(true) => self.url_known(&conditional.consequent, budget),
                    Some(false) => self.url_known(&conditional.alternate, budget),
                    None => {
                        self.url_known(&conditional.consequent, budget)
                            && self.url_known(&conditional.alternate, budget)
                    }
                };
            }
            Expression::LogicalExpression(logical) if logical.operator == LogicalOperator::And => {
                return self.url_known(&logical.right, budget);
            }
            _ => {}
        }
        if leading_text(expression).is_some_and(|text| {
            text.trim_start_matches(|c: char| c <= ' ')
                .chars()
                .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
                .any(|c| !(c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')))
        }) {
            return true;
        }
        match self.fold(expression, budget) {
            Some(Folded::Text(text)) => {
                self.summary(&text);
                true
            }
            Some(Folded::Number(_) | Folded::Flag(_) | Folded::Nullish) => true,
            Some(Folded::Object | Folded::Any) | None => false,
        }
    }

    /// A member read by name (`span` the member's, `object` its receiver): a key writer, an
    /// evaluating timer, a call whose arguments are checked ([`SPELLED_CALLS`]) or a navigation
    /// held as a value instead of called.
    fn named(&mut self, span: Span, object: &Expression<'a>, name: &str) {
        // `window.Object` too: the statics reached, as on any receiver (W1 keeps it).
        self.statics_reached(name);
        let called = self.callees.contains(&span);
        // #348: the global `document`'s `open` passed on (`run(document.open, u)`): another
        // function may call it with a URL and three arguments (`window.open`'s), which runs
        // a `javascript:` one. Direct calls, `.call` and `.apply` are judged as calls, and
        // bindings are followed. `typeof` and `!` use the value without passing it on.
        if name == "open"
            && !called
            && self.member_objects.get(&span) != Some(&true)
            && !self.open_inits.contains(&span)
            && !self
                .quiet_of(span)
                .is_some_and(|(uses, _)| uses & QUIET_TYPE_OR_BOOL != 0)
            && self.is_global(object, "document")
        {
            self.reach();
        }
        let statics = self.is_global(object, "Object") || self.is_global(object, "Reflect");
        if !called
            && ((statics && listed(KEY_WRITERS, name))
                || listed(DEFINERS, name)
                || listed(PROTO_READERS, name))
        {
            self.all();
        }
        // A prototype not followed: a binding's (`const A = Array`, an import), a call's
        // (`Object.getOwnPropertyDescriptors(Array).prototype.value`), a member's (#290).
        if name == "prototype" && !self.own_prototype(object) {
            self.all();
        }
        if !called
            && (listed(EVALUATORS, name)
                || listed(SPELLED_CALLS, name)
                || name == "importScripts"
                || ((name == "assign" || name == "replace") && self.is_location(object)))
        {
            self.opaque();
        }
        // A reflective reader or an enumerator held (`const g = Reflect.get`): its key and
        // receiver unseen (#328).
        if !called
            && ((self.is_global(object, "Reflect")
                && listed("apply construct get getOwnPropertyDescriptor", name))
                || (self.is_global(object, "Object")
                    && listed(
                        "entries getOwnPropertyDescriptor getOwnPropertyDescriptors values",
                        name,
                    )))
        {
            self.opaque();
        }
        if name == "location" && self.is_global(object, "document") && !self.places.contains(&span)
        {
            self.opaque();
        }
        // An `EventTarget` method held (`const f = document.addEventListener`, `.call`, an
        // argument, `Reflect.get(el, "addEventListener")`): called unbound, it is the global
        // object's (#342). Not one only tested (`if (el.addEventListener)`, R3), written, read
        // through a member other than `call`, `apply`, `bind` or `valueOf` (`x.when._h(…)`; the
        // method's own `valueOf` returns it), or given its own object, a binding never written,
        // as the receiver (`el.removeEventListener.bind(el, …)`: `el` was dereferenced, so it is
        // no `null`). A member read relies on the prototypes: one the module writes may be a
        // getter returning its receiver (checked once the walk is done).
        if !called
            && listed(TARGET_METHODS, name)
            && self.quiet_of(span).is_none()
            && !self.members_written.contains(&span)
            && !self.targets.contains(&span)
        {
            match (self.member_objects.get(&span), self.self_bound.get(&span)) {
                (Some(false), _) => self.target_member_read = true,
                (_, Some(&symbol)) => self.bound_receivers.push(symbol),
                (_, None) => self.reach(),
            }
        }
        // A final ordinary method on an inline literal wins over its prototype and any
        // earlier properties. Other receivers may expose Node's Module#_compile.
        if name == "_compile"
            && let Expression::ObjectExpression(literal) = object.get_inner_expression()
            && let Some(ObjectPropertyKind::MethodProperty(method)) = literal.properties.last()
            && method.kind == ObjectMethodKind::Method
            && method
                .key
                .static_name()
                .is_some_and(|key| key == "_compile")
        {
            return;
        }
        self.mention(name);
    }

    /// A member or a destructuring key named `Object` or `Reflect` (`globalThis.Object`,
    /// `const { Reflect: R } = window`, `g.Object` on an imported global object): the global
    /// object's own statics, held where route 5 cannot follow their calls (review of #266's
    /// facts, B1).
    fn statics_reached(&mut self, name: &str) {
        if name == "Object" || name == "Reflect" {
            self.all();
        }
    }

    /// An object's or a class field's key (`{ document: … }`, `class { static window = … }`):
    /// a patch an unseen copier (`assign(globalThis, …)`) may put on the global object. A
    /// computed key the module does not spell may name any of them.
    fn key(&mut self, key: &PropertyKey<'a>) {
        match self.key_name(key) {
            Some(name) => {
                if let Some(name) = name.as_str() {
                    self.install(name);
                }
            }
            None if key.as_expression().is_some() => self.found.installed = u16::MAX,
            None => {}
        }
    }

    /// A patch's key named `name` (route 4: `{ setTimeout: … }`, `o.setTimeout = …` on a fresh
    /// `o`): an unseen copier may put it on the global object.
    fn patch_name(&mut self, name: &str) {
        for group in [
            Builtin::Timer,
            Builtin::Listener,
            Builtin::Conversions,
            Builtin::Error,
        ] {
            // The conversions' and the errors' members too (`{ stringify }`,
            // `{ captureStackTrace }`).
            let named = match group {
                Builtin::Conversions | Builtin::Error => group.member(name),
                _ => group.global(name),
            };
            if named {
                self.touch(group);
            }
        }
        self.promise_written |= name == "Promise";
        self.math_written |= name == "Math";
    }

    /// A patch's key given as a call's argument (`Reflect.set(o, k, f)` on a fresh `o`): a
    /// spread or a missing one may be any name.
    fn patch_argument(&mut self, key: Option<&Argument<'a>>) {
        self.patch(key.and_then(Argument::as_expression));
    }

    /// A patch's key the module cannot tell (#333): it may name any of route 4's names.
    fn patch_any(&mut self) {
        for group in [
            Builtin::Timer,
            Builtin::Listener,
            Builtin::Conversions,
            Builtin::Error,
        ] {
            self.touch(group);
        }
        self.promise_written = true;
        self.math_written = true;
    }

    /// What a patch's computed key may name (#333), as [`Scan::computed_key`] tells a read's,
    /// but a key whose binding is not proven [harmless](harmless_bindings) or whose symbol may
    /// not be the built-in's is [`Scan::patch_any`], not opaque: `Some(Some(name))` a name the
    /// module spells or folds to, `Some(None)` none (a number, a boolean, a text with a
    /// character no name has: `` `data-${k}` ``), `None` any.
    fn patch_key(&mut self, key: &Expression<'a>) -> Option<Option<String>> {
        if let Some(name) = self.told_key(key) {
            return Some(Some(name));
        }
        // R4b: a key the type layer tells patches no route's name.
        if self.typed(key) {
            return Some(None);
        }
        let mut budget = FOLD_BUDGET;
        if let Some(Folded::Number(_) | Folded::Flag(_) | Folded::Nullish) =
            self.fold(key.get_inner_expression(), &mut budget)
        {
            return Some(None);
        }
        if names_no_identifier(key) {
            return Some(None);
        }
        let symbol = match key.get_inner_expression() {
            Expression::StaticMemberExpression(member) => {
                listed(WELL_KNOWN_SYMBOLS, &member.property.name)
                    && self.is_global(&member.object, "Symbol")
            }
            Expression::CallExpression(call) => self.is_global(&call.callee, "Symbol"),
            _ => false,
        };
        if symbol {
            self.patch_symbol = true;
            return Some(None);
        }
        let mut bindings = Vec::new();
        if harmless(key, self.scoping, &mut bindings, &mut self.patch_uses) {
            if !bindings.is_empty() {
                self.candidate(key);
            }
            self.patch_keyed.extend(bindings);
            return Some(None);
        }
        self.candidate(key);
        None
    }

    /// A patch's computed key (`None`: none given): each name it may be ([`Scan::patch_key`],
    /// or R1's choice among such keys: `{ [c ? "a" : "b"]: f }`), or any.
    fn patch(&mut self, key: Option<&Expression<'a>>) {
        if !key.is_some_and(|key| self.patch_names(key)) {
            self.patch_any();
        }
    }

    /// [`Scan::patch`]: each name `key` may be is patched; whether every value is told.
    fn patch_names(&mut self, key: &Expression<'a>) -> bool {
        solid_kernel::work::tick();
        // R6: a loop's variable over strings the module spells.
        if let Some((strings, array)) = self.loop_strings(key).cloned() {
            for name in &strings {
                self.patch_name(name);
            }
            self.loop_arrays.extend(array);
            self.looped = true;
            return true;
        }
        match self.patch_key(key) {
            Some(Some(name)) => {
                self.patch_name(&name);
                return true;
            }
            Some(None) => return true,
            None => {}
        }
        match key.get_inner_expression() {
            Expression::ConditionalExpression(conditional) => {
                self.patch_names(&conditional.consequent)
                    && self.patch_names(&conditional.alternate)
            }
            Expression::LogicalExpression(logical) => {
                (logical.operator == LogicalOperator::And && {
                    self.patch_uses |= FALSY_USE;
                    true
                } || self.patch_names(&logical.left))
                    && self.patch_names(&logical.right)
            }
            _ => false,
        }
    }

    /// R6: `key` is a `for … of` loop's variable, never written nor redeclared, over an array
    /// of strings the module spells: those strings, and the array's binding.
    fn loop_strings(&self, key: &Expression<'a>) -> Option<&(Vec<String>, Option<SymbolId>)> {
        let Expression::Identifier(identifier) = key.get_inner_expression() else {
            return None;
        };
        let symbol = self.symbol(identifier)?;
        if self.written.contains(&symbol) || !self.scoping.symbol_redeclarations(symbol).is_empty()
        {
            return None;
        }
        self.loop_keys.get(&symbol)
    }

    /// R6: the strings of an array literal whose every element is a string the module spells
    /// (a literal, a template with no substitution) or a number (no name).
    fn spelled_strings(expression: &Expression<'_>) -> Option<Vec<String>> {
        let Expression::ArrayExpression(array) = expression.get_inner_expression() else {
            return None;
        };
        let mut strings = Vec::new();
        for element in &array.elements {
            solid_kernel::work::tick();
            match element
                .as_expression()
                .map(Expression::get_inner_expression)
            {
                Some(Expression::StringLiteral(literal)) => {
                    strings.push(literal.value.as_str()?.to_owned());
                }
                Some(Expression::TemplateLiteral(template)) => {
                    strings.push(template.single_quasi()?.as_str()?.to_owned());
                }
                Some(Expression::NumericLiteral(_)) => {}
                _ => return None,
            }
        }
        Some(strings)
    }

    /// R6: `symbol`, a `const` array of [spelled strings](Scan::spelled_strings), still holds
    /// only them: never written, redeclared or exported, every reference a `for … of`'s right
    /// side, spread, or a member read that writes no element and hands it to no callback
    /// ([`KEEPS`]): it never escapes.
    fn kept_array(&self, symbol: SymbolId) -> bool {
        let references = self
            .scoping
            .get_resolved_references(symbol)
            .inspect(|_| solid_kernel::work::tick())
            .count();
        self.scoping.symbol_redeclarations(symbol).is_empty()
            && !self.written.contains(&symbol)
            && !self.exported.contains(&symbol)
            && self.iterated.get(&symbol).copied().unwrap_or(0)
                + self.kept_reads.get(&symbol).copied().unwrap_or(0)
                == references
    }

    /// R3: `expression`'s value is only converted, compared, tested or dropped there, relying
    /// on `uses` ([`Scan::quiet`]).
    fn quiet(&mut self, expression: &Expression<'a>, uses: (u8, usize)) {
        self.quiet_span(expression.get_inner_expression().span(), uses);
    }

    /// [`Scan::quiet`] by span: the reliances of every way it is reached (a value both a
    /// filter's result and converted relies on both).
    fn quiet_span(&mut self, span: Span, uses: (u8, usize)) {
        let entry = self.quiet.entry(span).or_insert(uses);
        entry.0 |= uses.0;
        if entry.1 != uses.1 && uses.1 != 0 {
            if entry.1 == 0 {
                entry.1 = uses.1;
            } else {
                let mut joined = self.tested_sets[entry.1].clone();
                joined.extend_from_slice(&self.tested_sets[uses.1]);
                self.tested_sets.push(joined);
                entry.1 = self.tested_sets.len() - 1;
            }
        }
    }

    /// [`Scan::quiet`]'s reliances for the expression at `span`, if it is quiet.
    fn quiet_of(&self, span: Span) -> Option<(u8, usize)> {
        self.quiet.get(&span).copied()
    }

    /// Whether a computed key is told with no premise left to check: a string the module
    /// spells or folds to, a number, a boolean or a nullish it folds to (not a binding's
    /// [harmlessness](harmless_bindings), proven later). A quiet read whose key is not so
    /// told relies on what its quietness does (R3).
    fn plainly_told(&self, key: &Expression<'a>) -> bool {
        if self.spelled_key(key).is_some() {
            return true;
        }
        let mut budget = FOLD_BUDGET;
        match self.fold(key.get_inner_expression(), &mut budget) {
            Some(Folded::Text(text)) => text.raw.whole,
            Some(Folded::Number(_) | Folded::Flag(_) | Folded::Nullish) => true,
            _ => false,
        }
    }

    /// R3b: `expression` is an array the module makes, whose filtering methods are
    /// [`Builtin::ArrayProto`]'s (checked once the walk is done): an array literal,
    /// `Array.from(…)` or `Array.of(…)` of the global `Array`, a real array's `map(…)` or
    /// `filter(…)` (`ArraySpeciesCreate` of an array the module makes: `Array[Symbol.species]`
    /// written is route 5's), or a binding [taken for one](Scan::real_binding), pushed on
    /// `bindings`.
    fn real_array(
        &self,
        expression: &Expression<'a>,
        bindings: &mut Vec<SymbolId>,
        depth: u32,
    ) -> bool {
        solid_kernel::work::tick();
        if depth == 0 {
            return false;
        }
        match expression.get_inner_expression() {
            Expression::ArrayExpression(_) => true,
            Expression::CallExpression(call) => {
                let Expression::StaticMemberExpression(member) = call.callee.get_inner_expression()
                else {
                    return false;
                };
                match member.property.name.as_str() {
                    "from" | "of" => self.is_global(&member.object, "Array"),
                    "map" | "filter" => self.real_array(&member.object, bindings, depth - 1),
                    _ => false,
                }
            }
            Expression::Identifier(identifier) => {
                let Some(symbol) = self.symbol(identifier) else {
                    return false;
                };
                let Some(&(VariableDeclarationKind::Const, Some(init))) =
                    self.declarators.get(&symbol)
                else {
                    return false;
                };
                bindings.push(symbol);
                self.real_array(init, bindings, depth - 1)
            }
            _ => false,
        }
    }

    /// R3b: `symbol`, a `const` whose initializer is a [real array](Scan::real_array), still
    /// holds it with its own members: never written, redeclared or exported, every reference
    /// a member read that hands it out to nothing ([`Scan::handed`]: it never escapes, so no
    /// other code gives it an own `filter`).
    fn real_binding(&self, symbol: SymbolId) -> bool {
        let references = self
            .scoping
            .get_resolved_references(symbol)
            .inspect(|_| solid_kernel::work::tick())
            .count();
        self.scoping.symbol_redeclarations(symbol).is_empty()
            && !self.written.contains(&symbol)
            && !self.exported.contains(&symbol)
            && !self.handed.contains(&symbol)
            && self.member_reads.get(&symbol).copied() == Some(references)
    }

    /// `expression` as the module builds it (#348): through a `const` or a `let` never
    /// written (nor redeclared), its initializer, at most a few bindings deep.
    fn built<'e>(&self, expression: &'e Expression<'a>) -> &'e Expression<'a>
    where
        'a: 'e,
    {
        let mut expression = expression.get_inner_expression();
        for _ in 0..4 {
            let Expression::Identifier(identifier) = expression else {
                break;
            };
            let Some(symbol) = self.symbol(identifier) else {
                break;
            };
            match self.declarators.get(&symbol) {
                Some(&(
                    VariableDeclarationKind::Const | VariableDeclarationKind::Let,
                    Some(init),
                )) if !self.written.contains(&symbol)
                    && self.scoping.symbol_redeclarations(symbol).is_empty() =>
                {
                    expression = init.get_inner_expression();
                }
                _ => break,
            }
        }
        expression
    }

    /// Whether `expression` is an array method's result whose callback the module writes in
    /// place (`ks.map((k) => [k, f])`, `.flatMap`, `Array.from(xs, (x) => …)`): its pairs
    /// are the callback's, whose keys the module may not tell.
    fn callback_built(&self, expression: &Expression<'a>) -> bool {
        let Expression::CallExpression(call) = expression.get_inner_expression() else {
            return false;
        };
        call.callee
            .get_inner_expression()
            .as_member_expression()
            .and_then(MemberExpression::static_property_name)
            .is_some_and(|name| {
                name.as_str()
                    .is_some_and(|name| listed("flatMap from map reduce reduceRight", name))
            })
            && call.arguments.iter().any(|argument| {
                matches!(
                    argument,
                    Argument::ArrowFunctionExpression(_) | Argument::FunctionExpression(_)
                )
            })
    }

    /// The pairs `Object.fromEntries` is given, written in place (an array literal, or the
    /// global `Map` constructed with one): each pair's key is a patch's ([`Scan::patch`]); a
    /// spread key may be any. Pairs the module builds another way (#348) are followed: a
    /// `const` or a `let` never written holding an array literal (`const pairs = [[k, f]]`,
    /// the entries or one pair), with the pairs its `push`, `unshift`, `splice` or a computed
    /// member's `=` add ([`Declarators::added`]); an array literal's spread; an array method
    /// that keeps the receiver's pairs ([`ENTRIES_KEEP`]: `pairs.filter(f)`, `.concat(more)`);
    /// or pairs an array method's callback written in place returns (`ks.map((k) => [k, f])`,
    /// `reduce`: any key, [`Scan::patch_any`]). Entries the module does not build (a
    /// parameter, a call's result, `new FormData(form)`) are an unseen value's, as
    /// `JSON.parse`'s.
    fn entries_patch(&mut self, entries: &Expression<'a>) {
        self.entries_patch_at(entries, 8);
    }

    /// [`Scan::entries_patch`], at most `depth` arrays deep (past it: any key).
    fn entries_patch_at(&mut self, entries: &Expression<'a>, depth: u8) {
        solid_kernel::work::tick();
        let Some(depth) = depth.checked_sub(1) else {
            return self.patch_any();
        };
        self.entries_added(entries, depth);
        let entries = match self.built(entries) {
            Expression::NewExpression(new) if self.is_global(&new.callee, "Map") => {
                if let Some(entries) = new.arguments.first().and_then(Argument::as_expression) {
                    self.entries_patch_at(entries, depth);
                }
                return;
            }
            Expression::ArrayExpression(array) => array,
            entries if self.callback_built(entries) => return self.patch_any(),
            Expression::CallExpression(call) => {
                let Some(member) = call.callee.get_inner_expression().as_member_expression() else {
                    return;
                };
                let Some(name) = member.static_property_name() else {
                    return;
                };
                let Some(name) = name.as_str().filter(|name| listed(ENTRIES_KEEP, name)) else {
                    return;
                };
                self.entries_patch_at(member.object(), depth);
                // What `concat`, `toSpliced` and `with` add.
                let from = match name {
                    "concat" => 0,
                    "toSpliced" => 2,
                    "with" => 1,
                    _ => return,
                };
                for argument in call.arguments.iter().skip(from) {
                    match argument {
                        Argument::SpreadElement(spread) => {
                            self.entries_patch_at(&spread.argument, depth);
                        }
                        argument if name == "concat" => {
                            if let Some(argument) = argument.as_expression() {
                                self.entries_patch_at(argument, depth);
                            }
                        }
                        argument => self.entry(argument.as_expression()),
                    }
                }
                return;
            }
            _ => return,
        };
        for element in &entries.elements {
            solid_kernel::work::tick();
            match element {
                ArrayExpressionElement::SpreadElement(spread) => {
                    self.entries_patch_at(&spread.argument, depth);
                }
                element => self.entry(element.as_expression()),
            }
        }
    }

    /// The pairs added to each binding `entries` follows ([`Declarators::added`]), once each.
    fn entries_added(&mut self, entries: &Expression<'a>, depth: u8) {
        let mut expression = entries.get_inner_expression();
        for _ in 0..4 {
            let Expression::Identifier(identifier) = expression else {
                return;
            };
            let Some(symbol) = self.symbol(identifier) else {
                return;
            };
            if !self.entries_holders.insert(symbol) {
                return;
            }
            for added in self.added.get(&symbol).cloned().unwrap_or_default() {
                solid_kernel::work::tick();
                match added {
                    Added::Call(call, from) => {
                        for argument in call.arguments.iter().skip(from) {
                            match argument {
                                Argument::SpreadElement(spread) => {
                                    self.entries_patch_at(&spread.argument, depth);
                                }
                                argument => self.entry(argument.as_expression()),
                            }
                        }
                    }
                    Added::Element(value) => match value {
                        Some(value) => self.entry(Some(value)),
                        None => self.patch_any(),
                    },
                }
            }
            match self.declarators.get(&symbol) {
                Some(&(
                    VariableDeclarationKind::Const | VariableDeclarationKind::Let,
                    Some(init),
                )) if !self.written.contains(&symbol)
                    && self.scoping.symbol_redeclarations(symbol).is_empty() =>
                {
                    expression = init.get_inner_expression();
                }
                _ => return,
            }
        }
    }

    /// One entry `Object.fromEntries` may get: a pair the module builds (an array literal, or
    /// a binding [`Scan::built`] follows to one) gives its key; a spread key may be any.
    fn entry(&mut self, pair: Option<&Expression<'a>>) {
        let Some(Expression::ArrayExpression(pair)) = pair.map(|pair| self.built(pair)) else {
            return;
        };
        match pair.elements.first() {
            Some(ArrayExpressionElement::SpreadElement(_)) => self.patch_any(),
            Some(key) => {
                if let Some(key) = key.as_expression() {
                    self.patch(Some(key));
                }
            }
            None => {}
        }
    }

    /// `setAttribute`-like `call` whose attribute's name is its `index`th argument and value
    /// the next: an attribute the module does not spell, an `on…` one or `srcdoc` is code; a
    /// navigating one (`href`, `xlink:href`) given a value the module does not spell too
    /// (`createAttribute`'s is set later).
    fn set_attribute(&mut self, call: &CallExpression<'a>, index: usize) {
        let spelled = Self::spelled(call, index);
        let navigates = spelled.is_some_and(|attribute| {
            let local = attribute.rsplit(':').next().unwrap_or(attribute);
            NAVIGATES
                .split_ascii_whitespace()
                .any(|navigates| local.eq_ignore_ascii_case(navigates))
        });
        if spelled.is_none_or(|attribute| {
            starts_on(attribute) || attribute.eq_ignore_ascii_case("srcdoc")
        }) || (navigates && Self::spelled(call, index + 1).is_none())
        {
            self.opaque();
        }
    }

    /// A call of one of Solid's DOM helpers imported from `@solidjs/web` or `solid-js/web`
    /// (#314), by its imported name: each does what the DOM call it wraps does, its node the
    /// first argument. `setAttribute(node, name, value)` and `setAttributeNS(node, ns, name,
    /// value)` as the element's own; `ssrAttribute(name, value)` the markup's attribute;
    /// `setProperty(node, name, value)` and `setStatefulProperty` as `node[name] = value`;
    /// `spread(node, props)`, `assign(node, props)` and `ssrElement(tag, props)` as a JSX
    /// spread of `props` on an element ([`Scan::spread_props`]; props not written in place are
    /// a bare spread's, left as `<a {...p} />` is); `template(html)` parses markup: an
    /// `html` the module does not spell, or one with an inline handler, is code.
    fn web_call(&mut self, call: &CallExpression<'a>, name: &str) {
        let argument = |index: usize| call.arguments.get(index).and_then(Argument::as_expression);
        match name {
            "setAttribute" => self.set_attribute(call, 1),
            "setAttributeNS" => self.set_attribute(call, 2),
            "ssrAttribute" | "ssrElementAttribute" => self.set_attribute(call, 0),
            // `ssr(strings, ...holes)` joins its holes into the markup raw: any hole, or a
            // string the module does not spell, that holds an inline handler, or that ends
            // other than in the data state ([`markup_ends_in_data`]), is code
            // (`ssr("<!DOCTYPE html>")`: markup the module spells).
            "ssr" => {
                let spelled = match argument(0).map(Expression::get_inner_expression) {
                    Some(markup) if let Some(text) = Self::spelled_text(markup) => {
                        self.markup_references(text);
                        !inline_markup_handler(text) && markup_ends_in_data(text)
                    }
                    Some(Expression::ArrayExpression(strings)) => {
                        strings.elements.iter().all(|string| {
                            string
                                .as_expression()
                                .and_then(Self::spelled_text)
                                .is_some_and(|text| {
                                    self.markup_references(text);
                                    !inline_markup_handler(text) && markup_ends_in_data(text)
                                })
                        })
                    }
                    _ => false,
                };
                if !spelled || call.arguments.len() > 1 {
                    self.opaque();
                }
            }
            "setProperty" | "setStatefulProperty" => match argument(1) {
                Some(key) => match self.told_key(key) {
                    Some(member) => {
                        let outer = std::mem::replace(&mut self.element, true);
                        self.spread_prop(&format!("prop:{member}"), argument(2), false);
                        self.element = outer;
                    }
                    None => self.all(),
                },
                None => self.all(),
            },
            "spread" | "assign" | "ssrElement" => {
                // `ssrElement(tag, …)`: a tag the module does not spell may be `script`, whose
                // children are raw.
                if name == "ssrElement" && Self::spelled(call, 0).is_none() {
                    self.opaque();
                }
                if let Some(props) = argument(1) {
                    let outer = std::mem::replace(&mut self.element, true);
                    self.spread_argument(props);
                    self.element = outer;
                }
            }
            "template" => match Self::spelled(call, 0) {
                Some(markup) if !inline_markup_handler(markup) => self.markup_references(markup),
                _ => self.opaque(),
            },
            _ => {}
        }
    }

    /// Markup the module spells, as the HTML parser decodes its character references
    /// ([`decode_markup`], #348): a string anywhere (`java&#x73;cript:` is `javascript:`).
    fn markup_references(&mut self, markup: &str) {
        if markup.contains('&') {
            self.text(&decode_markup(markup));
        }
    }

    /// A member `open` called on `receiver` (`None`: a binding that holds one, called unbound,
    /// #348: `const o = w.open; o(u)` is `w.open(u)`, the global object its receiver).
    /// `document.open(u, "_self", "")` returns a window (HTML's `open(url, name, features)`,
    /// #342), whatever its URL: given three arguments or a spread, its result not dropped.
    /// Given a URL the module does not tell, it navigates there.
    fn open_call(&mut self, call: &CallExpression<'a>, receiver: Option<&Expression<'a>>) {
        if (call.arguments.len() >= 3 || call.arguments.iter().any(Argument::is_spread))
            && !self.dropped_statements.contains(&call.span)
        {
            self.open_window(receiver);
        }
        if let Some(first) = call.arguments.first().and_then(Argument::as_expression) {
            let mut budget = FOLD_BUDGET;
            self.strict = true;
            let known = self.url_known(first, &mut budget);
            self.strict = false;
            if !known {
                self.open_unknown(receiver);
            }
        } else if !call.arguments.is_empty() {
            self.open_unknown(receiver);
        }
    }

    /// Whether `expression` is a binding that may hold a member `open` (#348).
    fn holds_open(&self, expression: &Expression<'a>) -> bool {
        matches!(expression.get_inner_expression(), Expression::Identifier(identifier)
            if self.symbol(identifier).is_some_and(|symbol| self.open_held.contains(&symbol)))
    }

    /// A member `open` on `receiver` that may return a window (#342): reached, unless
    /// `receiver` is a binding whose `open` is its literal's own ([`Scan::own_open`]).
    fn open_window(&mut self, receiver: Option<&Expression<'a>>) {
        match receiver.map(Expression::get_inner_expression) {
            Some(Expression::Identifier(identifier)) if self.symbol(identifier).is_some() => {
                let symbol = self.symbol(identifier).unwrap_or_else(|| unreachable!());
                self.open_receivers.push(symbol);
            }
            _ => self.reach(),
        }
    }

    /// Whether a function's parameters read what its caller gives: one referenced,
    /// destructured, or a rest (an unreferenced plain one reads nothing).
    fn params_see(&self, params: &FormalParameters<'a>) -> bool {
        params.rest.is_some()
            || params
                .items
                .iter()
                .any(|parameter| match &parameter.pattern {
                    BindingPattern::BindingIdentifier(binding) => {
                        binding.symbol_id.get().is_none_or(|symbol| {
                            solid_kernel::work::tick();
                            self.scoping
                                .get_resolved_references(symbol)
                                .next()
                                .is_some()
                        })
                    }
                    _ => true,
                })
    }

    /// A value written to a [`WINDOW_HANDLERS`] member (#342): the window may call it with
    /// itself as `this` and an event whose `currentTarget` it is. Nothing is handed out by a
    /// value that is not a function (the handler is then `null`), an arrow or a function in
    /// place, or a function binding never written nor redeclared, that reads neither its
    /// `this` (an arrow's is its function's), nor a parameter, nor `arguments` (checked once
    /// the walk is done); anything else is taken for one that does.
    fn handler_value(&mut self, value: &Expression<'a>) {
        match value.get_inner_expression() {
            Expression::NullLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::StringLiteral(_)
            | Expression::TemplateLiteral(_)
            // A binary or unary operator's result is a primitive (`"go" + "()"`, `void 0`).
            | Expression::BinaryExpression(_)
            | Expression::UnaryExpression(_) => {}
            Expression::Identifier(identifier) => match self.symbol(identifier) {
                Some(symbol) => self.handlers.push(Err(symbol)),
                None if identifier.name == "undefined" => {}
                None => self.reach(),
            },
            Expression::ArrowFunctionExpression(arrow) => self.handlers.push(Ok(arrow.span)),
            Expression::FunctionExpression(function) => self.handlers.push(Ok(function.span)),
            _ => self.reach(),
        }
    }

    /// An object's key `prop:` and a [`WINDOW_HANDLERS`] name: Solid's spread on an element
    /// writes that member (`assignProp`'s `node[prop.slice(5)] = value`); or a computed key
    /// the module cannot tell that begins with `prop:` and the start of one of those names
    /// (`` `prop:${k}` ``, `"prop:on" + k`: any of them, #348).
    fn window_prop_key(&self, key: &PropertyKey<'a>) -> bool {
        match self.key_name(key) {
            Some(name) => name
                .as_str()
                .and_then(|name| name.strip_prefix("prop:"))
                .is_some_and(|name| listed(WINDOW_HANDLERS, name)),
            None => key
                .as_expression()
                .and_then(leading_text)
                .and_then(|text| text.strip_prefix("prop:"))
                .is_some_and(|rest| {
                    WINDOW_HANDLERS
                        .split_ascii_whitespace()
                        .any(|handler| handler.starts_with(rest))
                }),
        }
    }

    /// Whether `member` may be a [`WINDOW_HANDLERS`] one: its told name, or a choice's.
    fn window_handler(&self, member: &MemberExpression<'a>) -> bool {
        self.told_names(member)
            .iter()
            .any(|name| listed(WINDOW_HANDLERS, name))
    }

    /// A member `open` called on `receiver` with a URL the module does not tell: opaque
    /// (`document.open(url, "_self", "")` is `window.open`), unless `receiver` is a binding
    /// whose `open` is its literal's own ([`Scan::own_open`], decided once the walk is done).
    fn open_unknown(&mut self, receiver: Option<&Expression<'a>>) {
        match receiver.map(Expression::get_inner_expression) {
            Some(Expression::Identifier(identifier)) if self.symbol(identifier).is_some() => {
                let symbol = self.symbol(identifier).unwrap_or_else(|| unreachable!());
                self.open_receivers.push(symbol);
            }
            _ => self.opaque(),
        }
    }

    /// R5: `symbol`'s member `open` is a function the module writes in place: a `const`
    /// initialized with an object literal (no spread, no computed key) whose every `open` is
    /// a method or a function or arrow value (not a getter, not another value), never
    /// written nor redeclared, every reference a member read (it never escapes: no argument,
    /// return, alias, pattern or written member; no function of the literal reads its own
    /// `this`), and no member `open` written on any receiver nor a key the module does not
    /// spell (a method's `this.open = …`).
    fn own_open(&self, symbol: SymbolId) -> bool {
        let Some(&(VariableDeclarationKind::Const, Some(init))) = self.declarators.get(&symbol)
        else {
            return false;
        };
        let Expression::ObjectExpression(object) = init.get_inner_expression() else {
            return false;
        };
        let mut owns = false;
        for property in &object.properties {
            let (key, function) = match property {
                ObjectPropertyKind::ObjectProperty(property) => (
                    &property.key,
                    matches!(
                        property.value.get_inner_expression(),
                        Expression::FunctionExpression(_) | Expression::ArrowFunctionExpression(_)
                    ),
                ),
                ObjectPropertyKind::MethodProperty(method) => {
                    (&method.key, method.kind == ObjectMethodKind::Method)
                }
                ObjectPropertyKind::SpreadProperty(_) => return false,
            };
            // A function of the literal's that reads its own `this` may hand the literal out
            // (`open(u) { h(this); }`): another module's code may give it an own `open`.
            let own_function = match property {
                ObjectPropertyKind::ObjectProperty(property) => {
                    match property.value.get_inner_expression() {
                        Expression::FunctionExpression(function) => Some(function.span),
                        _ => None,
                    }
                }
                ObjectPropertyKind::MethodProperty(method) => Some(method.value.span),
                ObjectPropertyKind::SpreadProperty(_) => None,
            };
            if own_function.is_some_and(|span| self.uses_this.contains(&span)) {
                return false;
            }
            // A computed key the module does not spell may be `open`.
            let Some(name) = key.static_name() else {
                return false;
            };
            if name == "open" {
                if !function {
                    return false;
                }
                owns = true;
            }
        }
        let references = self
            .scoping
            .get_resolved_references(symbol)
            .inspect(|_| solid_kernel::work::tick())
            .count();
        owns && !self.open_written
            && self.scoping.symbol_redeclarations(symbol).is_empty()
            && !self.written.contains(&symbol)
            && !self.exported.contains(&symbol)
            && self.member_reads.get(&symbol).copied() == Some(references)
    }

    /// A member read on `object` (`member` its span): counted for `object`'s binding
    /// ([`Scan::member_reads`]).
    fn member_read(&mut self, object: &Expression<'a>, member: Span, name: Option<&str>) {
        if let Expression::Identifier(identifier) = object
            && let Some(symbol) = self.symbol(identifier)
            && !self.members_written.contains(&member)
        {
            *self.member_reads.entry(symbol).or_default() += 1;
            // R6: a read that writes no element and hands the array to no callback (`map`'s
            // gets it as its third argument): an element (`""`: a key that names nothing), or
            // a member of [`KEEPS`] (a computed one's key may be `push`).
            // `sort` and `reverse` keep its elements; their result dropped, they hand it to
            // nothing.
            let dropped = self.dropped.contains(&member);
            if name.is_some_and(|name| {
                name.is_empty()
                    || listed(KEEPS, name)
                    || (dropped && (name == "sort" || name == "reverse"))
            }) {
                *self.kept_reads.entry(symbol).or_default() += 1;
            }
            // R3b: a read that may hand the array out (its result, a callback's argument).
            if name.is_none_or(|name| {
                (listed(RETURNS_ARRAY, name) && !dropped)
                    || (listed(CALLBACK_METHODS, name) && !self.closed.contains(&member))
            }) {
                self.handed.insert(symbol);
            }
        }
    }

    /// A call's routes by its callee's name `name` ([`Visit::visit_call_expression`]), on
    /// `receiver` when the callee is a member.
    fn call_named(
        &mut self,
        call: &CallExpression<'a>,
        receiver: Option<&Expression<'a>>,
        name: &str,
    ) {
        let statics = receiver.is_some_and(|receiver| {
            self.is_global(receiver, "Object") || self.is_global(receiver, "Reflect")
        });
        let reflect = receiver.is_some_and(|receiver| self.is_global(receiver, "Reflect"));
        let object = receiver.is_some_and(|receiver| self.is_global(receiver, "Object"));
        match Some(name) {
            // A member read by reflection (#328): `Reflect.get(document, "default" + "View")`,
            // `Object.getOwnPropertyDescriptor(w, k)`, by the name its key spells, or any.
            Some(name @ ("get" | "getOwnPropertyDescriptor"))
                if reflect || (object && name == "getOwnPropertyDescriptor") =>
            {
                let target = call.arguments.first().and_then(Argument::as_expression);
                match (
                    target,
                    call.arguments.get(1).and_then(Argument::as_expression),
                ) {
                    (Some(target), Some(key)) if call.arguments.len() <= 3 => {
                        match self.computed_key(key) {
                            Some(names) => names
                                .iter()
                                .for_each(|name| self.named(call.span, target, name)),
                            None => self.opaque(),
                        }
                    }
                    _ => self.opaque(),
                }
            }
            // An enumerator (#328): its result holds the receiver's own values
            // (`Object.values(document)[0]` is `location`), any of them: but a literal's,
            // whose values the module writes.
            // An accessor looked up by name (`el.__lookupSetter__(k).call(el, s)`): a getter
            // reads its name, as `Reflect.get`; a setter writes it: opaque unless it names nothing.
            Some(name @ ("__lookupGetter__" | "__lookupSetter__")) => {
                let key = call.arguments.first().and_then(Argument::as_expression);
                match (receiver, key.and_then(|key| self.computed_key(key))) {
                    (_, Some(names)) if names.is_empty() => {}
                    (Some(receiver), Some(names)) if name == "__lookupGetter__" => {
                        names
                            .iter()
                            .for_each(|key| self.named(call.span, receiver, key));
                    }
                    _ => self.opaque(),
                }
            }
            Some("values" | "entries" | "getOwnPropertyDescriptors") if object => {
                if !call
                    .arguments
                    .first()
                    .and_then(Argument::as_expression)
                    .is_some_and(|target| self.literal(target))
                {
                    self.opaque();
                }
            }
            Some(name) if statics && listed(KEY_WRITERS, name) => {
                let target = call.arguments.first().and_then(Argument::as_expression);
                // A literal source's code key, whatever its value (#348: `Object.assign(el, {
                // get innerHTML() { return s; } })` writes `el.innerHTML`), where A1 does not
                // apply, on anything but a fresh literal. (A1's writes are judged by name.)
                if name == "assign"
                    && object
                    && target.is_some_and(|target| !self.fresh_literal(target))
                {
                    self.assign_sources_code(call);
                }
                if name == "assign"
                    && object
                    && let Some(target) = target
                    && !self.fresh_literal(target)
                    && self.assign_writes(call, target)
                {
                    // A1: each literal source's key written by name.
                } else if !self.fresh(target) {
                    self.all();
                } else if name == "set" || name == "defineProperty" {
                    // A fresh literal given a key: a patch, as `o[k] = f` is (#333).
                    self.patch_argument(call.arguments.get(1));
                }
            }
            Some("__defineGetter__" | "__defineSetter__") => {
                if !self.fresh(receiver) {
                    self.all();
                } else {
                    self.patch_argument(call.arguments.first());
                }
            }
            Some(
                name @ ("setAttribute" | "setAttributeNS" | "createAttribute" | "createAttributeNS"
                | "toggleAttribute"),
            ) => self.set_attribute(call, usize::from(name.ends_with("NS"))),
            Some(name @ ("createElement" | "createElementNS")) => {
                let index = usize::from(name.ends_with("NS"));
                match Self::spelled(call, index) {
                    None => self.opaque(),
                    Some(tag) if tag.contains('-') || call.arguments.len() > index + 1 => {
                        self.touch(Builtin::Dom);
                    }
                    Some(_) => {}
                }
            }
            // `Object.fromEntries([[k, f]])` builds the patch `{ [k]: f }` does (#342): each
            // pair written in place gives its key (an entries argument the module does not
            // write in place is an unseen value's, as `JSON.parse`'s).
            Some("fromEntries") if object => {
                if let Some(entries) = call.arguments.first().and_then(Argument::as_expression) {
                    self.entries_patch(entries);
                }
            }
            // `Object.groupBy(xs, (x) => x.k)` keys its groups by the callback's results
            // (#348): any key, where the module writes the callback in place.
            Some("groupBy")
                if object
                    && matches!(
                        call.arguments.get(1),
                        Some(
                            Argument::ArrowFunctionExpression(_) | Argument::FunctionExpression(_)
                        )
                    ) =>
            {
                self.patch_any();
            }
            Some("setTimeout" | "setInterval") => self.callback(call),
            // `document.open.call(d, u, "_self", "")`, `.apply`, `.bind`,
            // `Reflect.apply(document.open, …)`: the same `open`, its arguments shifted or
            // unseen (#342).
            Some(name @ ("call" | "apply" | "bind"))
                if receiver
                    .map(Expression::get_inner_expression)
                    .and_then(Expression::as_member_expression)
                    .is_some_and(|member| self.told_names(member).iter().any(|n| n == "open"))
                    || receiver.is_some_and(|receiver| self.holds_open(receiver)) =>
            {
                if name != "bind"
                    && let Some(Expression::Identifier(identifier)) =
                        receiver.map(Expression::get_inner_expression)
                    && let Some(symbol) = self.symbol(identifier)
                {
                    *self.open_uses.entry(symbol).or_default() += 1;
                }
                let arguments = &call.arguments;
                let window = name != "call"
                    || arguments.len() >= 4
                    || arguments.iter().any(Argument::is_spread);
                if name == "bind" || (window && !self.dropped_statements.contains(&call.span)) {
                    self.reach();
                }
                let told = name == "call"
                    && !arguments.iter().any(Argument::is_spread)
                    && arguments
                        .get(1)
                        .and_then(Argument::as_expression)
                        .is_none_or(|first| {
                            let mut budget = FOLD_BUDGET;
                            self.strict = true;
                            let known = self.url_known(first, &mut budget);
                            self.strict = false;
                            known
                        });
                if !told {
                    self.opaque();
                }
            }
            Some("apply")
                if reflect
                    && call
                        .arguments
                        .first()
                        .and_then(Argument::as_expression)
                        .is_some_and(|callee| {
                            self.holds_open(callee)
                                || callee
                                    .get_inner_expression()
                                    .as_member_expression()
                                    .is_some_and(|member| {
                                        self.told_names(member).iter().any(|n| n == "open")
                                    })
                        }) =>
            {
                self.opaque();
            }
            // A classic worker's `importScripts(…urls)` runs the code each URL serves (#342):
            // as `import()`'s, each a URL the module spells (another module's code, the
            // premise's), not a `data:`, `blob:` or `javascript:` one.
            Some("importScripts") => {
                if !call.arguments.iter().all(|argument| {
                    argument
                        .as_expression()
                        .and_then(Self::spelled_text)
                        .is_some_and(|url| !code_scheme(url))
                }) {
                    self.opaque();
                }
            }
            // `document.open(url, "_self", "")` is `window.open` (#328): a member `open` given
            // a URL the module does not tell (`xhr.open("GET", u)` is told: its method).
            Some("open") if receiver.is_some() => self.open_call(call, receiver),
            Some("assign" | "replace")
                if receiver.is_some_and(|receiver| self.is_location(receiver))
                    && Self::spelled(call, 0).is_none() =>
            {
                self.opaque();
            }
            // The Navigation API's `navigation.navigate(url)` (#348): a navigation, as
            // `location.assign`'s (Chrome 152 rejects a `javascript:` URL there; other engines
            // unverified, so taken for one that runs).
            Some("navigate")
                if receiver.is_some_and(|receiver| self.names(receiver, "navigation")) =>
            {
                let told = call
                    .arguments
                    .first()
                    .and_then(Argument::as_expression)
                    .is_some_and(|first| {
                        let mut budget = FOLD_BUDGET;
                        self.strict = true;
                        let known = self.url_known(first, &mut budget);
                        self.strict = false;
                        known
                    });
                if !told {
                    self.opaque();
                }
            }
            // `process.getBuiltinModule("vm")` (#348): Node's evaluator, or any module.
            Some("getBuiltinModule")
                if receiver.is_some() && Self::spelled(call, 0).is_none_or(evaluator_module) =>
            {
                self.opaque();
            }
            _ => {}
        }
    }

    /// A key of a destructuring pattern, spelled or computed: a computed one the module
    /// cannot tell may name anything (`const { [k]: w } = document`, #328).
    fn pattern_key(&mut self, key: &PropertyKey<'a>) {
        if let Some(name) = key.static_name() {
            if let Some(name) = name.as_str() {
                self.pattern(name);
            }
            return;
        }
        let Some(key) = key.as_expression() else {
            return;
        };
        match self.computed_key(key) {
            Some(names) => names.iter().for_each(|name| self.pattern(name)),
            None => self.opaque(),
        }
    }

    /// A key of a destructuring pattern: a member read by name, from an unseen value.
    fn pattern(&mut self, name: &str) {
        self.statics_reached(name);
        // A prototype held (`const { prototype: p } = Array`, `const { __proto__: p } = x`), or
        // a reader of one (#290).
        if listed(DEFINERS, name)
            || listed(PROTO_READERS, name)
            || name == "prototype"
            || name == "__proto__"
        {
            self.all();
        }
        if listed(EVALUATORS, name) || listed(SPELLED_CALLS, name) || name == "importScripts" {
            self.opaque();
        }
        // An `EventTarget` method held (`const { addEventListener } = el`, #342).
        if listed(TARGET_METHODS, name) {
            self.reach();
        }
        self.mention(name);
    }
}

impl<'a> Visit<'a> for Scan<'_, 'a> {
    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        // `const { spread } = web` (#314): a helper bound off a namespace of Solid's web
        // module, judged as one imported by name; a rest or a key the module does not spell
        // may be any helper.
        if let Some(Expression::Identifier(init)) = declarator
            .init
            .as_ref()
            .map(Expression::get_inner_expression)
            && self
                .symbol(init)
                .is_some_and(|symbol| self.web_namespaces.contains(&symbol))
            && let BindingPattern::ObjectPattern(pattern) = &declarator.id
        {
            if let Some(symbol) = self.symbol(init) {
                *self.web_namespace_uses.entry(symbol).or_default() += 1;
            }
            if pattern.rest.is_some() {
                self.opaque();
            }
            for property in &pattern.properties {
                solid_kernel::work::tick();
                let Some(name) = property.key.static_name() else {
                    self.opaque();
                    continue;
                };
                let Some(name) = name.as_str().map(str::to_owned) else {
                    self.opaque();
                    continue;
                };
                if !listed(WEB_HELPERS, &name) {
                    continue;
                }
                let binding = match &property.value {
                    BindingPattern::BindingIdentifier(binding) => Some(binding),
                    BindingPattern::AssignmentPattern(pattern) => match &pattern.left {
                        BindingPattern::BindingIdentifier(binding) => Some(binding),
                        _ => None,
                    },
                    _ => None,
                };
                match binding.and_then(|binding| binding.symbol_id.get()) {
                    Some(symbol) => {
                        self.web_helpers.insert(symbol, name);
                    }
                    None => self.opaque(),
                }
            }
        }
        walk::walk_variable_declarator(self, declarator);
    }

    fn enter_node(&mut self, kind: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
        // A fresh literal's member written: judged as the spread's key where the literal is
        // spread (#348, [`Scan::fresh_writes`]), before the target is visited.
        if let oxc_ast::AstKind::AssignmentExpression(assignment) = kind
            && let Some(member) = assignment
                .left
                .as_simple_assignment_target()
                .and_then(target_member)
        {
            self.fresh_checked.insert(member.span());
            let value = (assignment.operator == AssignmentOperator::Assign
                || assignment.operator.is_logical())
            .then_some(&assignment.right);
            self.fresh_member_written(member, value);
        }
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        let inner = expression.get_inner_expression();
        let held = self.is_prototype(inner)
            || self.is_global(inner, "Object")
            || self.is_global(inner, "Reflect");
        if held && !self.consumed.contains(&inner.span()) {
            self.all();
        }
        let span = inner.span();
        // `Promise` held (`const P = Promise`, `const P = g.Promise`: #341, G3).
        if self.names(inner, "Promise")
            && !self.consumed.contains(&span)
            && !self.callees.contains(&span)
            && !self.constructed.contains(&span)
        {
            self.touch(Builtin::Timer);
        }
        // `Symbol` held (`const S = Symbol; S.for = …`): but called or read through `.name`.
        if self.names(inner, "Symbol")
            && !self.consumed.contains(&span)
            && !self.callees.contains(&span)
        {
            self.touch(Builtin::Symbol);
        }
        if self.is_global(inner, "location") && !self.places.contains(&span) {
            self.opaque();
        }
        // `Math` held (`const M = Math`, `Object.assign(Math, …)`, `const { round } = Math`):
        // its members may be written where the walk does not follow (R2).
        if self.names(inner, "Math") && !self.places.contains(&span) {
            self.math_written = true;
        }
        walk::walk_expression(self, expression);
        // A key built of strings the module spells (`"proto" + "type"`, `` `proto${"type"}` ``),
        // after its parts: each part's text is composed once ([`Scan::concatenated`]).
        // (Its own node, not a wrapper's: `("a" + "b")` is composed once.)
        if let Some(text) = self.concatenated(expression) {
            if text.raw.whole {
                self.reflected(span, &text.raw.head);
            }
            self.texts.insert(span, text);
        }
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        let Some(reference) = identifier.reference_id.get() else {
            return;
        };
        let reference = self.scoping.get_reference(reference);
        if self.symbol(identifier).is_some() || !reference.is_value() {
            return;
        }
        let name = identifier.name.as_str();
        // `arguments`: its function sees what its caller gives it (#342).
        if name == "arguments"
            && let Some(&owner) = self.owners.last()
        {
            self.sees_call.insert(owner);
        }
        // `importScripts` held: a worker's loader of code from a URL (#342).
        if name == "importScripts" && !self.callees.contains(&identifier.span) {
            self.opaque();
        }
        // `prototype = function () {}`: the function's `name` (review of #290, B2).
        if reference.is_write() {
            self.reflected(identifier.span, name);
        }
        if listed(CODE_ROUTES, name)
            || (listed(EVALUATORS, name) && !self.callees.contains(&identifier.span))
        {
            self.opaque();
        } else if (listed(GLOBAL_ROUTES, name) && !self.held_objects.contains(&identifier.span))
            || listed(LISTENERS, name)
            // The global object's `when` (Observable API): a listener, as `addEventListener`.
            || name == "when"
        {
            self.reach();
        }
        self.mention(name);
        if reference.is_write() {
            if handler(name) {
                self.reach();
            }
            self.install(name);
            self.promise_written |= name == "Promise";
            self.math_written |= name == "Math";
            for group in Builtin::ALL {
                if group.global(name) || (group == Builtin::Listener && handler(name)) {
                    self.touch(group);
                }
            }
        }
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        let object = member.object.get_inner_expression();
        if member.property.name != "valueOf" {
            self.member_object(object);
        }
        if object.is_member_expression() {
            self.member_objects.insert(
                object.span(),
                listed("apply bind call valueOf", &member.property.name),
            );
            // `document.open.valueOf()` returns the method itself (#348).
            if member.property.name == "valueOf"
                && let Some(inner) = object.as_member_expression()
                && inner
                    .static_property_name()
                    .is_some_and(|name| name == "open")
                && self.is_global(inner.object(), "document")
            {
                self.reach();
            }
        }
        if self.is_prototype(object)
            || self.is_global(object, "Object")
            || self.is_global(object, "Reflect")
            || self.names(object, "Promise")
            || self.names(object, "Symbol")
        {
            self.consumed.insert(object.span());
        }
        self.places.insert(object.span());
        self.web_namespace_member(member.span, object, Some(member.property.name.as_str()));
        self.member_read(object, member.span, Some(member.property.name.as_str()));
        let read = self
            .global_object_read(&member.object, member.span, || {
                Some(member.property.name.to_string())
            })
            .is_some();
        self.global_member(&member.object, read);
        self.named(member.span, object, member.property.name.as_str());
        walk::walk_static_member_expression(self, member);
    }

    fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
        let object = member.object.get_inner_expression();
        // A key the module tells (`o["da" + "ta"]`) and not `valueOf`.
        if self
            .told_key(&member.expression)
            .is_some_and(|name| name != "valueOf")
        {
            self.member_object(object);
        }
        if self.is_prototype(object) {
            self.consumed.insert(object.span());
        }
        self.web_namespace_member(
            member.span,
            object,
            member.static_property_name().and_then(|name| name.as_str()),
        );
        // `Array["prototype"]`, `x["__proto__"]`: followed as `Array.prototype` is.
        if self.prototype_member(
            object,
            member.static_property_name().and_then(|name| name.as_str()),
        ) {
            self.inert
                .insert(member.expression.get_inner_expression().span());
        }
        self.places.insert(object.span());
        let told = match member.static_property_name() {
            Some(name) => name.as_str().map(str::to_owned),
            None => {
                let mut names = Vec::new();
                self.candidate_names(&member.expression, &mut names);
                // A key that names nothing (`KEYS[i]`) writes no element; one not told may
                // be `push`.
                let mut bindings = Vec::new();
                let mut uses = 0;
                if names.is_empty()
                    && (self.plainly_told(&member.expression)
                        || self.typed(&member.expression)
                        || harmless(&member.expression, self.scoping, &mut bindings, &mut uses)
                            && bindings.is_empty())
                {
                    Some(String::new())
                } else if names.len() == 1 && self.told_key(&member.expression).is_some() {
                    names.pop()
                } else {
                    None
                }
            }
        };
        self.member_read(object, member.span, told.as_deref());
        let read = self
            .global_object_read(&member.object, member.span, || {
                match member.static_property_name() {
                    Some(name) => name.as_str().map(str::to_owned),
                    None => self.told_key(&member.expression),
                }
            })
            .is_some();
        self.global_member(&member.object, read);
        if let Some(name) = member.static_property_name() {
            if let Some(name) = name.as_str() {
                self.named(member.span, object, name);
            }
        } else if !self.targets.contains(&member.span) {
            // A read (#328): a key the module spells or folds to is its name; one it cannot
            // tell may be `constructor` (the `Function` constructor), `defaultView` (the global
            // object), a canceller, on any receiver (`(() => {})[k]`, `document[k][j]`).
            if let Some((uses, tested)) = self.quiet_of(member.span) {
                // R3: its value only converted, compared, tested or dropped: whatever it is
                // (the `Function` constructor, the global object, a canceller), nothing
                // calls, stores, returns or passes it. The names its key tells are still
                // named; what its quietness relies on is checked once the walk is done,
                // unless its key is plainly told.
                if !self.plainly_told(&member.expression) {
                    self.quiet_uses |= uses;
                    let bindings = self.tested_sets[tested].clone();
                    self.tested_receivers.extend(bindings);
                }
                let mut names = Vec::new();
                self.candidate_names(&member.expression, &mut names);
                for name in &names {
                    self.named(member.span, object, name);
                }
            } else {
                match self.computed_key(&member.expression) {
                    Some(names) => names
                        .iter()
                        .for_each(|name| self.named(member.span, object, name)),
                    None => self.opaque(),
                }
            }
        } else if let Some(name) = self.told_key(&member.expression) {
            // A written member's folded name is its name ([`Scan::write`]): `o["inner" +
            // "HTML"] = s` is `o.innerHTML = s`.
            self.named(member.span, object, &name);
        }
        walk::walk_computed_member_expression(self, member);
    }

    fn visit_simple_assignment_target(&mut self, target: &SimpleAssignmentTarget<'a>) {
        if let Some(member) = target.as_member_expression() {
            self.places.insert(member.span());
        }
        if let Some(member) = target_member(target) {
            if !self.logical.contains(&member.span()) {
                self.targets.insert(member.span());
            }
            // A pattern's, a loop head's, an update's: any value (#348).
            if !self.fresh_checked.contains(&member.span()) {
                self.fresh_member_written(member, None);
            }
            self.write(member, false);
            // A window-reflecting handler written where its value is not checked (a pattern,
            // a loop's head, an update): taken for any (#342).
            if !self.handler_checked.contains(&member.span()) && self.window_handler(member) {
                self.reach();
            }
        }
        // A navigation, in every write position (a pattern, a loop's head, an update, a
        // compound assignment), to anything but a string the module spells.
        let navigation = match target {
            SimpleAssignmentTarget::AssignmentTargetIdentifier(identifier) => {
                (self.symbol(identifier).is_none())
                    .then(|| (identifier.span, identifier.name.to_string()))
            }
            target => target_member(target)
                .and_then(|member| Some((member.span(), self.told_name(member)?))),
        };
        if let Some((span, name)) = &navigation
            && url_written(name)
            && !self.spelled_targets.contains(span)
        {
            // A fresh literal's member is no element's nor `location`'s (`const o = {};
            // o.data = f`), unless the literal escapes (`<a {...o} />`, `spread(el, o)`:
            // Solid's `assignProp` writes it there; checked once the walk is done,
            // [`Scan::fresh_urls`]).
            match target_member(target).map(|member| member.object().get_inner_expression()) {
                Some(object) if self.fresh_literal(object) => {
                    if let Expression::Identifier(identifier) = object
                        && let Some(symbol) = self.symbol(identifier)
                    {
                        self.fresh_urls.insert(symbol);
                    }
                }
                _ => self.opaque(),
            }
        }
        walk::walk_simple_assignment_target(self, target);
    }

    fn visit_assignment_expression(&mut self, assignment: &AssignmentExpression<'a>) {
        // The value a direct `=` or a logical assignment may store is its right side.
        let spelled = matches!(
            assignment.operator,
            AssignmentOperator::Assign
                | AssignmentOperator::LogicalOr
                | AssignmentOperator::LogicalAnd
                | AssignmentOperator::LogicalNullish
        ) && match assignment.right.get_inner_expression() {
            // A number's, a boolean's or `null`'s string is no scheme's (`s.data = 5`).
            Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_) => true,
            Expression::TemplateLiteral(template) => template.single_quasi().is_some(),
            _ => false,
        };
        if assignment.operator.is_logical()
            && let Some(member) = assignment
                .left
                .as_simple_assignment_target()
                .and_then(target_member)
        {
            self.logical.insert(member.span());
        }
        // A window-reflecting handler written (#342): what `=` or a logical assignment stores
        // is the right side; an arithmetic one stores a primitive (no handler).
        if let Some(member) = assignment
            .left
            .as_simple_assignment_target()
            .and_then(target_member)
            && self.window_handler(member)
        {
            self.handler_checked.insert(member.span());
            if assignment.operator == AssignmentOperator::Assign || assignment.operator.is_logical()
            {
                self.handler_value(&assignment.right);
            }
        }
        if spelled && let Some(target) = assignment.left.as_simple_assignment_target() {
            let span = match target {
                SimpleAssignmentTarget::AssignmentTargetIdentifier(identifier) => {
                    Some(identifier.span)
                }
                // `a.protocol = "javascript"` is not a spelled URL's write (G6, #348).
                target => target_member(target)
                    .filter(|member| {
                        !self.told_name(member).is_some_and(|name| {
                            Self::spelled_text(&assignment.right)
                                .is_some_and(|text| code_protocol(&name, text))
                        })
                    })
                    .map(GetSpan::span),
            };
            self.spelled_targets.extend(span);
        }
        walk::walk_assignment_expression(self, assignment);
    }

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        // R3: `!`, `typeof`, `void`, `-`, `+`, `~` convert or drop their operand.
        match unary.operator {
            UnaryOperator::Typeof | UnaryOperator::LogicalNot => {
                self.quiet(&unary.argument, (QUIET_TYPE_OR_BOOL, 0));
            }
            UnaryOperator::Delete => {}
            _ => self.quiet(&unary.argument, (QUIET, 0)),
        }
        // `typeof G` of a global reads the binding only to name its type (an unresolvable one
        // is `"undefined"`, no throw): it calls nothing and hands out nothing, so `G` is not
        // reached, held or called. The only code it may run is the global object's getter
        // for `G`: a built-in one (`window` is unforgeable), or one some code installed:
        // this module's installation is a route of its own (`Object.defineProperty(globalThis,
        // …)`, `__defineGetter__`, `globalThis` reached), another module's is the premise; a
        // `with` statement's scope is opaque by itself.
        if unary.operator == UnaryOperator::Typeof
            && let Expression::Identifier(identifier) = unary.argument.get_inner_expression()
        {
            let Some(symbol) = self.symbol(identifier) else {
                return;
            };
            // A namespace import only inspected by `typeof` is not passed on.
            if self.web_namespaces.contains(&symbol) {
                *self.web_namespace_uses.entry(symbol).or_default() += 1;
            }
        }
        if unary.operator == UnaryOperator::Delete {
            match unary.argument.get_inner_expression() {
                Expression::Identifier(identifier) if self.symbol(identifier).is_none() => {
                    self.install(identifier.name.as_str());
                    self.math_written |= identifier.name == "Math";
                    for group in Builtin::ALL {
                        if group.global(identifier.name.as_str()) {
                            self.touch(group);
                        }
                    }
                }
                // `delete g?.setTimeout` deletes as `delete g.setTimeout` does.
                argument => {
                    if let Some(member) = unchained_member(argument) {
                        self.targets.insert(member.span());
                        self.write(member, true);
                    }
                }
            }
        }
        walk::walk_unary_expression(self, unary);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        let callee = call.callee.get_inner_expression();
        self.callees.insert(callee.span());
        // R4b: what a user type guard may narrow (`isKey(k)`, `asserts x is T`, `o.is()`).
        if self.asking {
            for argument in &call.arguments {
                let root = match argument {
                    Argument::SpreadElement(spread) => chain_root(&spread.argument, self.scoping),
                    argument => argument
                        .as_expression()
                        .and_then(|argument| chain_root(argument, self.scoping)),
                };
                if let Some(root) = root {
                    self.guarded.insert(root, Guarded::Other);
                }
            }
            if let Some(member) = callee.as_member_expression()
                && let Some(root) = chain_root(member.object(), self.scoping)
            {
                let name = member
                    .static_property_name()
                    .and_then(|name| name.as_str().map(str::to_owned));
                match (self.guarded.get(&root), name) {
                    (None, Some(name)) => {
                        self.guarded.insert(root, Guarded::Method(name));
                    }
                    (Some(Guarded::Method(other)), Some(name)) if *other == name => {}
                    _ => {
                        self.guarded.insert(root, Guarded::Other);
                    }
                }
            }
        }
        // `el.removeEventListener.bind(el, …)`, `.call(el, …)`: the method given its own
        // object as the receiver (#342).
        if let Some(member) = callee.as_member_expression()
            && member.static_property_name().is_some_and(|name| {
                name.as_str()
                    .is_some_and(|name| listed("apply bind call", name))
            })
            && let Some(method) = member
                .object()
                .get_inner_expression()
                .as_member_expression()
            && let Expression::Identifier(object) = method.object().get_inner_expression()
            && let Some(Expression::Identifier(receiver)) = call
                .arguments
                .first()
                .and_then(Argument::as_expression)
                .map(Expression::get_inner_expression)
            && let Some(symbol) = self.symbol(object)
            && self.symbol(receiver) == Some(symbol)
        {
            self.self_bound
                .insert(member.object().get_inner_expression().span(), symbol);
        }
        // R3: the global `String`, `Number` or `Boolean` converts its argument (its others are
        // dropped); a real array's filtering method tests its callback's result (R3b).
        if let Expression::Identifier(identifier) = callee
            && self.symbol(identifier).is_none()
            && matches!(identifier.name.as_str(), "String" | "Number" | "Boolean")
        {
            for argument in &call.arguments {
                if let Some(argument) = argument.as_expression() {
                    self.quiet(argument, (QUIET_CONVERTED, 0));
                }
            }
        }
        // R3b: a callback that cannot get the array: an arrow, or a function that reads no
        // `arguments` of its own, with fewer parameters than the array's position, and no rest.
        if let Expression::StaticMemberExpression(member) = callee
            && listed(CALLBACK_METHODS, &member.property.name)
        {
            let position = if member.property.name.starts_with("reduce") {
                3
            } else {
                2
            };
            let short = |params: &FormalParameters<'a>| {
                params.rest.is_none() && params.items.len() <= position
            };
            let closed = match call
                .arguments
                .first()
                .and_then(Argument::as_expression)
                .map(Expression::get_inner_expression)
            {
                Some(Expression::ArrowFunctionExpression(arrow)) => short(&arrow.params),
                Some(Expression::FunctionExpression(function)) => {
                    short(&function.params)
                        && function.body.as_ref().is_none_or(|body| {
                            let mut reads = ReadsArguments { found: false };
                            reads.visit_function_body(body);
                            !reads.found
                        })
                }
                _ => false,
            };
            if closed {
                self.closed.insert(member.span);
            }
        }
        // `K.sort();`: the array returned is dropped (R3b, R6).
        if let Expression::StaticMemberExpression(member) = callee
            && listed(RETURNS_ARRAY, &member.property.name)
            && self.dropped_statements.contains(&call.span)
        {
            self.dropped.insert(member.span);
        }
        if let Expression::StaticMemberExpression(member) = callee
            && listed(TESTERS, &member.property.name)
            && let Some(callback) = call.arguments.first().and_then(Argument::as_expression)
        {
            let mut bindings = Vec::new();
            if self.real_array(&member.object, &mut bindings, 8) {
                let mut returned = Vec::new();
                match callback.get_inner_expression() {
                    // Not an `async` one: its value resolves a promise, which reads its
                    // `then`.
                    Expression::ArrowFunctionExpression(arrow) if !arrow.r#async => {
                        match &arrow.body {
                            ArrowFunctionBody::FunctionBody(body) => {
                                let mut returns = Returns {
                                    found: &mut returned,
                                };
                                for statement in &body.statements {
                                    returns.visit_statement(statement);
                                }
                            }
                            body => returned.extend(
                                body.as_expression()
                                    .map(|body| body.get_inner_expression().span()),
                            ),
                        }
                    }
                    Expression::FunctionExpression(function)
                        if !function.r#async && !function.generator =>
                    {
                        if let Some(body) = &function.body {
                            let mut returns = Returns {
                                found: &mut returned,
                            };
                            for statement in &body.statements {
                                returns.visit_statement(statement);
                            }
                        }
                    }
                    _ => {}
                }
                let set = if bindings.is_empty() {
                    0
                } else {
                    self.tested_sets.push(bindings);
                    self.tested_sets.len() - 1
                };
                for span in returned {
                    self.quiet_span(span, (QUIET_TESTED, set));
                }
            }
        }
        // Node's evaluator got by any call given its specifier (#348: `require("vm")`,
        // `module.require("vm")`, `createRequire(url)("vm")`, `const r = require; r("vm")`):
        // not followed, it may run any string.
        if Self::spelled(call, 0).is_some_and(evaluator_module) {
            self.opaque();
        }
        self.evaluator_use(&call.callee, &call.arguments);
        // Solid's DOM helpers imported (#314): `setAttribute(el, "onclick", s)`,
        // `web.spread(el, { onerror: s })`.
        match callee {
            Expression::Identifier(identifier) => {
                if let Some(symbol) = self.symbol(identifier)
                    && let Some(name) = self.web_helpers.get(&symbol).cloned()
                {
                    *self.web_calls.entry(symbol).or_default() += 1;
                    self.web_call(call, &name);
                }
                // `const o = document.open; o(u, n, f)` (#348).
                if let Some(symbol) = self.symbol(identifier)
                    && self.open_held.contains(&symbol)
                {
                    *self.open_uses.entry(symbol).or_default() += 1;
                    self.open_call(call, None);
                }
                // `require(m)`: a specifier the module does not spell may be `vm` (#348), as
                // `import(m)`.
                if identifier.name == "require"
                    && self.symbol(identifier).is_none()
                    && Self::spelled(call, 0).is_none()
                {
                    self.opaque();
                }
            }
            // `web.spread(…)`, `web["spread"](…)`.
            callee => {
                if let Some(member) = callee.as_member_expression()
                    && let Expression::Identifier(object) = member.object().get_inner_expression()
                    && self
                        .symbol(object)
                        .is_some_and(|symbol| self.web_namespaces.contains(&symbol))
                {
                    match member.static_property_name() {
                        Some(name) => match name.as_str() {
                            Some(name) => self.web_call(call, name),
                            None => self.opaque(),
                        },
                        None => self.opaque(),
                    }
                }
            }
        }
        // A member's name folded too (`g["set" + "Timeout"]("…")` runs its string as
        // `g.setTimeout("…")` does), and each a choice of keys may give (R1:
        // `g[c ? "setTimeout" : "x"]("…")`).
        let names = match callee {
            Expression::Identifier(identifier) if self.symbol(identifier).is_none() => {
                vec![identifier.name.to_string()]
            }
            _ => callee
                .as_member_expression()
                .map(|member| self.told_names(member))
                .unwrap_or_default(),
        };
        let receiver = callee.as_member_expression().map(MemberExpression::object);
        // A prototype's own method called on it (`Array.prototype.push(f)`,
        // `x.__proto__.valueOf()`): it may write the prototype, or return it (#290).
        if receiver.is_some_and(|receiver| self.is_prototype(receiver)) {
            self.all();
        }
        for name in &names {
            self.call_named(call, receiver, name);
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_new_expression(&mut self, new: &NewExpression<'a>) {
        self.evaluator_use(&new.callee, &new.arguments);
        self.constructed
            .insert(new.callee.get_inner_expression().span());
        // `new Promise((resolve, reject) => …)`: the executor is called with two functions.
        if self.is_global(&new.callee, "Promise")
            && let Some(Expression::ArrowFunctionExpression(executor)) = new
                .arguments
                .first()
                .and_then(Argument::as_expression)
                .map(Expression::get_inner_expression)
        {
            for parameter in executor.params.items.iter().take(2) {
                if parameter.initializer.is_none()
                    && let BindingPattern::BindingIdentifier(binding) = &parameter.pattern
                    && let Some(symbol) = binding.symbol_id.get()
                {
                    self.resolvers.insert(symbol);
                }
            }
        }
        walk::walk_new_expression(self, new);
    }

    fn visit_binary_expression(&mut self, binary: &BinaryExpression<'a>) {
        // R3: a comparison, an arithmetic or bitwise operator converts or compares both its
        // operands; `in` its left (a key). `instanceof` hands its left to the right's
        // `Symbol.hasInstance`.
        match binary.operator {
            BinaryOperator::Instanceof => {}
            BinaryOperator::In => self.quiet(&binary.left, (QUIET, 0)),
            _ => {
                self.quiet(&binary.left, (QUIET, 0));
                self.quiet(&binary.right, (QUIET, 0));
            }
        }
        // A comparison's or a key test's operand is no key (`k === "__proto__"`).
        if binary.operator.is_equality() || binary.operator == BinaryOperator::In {
            self.inert.extend([
                binary.left.get_inner_expression().span(),
                binary.right.get_inner_expression().span(),
            ]);
        }
        // `x instanceof Promise` reads `Promise[Symbol.hasInstance]` and `Promise.prototype`:
        // `Promise` is not held.
        if binary.operator == BinaryOperator::Instanceof && self.names(&binary.right, "Promise") {
            self.consumed
                .insert(binary.right.get_inner_expression().span());
        }
        walk::walk_binary_expression(self, binary);
    }

    fn visit_expression_statement(&mut self, statement: &ExpressionStatement<'a>) {
        // R3: a statement's value is dropped.
        self.quiet(&statement.expression, (QUIET, 0));
        self.dropped_statements
            .insert(statement.expression.get_inner_expression().span());
        walk::walk_expression_statement(self, statement);
    }

    fn visit_sequence_expression(&mut self, sequence: &SequenceExpression<'a>) {
        let quiet = self.quiet_of(sequence.span);
        let last = sequence.expressions.len().saturating_sub(1);
        for (index, expression) in sequence.expressions.iter().enumerate() {
            match (index == last, quiet) {
                (false, _) => self.quiet(expression, (QUIET, 0)),
                (true, Some(uses)) => self.quiet(expression, uses),
                (true, None) => {}
            }
        }
        walk::walk_sequence_expression(self, sequence);
    }

    fn visit_conditional_expression(&mut self, conditional: &ConditionalExpression<'a>) {
        self.quiet(&conditional.test, (QUIET, 0));
        if let Some(uses) = self.quiet_of(conditional.span) {
            self.quiet(&conditional.consequent, uses);
            self.quiet(&conditional.alternate, uses);
        }
        walk::walk_conditional_expression(self, conditional);
    }

    fn visit_logical_expression(&mut self, logical: &LogicalExpression<'a>) {
        // Either operand may be the value: quiet only where the whole is.
        if let Some(uses) = self.quiet_of(logical.span) {
            self.quiet(&logical.left, uses);
            self.quiet(&logical.right, uses);
        }
        walk::walk_logical_expression(self, logical);
    }

    fn visit_if_statement(&mut self, statement: &IfStatement<'a>) {
        self.quiet(&statement.test, (QUIET, 0));
        walk::walk_if_statement(self, statement);
    }

    fn visit_while_statement(&mut self, statement: &WhileStatement<'a>) {
        self.quiet(&statement.test, (QUIET, 0));
        walk::walk_while_statement(self, statement);
    }

    fn visit_do_while_statement(&mut self, statement: &DoWhileStatement<'a>) {
        self.quiet(&statement.test, (QUIET, 0));
        walk::walk_do_while_statement(self, statement);
    }

    fn visit_for_statement(&mut self, statement: &ForStatement<'a>) {
        if let Some(init) = statement
            .init
            .as_ref()
            .and_then(ForStatementInit::as_expression)
        {
            self.quiet(init, (QUIET, 0));
        }
        if let Some(test) = &statement.test {
            self.quiet(test, (QUIET, 0));
        }
        if let Some(update) = &statement.update {
            self.quiet(update, (QUIET, 0));
        }
        walk::walk_for_statement(self, statement);
    }

    fn visit_switch_statement(&mut self, statement: &SwitchStatement<'a>) {
        self.quiet(&statement.discriminant, (QUIET, 0));
        walk::walk_switch_statement(self, statement);
    }

    fn visit_for_in_statement(&mut self, statement: &ForInStatement<'a>) {
        if let ForStatementLeft::VariableDeclaration(declaration) = &statement.left {
            self.head_declarations.insert(declaration.span);
        }
        walk::walk_for_in_statement(self, statement);
    }

    fn visit_for_of_statement(&mut self, statement: &ForOfStatement<'a>) {
        if let ForStatementLeft::VariableDeclaration(declaration) = &statement.left {
            self.head_declarations.insert(declaration.span);
        }
        // R6: `for (const k of ["a", "b"])`, `for (const k of KEYS)`: `k` is each string.
        if !statement.r#await
            && let ForStatementLeft::VariableDeclaration(declaration) = &statement.left
            && let [declarator] = declaration.declarations.as_slice()
            && let BindingPattern::BindingIdentifier(binding) = &declarator.id
            && let Some(variable) = binding.symbol_id.get()
        {
            let right = statement.right.get_inner_expression();
            let found = match right {
                Expression::Identifier(identifier) => self.symbol(identifier).and_then(|array| {
                    let &(VariableDeclarationKind::Const, Some(init)) =
                        self.declarators.get(&array)?
                    else {
                        return None;
                    };
                    Some((Self::spelled_strings(init)?, Some(array)))
                }),
                right => Self::spelled_strings(right).map(|strings| (strings, None)),
            };
            if let Some((strings, array)) = found {
                if let Some(array) = array {
                    *self.iterated.entry(array).or_default() += 1;
                }
                self.loop_keys.insert(variable, (strings, array));
            }
        }
        walk::walk_for_of_statement(self, statement);
    }

    fn visit_spread_element(&mut self, spread: &SpreadElement<'a>) {
        if let Expression::Identifier(identifier) = spread.argument.get_inner_expression()
            && let Some(symbol) = self.symbol(identifier)
        {
            *self.iterated.entry(symbol).or_default() += 1;
        }
        walk::walk_spread_element(self, spread);
    }

    fn visit_tagged_template_expression(&mut self, tagged: &TaggedTemplateExpression<'a>) {
        self.tagged.insert(tagged.quasi.span);
        // A tag is called (`` document.open`…` ``, judged below): not held (#348).
        self.open_inits
            .insert(tagged.tag.get_inner_expression().span());
        // `` document.open`/a${n}${f}` `` calls `open` with three arguments: it returns a
        // window (review of #342).
        if let Some(member) = tagged.tag.get_inner_expression().as_member_expression()
            && tagged.quasi.expressions.len() >= 2
            && !self.dropped_statements.contains(&tagged.span)
            && self.told_names(member).iter().any(|name| name == "open")
        {
            self.open_window(Some(member.object()));
        }
        walk::walk_tagged_template_expression(self, tagged);
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        if function.r#type == FunctionType::FunctionDeclaration
            && let Some(symbol) = function.id.as_ref().and_then(|id| id.symbol_id.get())
        {
            if function.body.is_some() {
                self.functions.insert(symbol);
            }
            self.function_spans.insert(symbol, function.span);
            // A classic script's function named like a window handler is the window's
            // (jsdom 26 calls `function onresize(e) {}`, and Annex B's assignment runs the
            // setter); named `location`, it navigates to its text (review of #342).
            if self.script_globals.contains(&symbol) {
                let name = self.scoping.symbol_name(symbol);
                if handler(name) {
                    self.touch(Builtin::Listener);
                    self.handlers.push(Ok(function.span));
                } else if name == "location" {
                    self.opaque();
                }
            }
        }
        if self.params_see(&function.params) {
            self.sees_call.insert(function.span);
        }
        self.owners.push(function.span);
        walk::walk_function(self, function, flags);
        self.owners.pop();
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        if self.params_see(&arrow.params) {
            self.sees_call.insert(arrow.span);
        }
        walk::walk_arrow_function_expression(self, arrow);
    }

    fn visit_binding_property(&mut self, property: &BindingProperty<'a>) {
        self.pattern_key(&property.key);
        walk::walk_binding_property(self, property);
    }

    fn visit_assignment_target_property_identifier(
        &mut self,
        property: &AssignmentTargetPropertyIdentifier<'a>,
    ) {
        self.pattern(property.binding.name.as_str());
        walk::walk_assignment_target_property_identifier(self, property);
    }

    fn visit_assignment_target_property_property(
        &mut self,
        property: &AssignmentTargetPropertyProperty<'a>,
    ) {
        self.pattern_key(&property.name);
        walk::walk_assignment_target_property_property(self, property);
    }

    fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
        // A classic script's top-level `var location = s` or `var onload = f` writes the
        // global object's property, as `location = s` does (#342).
        for declarator in &declaration.declarations {
            for binding in declarator.id.get_binding_identifiers() {
                let Some(symbol) = binding.symbol_id.get() else {
                    continue;
                };
                if !self.script_globals.contains(&symbol) {
                    continue;
                }
                let name = binding.name.as_str();
                let value = match (&declarator.id, &declarator.init) {
                    _ if self.head_declarations.contains(&declaration.span) => None,
                    (BindingPattern::BindingIdentifier(_), Some(init)) => Some(Some(init)),
                    (BindingPattern::BindingIdentifier(_), None) => Some(None),
                    _ => None,
                };
                match value {
                    // `var onload;`, `var location;`: nothing written.
                    Some(None) => {}
                    // A handler written: route 1's (`onclick = …`), and what it is given.
                    Some(Some(init)) if handler(name) => {
                        self.touch(Builtin::Listener);
                        self.handler_value(init);
                    }
                    Some(Some(init)) if name == "location" => {
                        if Self::spelled_text(init).is_none() {
                            self.opaque();
                        }
                    }
                    Some(Some(_)) => {}
                    // A pattern's or a loop head's value: any.
                    None if handler(name) => {
                        self.touch(Builtin::Listener);
                        self.reach();
                    }
                    None if name == "location" => self.opaque(),
                    None => {}
                }
            }
        }
        let constant = declaration.kind == VariableDeclarationKind::Const;
        for declarator in &declaration.declarations {
            let BindingPattern::BindingIdentifier(binding) = &declarator.id else {
                continue;
            };
            let Some(symbol) = binding.symbol_id.get() else {
                continue;
            };
            match declarator
                .init
                .as_ref()
                .map(Expression::get_inner_expression)
            {
                Some(Expression::ObjectExpression(_)) if constant => {
                    self.fresh.insert(symbol, false);
                }
                Some(Expression::ArrayExpression(_)) if constant => {
                    self.fresh.insert(symbol, true);
                }
                Some(Expression::ArrowFunctionExpression(arrow)) if constant => {
                    self.functions.insert(symbol);
                    self.function_spans.insert(symbol, arrow.span);
                }
                Some(Expression::FunctionExpression(function)) if constant => {
                    self.functions.insert(symbol);
                    self.function_spans.insert(symbol, function.span);
                }
                _ => {}
            }
        }
        walk::walk_variable_declaration(self, declaration);
    }

    fn visit_export_declaration(&mut self, export: &ExportDeclaration<'a>) {
        if let Declaration::VariableDeclaration(variables) = &export.declaration {
            for declarator in &variables.declarations {
                for binding in declarator.id.get_binding_identifiers() {
                    if let Some(symbol) = binding.symbol_id.get() {
                        self.exported.insert(symbol);
                    }
                }
            }
        }
        walk::walk_export_declaration(self, export);
    }

    fn visit_import_declaration(&mut self, declaration: &ImportDeclaration<'a>) {
        self.specifier = Some(declaration.source.span);
        walk::walk_import_declaration(self, declaration);
    }

    fn visit_export_from_declaration(&mut self, declaration: &ExportFromDeclaration<'a>) {
        self.specifier = Some(declaration.source.span);
        if declaration
            .source
            .value
            .as_str()
            .is_some_and(evaluator_module)
        {
            self.reach();
        }
        walk::walk_export_from_declaration(self, declaration);
    }

    fn visit_export_all_declaration(&mut self, declaration: &ExportAllDeclaration<'a>) {
        self.specifier = Some(declaration.source.span);
        // `export * from "vm"`, `export * as vm from "node:vm"` (#348), as `export { … } from`.
        if declaration
            .source
            .value
            .as_str()
            .is_some_and(evaluator_module)
        {
            self.reach();
        }
        walk::walk_export_all_declaration(self, declaration);
    }

    fn visit_import_expression(&mut self, expression: &ImportExpression<'a>) {
        if let Expression::StringLiteral(literal) = expression.source.get_inner_expression() {
            self.specifier = Some(literal.span);
        }
        match Self::spelled_text(&expression.source) {
            // Node's evaluator (#348), not followed: it may run any string.
            Some(specifier) if evaluator_module(specifier) => self.opaque(),
            Some(specifier) if !code_scheme(specifier) => {}
            _ => self.opaque(),
        }
        walk::walk_import_expression(self, expression);
    }

    fn visit_with_statement(&mut self, statement: &WithStatement<'a>) {
        self.opaque();
        walk::walk_with_statement(self, statement);
    }

    fn visit_this_expression(&mut self, _: &ThisExpression) {
        if self.script {
            self.reach();
        }
        // The innermost function's own `this` (an arrow's is its function's). A class field's
        // initializer is counted for the function around the class: more, not less.
        if let Some(&owner) = self.owners.last() {
            self.uses_this.insert(owner);
        }
    }

    fn visit_string_literal(&mut self, literal: &StringLiteral<'a>) {
        // A string with a lone surrogate is taken for one that names everything.
        match literal.value.as_str() {
            Some(text) if self.specifier == Some(literal.span) => self.summary(&Text::of(text)),
            // [`Scan::reflected`], then [`Scan::text`], from one lookup of the string.
            Some(text) => {
                if let Some(named) = self.named_in(text) {
                    let inert = self.inert.contains(&literal.span);
                    if named.reflected && !inert {
                        self.all();
                    }
                    // A compared string is no code: its prototype name touches nothing.
                    self.text_named(named, if inert { PROTOTYPE_NAME } else { 0 });
                }
            }
            None => {
                self.text("setTimeout addEventListener Observer");
                self.opaque();
            }
        }
    }

    fn visit_template_literal(&mut self, template: &TemplateLiteral<'a>) {
        // R3: an untagged template converts its substitutions to strings.
        if !self.tagged.contains(&template.span) {
            for expression in &template.expressions {
                self.quiet(expression, (QUIET, 0));
            }
        }
        if let Some(text) = template.single_quasi().and_then(|quasi| quasi.as_str()) {
            self.reflected(template.span, text);
            // A compared template is no code ([`Scan::visit_string_literal`]).
            if self.inert.contains(&template.span) {
                self.text_but(text, PROTOTYPE_NAME);
                return;
            }
        }
        walk::walk_template_literal(self, template);
    }

    fn visit_switch_case(&mut self, case: &SwitchCase<'a>) {
        if let Some(test) = &case.test {
            self.inert.insert(test.get_inner_expression().span());
            self.quiet(test, (QUIET, 0));
        }
        walk::walk_switch_case(self, case);
    }

    fn visit_template_element(&mut self, element: &TemplateElement<'a>) {
        let cooked = element
            .value
            .cooked
            .as_ref()
            .and_then(|cooked| cooked.as_str());
        self.text(cooked.unwrap_or(element.value.raw.as_str()));
    }

    fn visit_binding_identifier(&mut self, identifier: &BindingIdentifier<'a>) {
        // A binding's name is a function's or a class's `name` (`function prototype() {}`,
        // `const prototype = () => {}`), or a namespace's key (review of #290, B2).
        self.reflected(identifier.span, identifier.name.as_str());
        walk::walk_binding_identifier(self, identifier);
    }

    fn visit_module_export_name(&mut self, name: &ModuleExportName<'a>) {
        if let ModuleExportName::IdentifierName(identifier) = name {
            self.reflected(identifier.span, identifier.name.as_str());
            // An observer named anywhere (route 7), an import's name too: `import {
            // createMutationObserver as watch }` binds no name the shadowing route reads (M11
            // review: the `Observer` text search W8 replaced caught it).
            let name = identifier.name.as_str();
            if name.ends_with("Observer") || name == "customElements" {
                self.touch(Builtin::Dom);
            }
        }
        walk::walk_module_export_name(self, name);
    }

    fn visit_ts_enum_member_name(&mut self, name: &TSEnumMemberName<'a>) {
        // `enum E { prototype }`: `E[0]` is the string.
        if let TSEnumMemberName::Identifier(identifier) = name {
            self.reflected(identifier.span, identifier.name.as_str());
        }
        walk::walk_ts_enum_member_name(self, name);
    }

    fn visit_property_key(&mut self, key: &PropertyKey<'a>) {
        // A key spelled as an identifier is the same string (`{ prototype: 0 }`, a method's or a
        // shorthand's name, a class member's): enumerated or a function's `name` (review of
        // #290, B2).
        if let PropertyKey::StaticIdentifier(identifier) = key {
            self.reflected(identifier.span, identifier.name.as_str());
        }
        match self.key_name(key) {
            Some(name) => {
                if let Some(name) = name.as_str() {
                    self.patch_name(name);
                }
            }
            // A computed key the module cannot tell may be any of those names (`{ [k]: f }`,
            // `class { static [k] = f }`, #333).
            None => {
                if let Some(expression) = key.as_expression() {
                    self.patch(Some(expression));
                }
            }
        }
        walk::walk_property_key(self, key);
    }

    fn visit_object_property(&mut self, property: &ObjectProperty<'a>) {
        // `{ __proto__: v }` sets the literal's prototype: no key, no name.
        let proto = match &property.key {
            PropertyKey::StaticIdentifier(identifier) => identifier.name == "__proto__",
            PropertyKey::StaticStringLiteral(literal) => literal.value == "__proto__",
            _ => false,
        };
        if proto && !property.shorthand {
            self.inert.insert(property.key.span());
        }
        self.key(&property.key);
        // `<body {...{ "prop:onload": h }} />`: Solid's spread writes `node.onload = h` (#342).
        if self.window_prop_key(&property.key) {
            self.handler_value(&property.value);
        }
        walk::walk_object_property(self, property);
    }

    fn visit_object_method_property(&mut self, property: &ObjectMethodProperty<'a>) {
        // A method, getter or setter is an own enumerable property too: a copier copies it (a
        // getter's value) (review of #266's facts, B3).
        self.key(&property.key);
        if self.window_prop_key(&property.key) {
            if property.kind == ObjectMethodKind::Method {
                self.handlers.push(Ok(property.value.span));
            } else {
                self.reach();
            }
        }
        walk::walk_object_method_property(self, property);
    }

    fn visit_method_definition(&mut self, method: &MethodDefinition<'a>) {
        // A class's method or accessor, static or not: an own property of the constructor or
        // its prototype, which a descriptor copier (`Object.getOwnPropertyNames`, as
        // `merge-descriptors` does) copies though it is not enumerable (review of #266's facts,
        // B4).
        self.key(&method.key);
        walk::walk_method_definition(self, method);
    }

    fn visit_property_definition(&mut self, definition: &PropertyDefinition<'a>) {
        // An own enumerable property of the instance (or, static, of the class).
        self.key(&definition.key);
        walk::walk_property_definition(self, definition);
    }

    fn visit_accessor_property(&mut self, property: &AccessorProperty<'a>) {
        self.key(&property.key);
        walk::walk_accessor_property(self, property);
    }

    fn visit_class(&mut self, class: &Class<'a>) {
        if let Some(heritage) = &class.heritage {
            if self
                .global_name(&heritage.expression)
                .is_some_and(|name| Builtin::Dom.global(&name))
            {
                self.touch(Builtin::Dom);
            }
            for element in &class.body.body {
                match element.static_name() {
                    Some(name) => {
                        if let Some(name) = name.as_str() {
                            for group in Builtin::ALL {
                                if group.member(name) {
                                    self.touch(group);
                                }
                            }
                        }
                    }
                    None => {
                        if element
                            .property_key()
                            .is_some_and(|key| key.as_expression().is_some())
                        {
                            self.all();
                        }
                    }
                }
            }
        }
        walk::walk_class(self, class);
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        let outer = std::mem::replace(&mut self.text_sink, element.children.is_empty());
        walk::walk_jsx_element(self, element);
        self.text_sink = outer;
    }

    fn visit_jsx_opening_element(&mut self, opening: &JSXOpeningElement<'a>) {
        let tag = match &opening.name {
            JSXElementName::Identifier(tag) => Some(tag.name.as_str()),
            JSXElementName::NamespacedName(tag) => Some(tag.name.name.as_str()),
            _ => None,
        };
        // A native element (a lowercase tag the compiler builds in the markup, not a component,
        // a custom element or a namespaced tag): its attributes reach no code of the module.
        let native = matches!(&opening.name, JSXElementName::Identifier(tag)
            if tag.name.starts_with(|first: char| first.is_ascii_lowercase())
                && !tag.name.contains('-'));
        if let Some(tag) = tag {
            if tag.eq_ignore_ascii_case("script") {
                self.opaque();
            }
            if tag.contains('-') || tag == "slot" {
                self.touch(Builtin::Dom);
            }
        }
        // An element the compiler builds (its native-tag rule: `<My-Link>` too), or one given a
        // `component` attribute.
        let attribute = |wanted: &str| {
            opening
                .attributes
                .iter()
                .find_map(|attribute| match attribute {
                    JSXAttributeItem::Attribute(attribute)
                        if matches!(&attribute.name, JSXAttributeName::Identifier(name)
                        if name.name == wanted) =>
                    {
                        Some(attribute)
                    }
                    _ => None,
                })
        };
        // `<Dynamic {...{ component: "a" }} />` too (#314).
        let spread_component = opening.attributes.iter().any(|attribute| {
            matches!(attribute, JSXAttributeItem::SpreadAttribute(spread)
            if matches!(spread.argument.get_inner_expression(),
                Expression::ObjectExpression(object) if object.properties.iter().any(|property| {
                    matches!(property, ObjectPropertyKind::ObjectProperty(property)
                        if property.key.static_name().is_some_and(|name| name == "component"))
                })))
        });
        let element = !is_component_tag(&opening.name)
            || attribute("component").is_some()
            || spread_component;
        // `<animate>` or `<set>` of `href` (any case, `xlink:href`), or of a name the module
        // does not spell.
        let animated = element
            && tag.is_some_and(|tag| {
                tag.eq_ignore_ascii_case("animate") || tag.eq_ignore_ascii_case("set")
            })
            && attribute("attributeName").is_some_and(|attribute| {
                let spelled = match &attribute.value {
                    Some(JSXAttributeValue::StringLiteral(value)) => value.value.as_str(),
                    Some(JSXAttributeValue::ExpressionContainer(container)) => match container
                        .expression
                        .as_expression()
                        .map(Expression::get_inner_expression)
                    {
                        Some(Expression::StringLiteral(value)) => value.value.as_str(),
                        Some(Expression::TemplateLiteral(template)) => {
                            template.single_quasi().and_then(|quasi| quasi.as_str())
                        }
                        _ => None,
                    },
                    _ => Some(""),
                };
                spelled.is_none_or(|spelled| {
                    spelled
                        .trim()
                        .rsplit(':')
                        .next()
                        .is_some_and(|local| local.eq_ignore_ascii_case("href"))
                })
            });
        // `<meta http-equiv="refresh" content={c} />` navigates to the URL its content names
        // (#314; taken for one that runs a `javascript:` URL): an `http-equiv` the module does
        // not spell may be `refresh`; a content it does not fold to a string, any URL.
        if element
            && tag.is_some_and(|tag| tag.eq_ignore_ascii_case("meta"))
            && let Some(content) = attribute("content")
            && let Some(JSXAttributeValue::ExpressionContainer(container)) = &content.value
            && let Some(value) = container.expression.as_expression()
        {
            let refresh = opening.attributes.iter().any(|item| match item {
                JSXAttributeItem::SpreadAttribute(_) => true,
                JSXAttributeItem::Attribute(attribute) => {
                    let name = match &attribute.name {
                        JSXAttributeName::Identifier(name) => name.name.as_str(),
                        JSXAttributeName::NamespacedName(name) => name.name.name.as_str(),
                    };
                    name.eq_ignore_ascii_case("http-equiv")
                        && match &attribute.value {
                            Some(JSXAttributeValue::StringLiteral(value)) => value
                                .value
                                .as_str()
                                .is_none_or(|text| text.trim().eq_ignore_ascii_case("refresh")),
                            Some(JSXAttributeValue::ExpressionContainer(container)) => container
                                .expression
                                .as_expression()
                                .and_then(Self::spelled_text)
                                .is_none_or(|text| text.trim().eq_ignore_ascii_case("refresh")),
                            _ => false,
                        }
                }
            });
            if refresh {
                let mut budget = FOLD_BUDGET;
                self.strict = true;
                let folded = self.fold(value, &mut budget);
                self.strict = false;
                match folded {
                    Some(Folded::Text(text)) => self.summary(&text),
                    Some(Folded::Number(_) | Folded::Flag(_) | Folded::Nullish) => {}
                    _ => self.opaque(),
                }
            }
        }
        let outer = std::mem::replace(&mut self.native, native);
        let outer_element = std::mem::replace(&mut self.element, element);
        let spread = opening
            .attributes
            .iter()
            .any(|attribute| matches!(attribute, JSXAttributeItem::SpreadAttribute(_)));
        let outer_scripted = std::mem::replace(&mut self.scripted, element || spread);
        // A content property can displace children. Keep the opaque verdict for now where
        // downstream consumers still rely on it to avoid reasoning about displaced content.
        let text_sink = self.text_sink
            && native
            && !spread
            && attribute("children").is_none()
            && attribute("is").is_none()
            && tag.is_some_and(|tag| {
                !tag.eq_ignore_ascii_case("script") && !tag.eq_ignore_ascii_case("style")
            });
        let outer_text_sink = std::mem::replace(&mut self.text_sink, text_sink);
        let outer_animated = std::mem::replace(&mut self.animated, animated);
        let image =
            native && !spread && attribute("is").is_none() && tag.is_some_and(|tag| tag == "img");
        let outer_image = std::mem::replace(&mut self.image, image);
        walk::walk_jsx_opening_element(self, opening);
        self.image = outer_image;
        self.native = outer;
        self.element = outer_element;
        self.scripted = outer_scripted;
        self.text_sink = outer_text_sink;
        self.animated = outer_animated;
    }

    /// `<web.Dynamic />`, `<web.Portal>`: a namespace of Solid's web module read for a component
    /// (review of #348: not held, as `web.render` is not).
    fn visit_jsx_member_expression(&mut self, member: &JSXMemberExpression<'a>) {
        if let JSXMemberExpressionObject::IdentifierReference(identifier) = &member.object
            && !listed(WEB_HELPERS, &member.property.name)
            && let Some(symbol) = self.symbol(identifier)
            && self.web_namespaces.contains(&symbol)
        {
            *self.web_namespace_uses.entry(symbol).or_default() += 1;
        }
        walk::walk_jsx_member_expression(self, member);
    }

    fn visit_jsx_spread_attribute(&mut self, spread: &JSXSpreadAttribute<'a>) {
        // `<img {...{ onerror: s }} />`: Solid's spread writes each key (#314, #283 item 3).
        self.spread_argument(&spread.argument);
        walk::walk_jsx_spread_attribute(self, spread);
    }

    fn visit_jsx_attribute(&mut self, attribute: &JSXAttribute<'a>) {
        let (namespace, name) = match &attribute.name {
            JSXAttributeName::Identifier(name) => (None, name.name.as_str()),
            JSXAttributeName::NamespacedName(name) => {
                (Some(name.namespace.name.as_str()), name.name.name.as_str())
            }
        };
        let facts = match self.attribute_names.get(name) {
            Some(&facts) => facts,
            None => {
                let facts = AttributeName::of(name);
                self.attribute_names.insert(name, facts);
                facts
            }
        };
        // A component's prop is a key of its props object (`<A prototype={…} />`)
        // ([`Scan::reflected`]).
        if namespace.is_none() && facts.reflected && !self.inert.contains(&attribute.span) {
            self.all();
        }
        let string = matches!(attribute.value, Some(JSXAttributeValue::StringLiteral(_)));
        let spelled = match &attribute.value {
            Some(JSXAttributeValue::StringLiteral(value)) => value.value.as_str(),
            _ => None,
        };
        let decoded = spelled
            .filter(|text| text.contains('&'))
            .map(decode_jsx_attribute_entities);
        // `<p innerHTML="Hello" />`, `<p textContent={"Hi"} />`, `<p innerHTML={-5} />` on a
        // native element whose content is not code (`text_sink`): markup-free text or a number,
        // spelled in place, parses to that text alone (#232 part A). A binding's value is not
        // followed (`innerHTML={T}`).
        //
        // A quoted text is read decoded ([`decode_jsx_attribute_entities`]), and a backslash in
        // it is no markup-free text: `@solidjs/babel-plugin`'s DOM output (which
        // `@solidjs/vite-plugin` compiles with) prints a quoted property's source text as its
        // JavaScript string, escapes decoded (`innerHTML="\x3cimg onerror=…\x3e"` writes an
        // `<img>`), while this compiler and `@solidjs/compiler` keep the backslash; no host
        // attests which builds the module (#232 review, #361). A reference is fine either way:
        // Babel leaves it for `innerHTML` to read as text.
        let markup_free = self.text_sink
            && namespace.is_none()
            && matches!(name, "innerHTML" | "textContent")
            && match &attribute.value {
                Some(JSXAttributeValue::StringLiteral(_)) => spelled
                    .filter(|text| !text.contains('\\'))
                    .map(|text| decoded.as_deref().unwrap_or(text))
                    .filter(|text| !text.contains(['<', '&'])),
                Some(JSXAttributeValue::ExpressionContainer(container)) => {
                    match container.expression.as_expression() {
                        // A number's text is digits, a sign, `.`, `e`, `Infinity` or `NaN`.
                        Some(expression)
                            if match expression.get_inner_expression() {
                                Expression::NumericLiteral(_) => true,
                                Expression::UnaryExpression(unary) => {
                                    matches!(
                                        unary.operator,
                                        UnaryOperator::UnaryNegation | UnaryOperator::UnaryPlus
                                    ) && matches!(
                                        unary.argument.get_inner_expression(),
                                        Expression::NumericLiteral(_)
                                    )
                                }
                                _ => false,
                            } =>
                        {
                            Some("")
                        }
                        // A `&` may decode to `<` and is not taken, and neither is a `\`
                        // (review opus-232).
                        Some(expression) => Self::spelled_text(expression)
                            .filter(|text| !text.contains(['<', '&', '\\'])),
                        None => None,
                    }
                }
                _ => None,
            }
            .is_some();
        if !markup_free
            && (facts.code_member
                || (self.scripted && facts.code_write)
                || facts.markup
                || (starts_on(name) && (string || namespace == Some("attr"))))
        {
            self.opaque();
        }
        match &attribute.value {
            Some(JSXAttributeValue::StringLiteral(_)) => {
                if let Some(text) = &decoded {
                    self.text(text);
                }
            }
            Some(value) => self.attribute_value(namespace, name, value),
            None => {}
        }
        // `on:DOMNodeInserted={f}`: a mutation event's listener, an observer (route 7).
        if name == "is" || name == "slot" || (namespace == Some("on") && mutation_event(name)) {
            self.touch(Builtin::Dom);
        }
        // `prop:X={v}` compiles to `el.X = v`: a member write like route 3's (review of F4,
        // round 2).
        if namespace == Some("prop") {
            for group in Builtin::ALL {
                if group.member(name) {
                    self.touch(group);
                }
            }
            self.install(name);
            self.promise_written |= name == "Promise";
            self.math_written |= name == "Math";
            self.stringifier_written |= name == "toString" || name == "valueOf";
            self.json_written |= name == "toJSON";
            if name == "__proto__" {
                self.all();
            }
            // `<a prop:protocol="javascript" />` (G6, #348); a navigation's value is checked
            // below.
            if name == "protocol" {
                let spelled = match &attribute.value {
                    Some(JSXAttributeValue::StringLiteral(value)) => value.value.as_str(),
                    Some(JSXAttributeValue::ExpressionContainer(container)) => container
                        .expression
                        .as_expression()
                        .and_then(Self::spelled_text),
                    _ => None,
                };
                if spelled.is_none_or(|text| code_protocol(name, text)) {
                    self.opaque();
                }
            }
            // `<body prop:onmessage={h}>`: the window's handler (#342).
            if listed(WINDOW_HANDLERS, name) {
                match &attribute.value {
                    Some(JSXAttributeValue::ExpressionContainer(container)) => {
                        if let Some(value) = container.expression.as_expression() {
                            self.handler_value(value);
                        }
                    }
                    Some(JSXAttributeValue::StringLiteral(_)) | None => {}
                    Some(_) => self.reach(),
                }
            }
        }
        // `component="x-foo"`, `component={"x-foo"}` or `` component={`x-foo`} ``.
        let tag = match &attribute.value {
            Some(JSXAttributeValue::StringLiteral(value)) => Some(value.value.as_str()),
            Some(JSXAttributeValue::ExpressionContainer(container)) => match container
                .expression
                .as_expression()
                .map(Expression::get_inner_expression)
            {
                Some(Expression::StringLiteral(value)) => Some(value.value.as_str()),
                Some(Expression::TemplateLiteral(template)) => {
                    template.single_quasi().map(|quasi| quasi.as_str())
                }
                _ => None,
            },
            _ => None,
        };
        if name == "component"
            && let Some(tag) = tag
            && tag.is_none_or(|tag| tag.contains('-'))
        {
            self.touch(Builtin::Dom);
        }
        walk::walk_jsx_attribute(self, attribute);
    }
}

/// The module [`inert_key_name`] judges: `NAME` spelled in every position a told key's name
/// may take (a member read, written, deleted, updated, called, held, passed, returned; on any
/// receiver, on `Object`, `Reflect`, `document`, `location`, `Promise`, `Symbol`, `Math`, the
/// global object read for one member; a destructuring key, an object's and a class's key, a
/// subclass's method, a `const` key, a fresh literal's patch, a string), beside the uses
/// whose answer rests on a flag a name may set once the walk is done (`Math`'s and `Number`'s
/// keys, `Promise`'s resolvers, a function's string, an `&&` key, a literal's own `open`, a
/// loop's strings, an `EventTarget` method's member).
const INERT_TEMPLATE: &str = r#"export function f(o, v, g, el) {
  o.NAME; o.NAME = v; o.NAME(); g(o.NAME); delete o.NAME; o.NAME ||= v; o.NAME++;
  const { NAME: a } = o; ({ NAME: o.x } = v); g(a);
  Object.NAME; g(Object.NAME); Reflect.NAME; g(Reflect.NAME);
  document.NAME; document.NAME = v; g(document.NAME);
  location.NAME; g(location.NAME);
  g(window.NAME); window.NAME(v); g(globalThis.NAME);
  Promise.NAME; g(Symbol.NAME); g(Math.NAME); g(Array.NAME);
  o.x.NAME = v; g(o.x.NAME);
  const p = { NAME: v }; const q = { NAME() {} }; g(p, q);
  class C extends o { NAME() {} static NAME = 1; } g(C);
  const k = "NAME"; o[k] = v; g(o[k]); const r = {}; r[k] = g; g(r);
  g("NAME");
  g(o[Math.floor(v)], o[Number(v)], o[v && 1]);
  new Promise((resolve) => setTimeout(resolve, 1));
  function h() {} g(<img onerror={h} />);
  const W = { open() {} }; W.open(v);
  for (const n of ["x"]) g(o[n]);
  g(el.addEventListener.length);
  return o.NAME;
}
"#;

/// Whether a key named `name` names nothing any route reads (R4b, [`TypedKey`]): F4's verdict
/// of [`INERT_TEMPLATE`] with `NAME` spelled `name` is its verdict with a name no table holds,
/// which is every group intact. So each name a type tells is checked exactly as a spelled key
/// is, on every receiver and in every position. A name that is not an ASCII identifier
/// (`"aria-label"`, `""`, `"0"`) is not inert. Each name's verdict is computed once per
/// process.
pub fn inert_key_name(name: &str) -> bool {
    use std::sync::{Mutex, OnceLock};
    static SEEN: OnceLock<Mutex<FxHashMap<String, bool>>> = OnceLock::new();
    let identifier = name
        .bytes()
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == b'_' || first == b'$')
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$')
        && name.len() <= 64;
    // An `on…` name in any case: a handler's, an attribute's or a spread prop's (`{ onClick }`
    // given to an element), taken for one whatever the receiver.
    let handler_like = name.len() >= 2 && name[..2].eq_ignore_ascii_case("on");
    if !identifier || handler_like {
        return false;
    }
    let seen = SEEN.get_or_init(Mutex::default);
    if let Some(&inert) = seen.lock().ok().as_ref().and_then(|seen| seen.get(name)) {
        return inert;
    }
    let inert = template_verdict(name).is_some_and(|found| found == Intrinsics::default());
    if let Ok(mut seen) = seen.lock() {
        if seen.len() > 4096 {
            seen.clear();
        }
        seen.insert(name.to_owned(), inert);
    }
    inert
}

/// F4's verdict of [`INERT_TEMPLATE`] with `NAME` spelled `name` (`None`: it does not parse).
fn template_verdict(name: &str) -> Option<Intrinsics> {
    let source = INERT_TEMPLATE.replace("NAME", name);
    let allocator = oxc_allocator::Allocator::default();
    let document = solid_kernel::Document::new(&source, "inert.tsx");
    let module = solid_syntax::parse(&allocator, &document).ok()?;
    let scoping = crate::build_scoping(&module);
    Some(Intrinsics::find(&module.program, &scoping))
}

#[cfg(test)]
mod inert_names {
    use super::*;

    /// The template's verdict for a name no table holds is every group intact: else a name
    /// touching only what the template already touches would pass.
    #[test]
    fn the_template_alone_touches_nothing() {
        for name in [
            "zzq",
            "day",
            "hour",
            "literal",
            "saturation",
            "x1",
            "$a",
            "_b",
        ] {
            assert_eq!(
                template_verdict(name),
                Some(Intrinsics::default()),
                "{name}"
            );
            assert!(inert_key_name(name), "{name}");
        }
    }

    /// Every name a table of this module holds, and the names a route reads by its spelling,
    /// is not inert.
    #[test]
    fn every_listed_name_is_not_inert() {
        let tables = [
            CONVERSIONS,
            ERRORS,
            OBJECT_PROTO_MEMBERS,
            CANCELLERS,
            TIMERS,
            LISTENERS,
            ARRAY_MEMBERS,
            OBJECT_MEMBERS,
            DOM_GLOBALS,
            DOM_MEMBERS,
            GLOBAL_ROUTES,
            MEMBER_ROUTES,
            GLOBAL_OBJECTS,
            WINDOW_HANDLERS,
            TARGET_METHODS,
            CODE_ROUTES,
            CODE_MEMBERS,
            CODE_WRITES,
            NAVIGATES,
            KEY_WRITERS,
            DEFINERS,
            PROTO_READERS,
            REFLECTED,
            EVALUATORS,
            SPELLED_CALLS,
            "Promise Symbol Math Object Reflect Proxy Number String Array Function then catch \
             finally toString valueOf toJSON open assign replace location importScripts \
             __proto__ prototype constructor call apply bind onclick onClick ONLOAD onfoo \
             MutationObserver ResizeObserver customElements stringify captureStackTrace \
             stackTraceLimit handleEvent postTask document window self top parent frames",
        ];
        let mut missed = Vec::new();
        for table in tables {
            for name in table.split_whitespace() {
                if inert_key_name(name) {
                    missed.push(name);
                }
            }
        }
        for name in INSTALLABLE {
            if inert_key_name(name) {
                missed.push(name);
            }
        }
        assert!(missed.is_empty(), "taken for inert: {missed:?}");
    }

    #[test]
    fn a_name_no_identifier_spells_is_not_inert() {
        for name in [
            "",
            "0",
            "1e3",
            "aria-label",
            "a b",
            "a\"b",
            "é",
            "a.b",
            &"x".repeat(65),
        ] {
            assert!(!inert_key_name(name), "{name:?}");
        }
    }
}

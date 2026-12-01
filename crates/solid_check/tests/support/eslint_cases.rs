// Generated from eslint-plugin-solid 0.20.1 (`d3e946c`, MIT): every `valid` and `invalid` case of the
// `components-return-once`, `no-accessor-as-prop`, `no-destructure`, `no-react-specific-props`,
// `prefer-for` and `reactivity` suites, in order, with Solid's imports added where a case calls a
// primitive without importing it (the rules here read imports). See `tests/eslint_plugin_solid.rs`.
#![allow(dead_code)]

pub const COMPONENTS_RETURN_ONCE_VALID: &[&str] = &[
    r#"function Component() {
      return <div />;
    }"#,
    r#"function someFunc() {
      if (condition) {
        return 5;
      }
      return 10;
    }"#,
    r#"function notAComponent() {
      if (condition) {
        return <div />;
      }
      return <div />;
    }"#,
    r#"callback(() => {
      if (condition) {
        return <div />;
      }
      return <div />;
    });"#,
    r#"function Component() {
      const renderContent = () => {
        if (false) return <></>;
        return <></>;
      }
      return <>{renderContent()}</>;
    }"#,
    r#"function Component() {
      function renderContent() {
        if (false) return <></>;
        return <></>;
      }
      return <>{renderContent()}</>;
    }"#,
    r#"function Component() {
      const renderContent = () => {
        const renderContentInner = () => {
          // ifs in render functions are fine no matter what nesting level this is
          if (false) return;
          return <></>;
        };
        return <>{renderContentInner()}</>;
      };
      return <></>;
    }"#,
    r#"function Component() {
      return <>{hoisted()}</>;
      function hoisted() {
        return 'hoisted';
      }
    }"#,
    r#"function Component() {
      return <></>;
      const hoisted = 'hoisted';
    }"#,
    r#"function Component() {
      return <></>;
      class Hoisted {}
    }"#,
];
pub const COMPONENTS_RETURN_ONCE_INVALID: &[&str] = &[
    r#"function Component() {
        if (condition) {
          return <div />;
        };
        return <span />;
      }"#,
    r#"const Component = () => {
        if (condition) {
          return <div />;
        }
        return <span />;
      }"#,
    r#"const Component = () => {
        if (condition) {
          return <div />;
        }
        return <span />;
        function hoisted() {}
      }"#,
    r#"function Component() {
  return Math.random() > 0.5 ? <div>Big!</div> : <div>Small!</div>;
}"#,
    r#"function Component() {
  return Math.random() > 0.5 ? <div>Big!</div> : "Small!";
}"#,
    r#"function Component() {
  return Math.random() > 0.5 ? (
    <div>
      Big!
      No, really big!
    </div>
  ) : <div>Small!</div>;
}"#,
    r#"function Component(props) {
  return props.cond1 ? (
    <div>Condition 1</div>
  ) : Boolean(props.cond2) ? (
    <div>Not condition 1, but condition 2</div>
  ) : (
    <div>Neither condition 1 or 2</div>
  );
}"#,
    r#"function Component(props) {
  return !!props.cond && <div>Conditional</div>;
}"#,
    r#"function Component(props) {
  return props.primary || <div>{props.secondaryText}</div>;
}"#,
    r#"HOC(() => {
        if (condition) {
          return <div />;
        }
        return <div />;
      });"#,
];
pub const NO_ACCESSOR_AS_PROP_VALID: &[&str] = &[
    r#"import { createSignal } from "solid-js";
const [count] = createSignal(0);
let el = <div title={count()} />;"#,
    r#"import { createMemo } from "solid-js";
const label = createMemo(() => "hi");
let el = <input value={label()} />;"#,
    r#"import { createSignal } from "solid-js";
const [count, setCount] = createSignal(0);
let el = <button onClick={() => setCount(count() + 1)} ref={register} />;"#,
    r#"import { createSignal } from "solid-js";
const [count] = createSignal(0);
let el = <Counter value={count} />;"#,
    r#"import { createSignal } from "solid-js";
const [count] = createSignal(0);
let el = <my-element value={count} />;"#,
    r#"let el = <div title={title} />;"#,
    r#"let el = <div title={"hello"} tabindex={0} />;"#,
];
pub const NO_ACCESSOR_AS_PROP_INVALID: &[&str] = &[
    r#"import { createSignal } from "solid-js";
const [count] = createSignal(0);
let el = <div title={count} />;"#,
    r#"import { createMemo } from "solid-js";
const label = createMemo(() => "hi");
let el = <input value={label} />;"#,
    r#"const getTitle = () => "hello";
let el = <div title={getTitle} />;"#,
    r#"let el = <div title={() => "hello"} />;"#,
];
pub const NO_DESTRUCTURE_VALID: &[&str] = &[
    r#"let Component = props => <div />"#,
    r#"let Component = (props) => <div />"#,
    r#"let Component = (props) => { return <div />; }"#,
    r#"let Component = (props) => (<div />)"#,
    r#"let Component = props => null"#,
    r#"let Component = (props) => <div a={props.a} />"#,
    r#"import { splitProps } from "solid-js";
let Component = (props) => { 
      const [local, rest] = splitProps(props, ['a']);
      return <div a={local.a} b={rest.b} />;
    }"#,
    r#"let Component = props => {
      const { a } = someFunction();
      return <div a={a} />
    }"#,
    r#"let NotAComponent = ({ a }, more, params) => <div a={a} />"#,
    r#"let Component = props => {
      let inner = ({ a, ...rest }) => a;
      let a = inner({ a: 5 });
      return <div a={a} />;
    }"#,
    r#"
    // This one might be surprising, since we're clearly destructuring props!
    // But this will be caught as a reactive expression use outside of
    // a tracked scope, in the "solid/reactivity" rule. There's really 
    // nothing wrong with destructuring props in tracked scopes when done 
    // correctly, but catching it in the params covers the most common 
    // cases with good DX.
    let Component = props => {
      let { a } = props;
      return <div a={a} />;
    }"#,
    r#"let element = <div />"#,
    r#"let Component = (props) => <ul>{props.items.map(({ id, name }) => <li id={id}>{name}</li>)}</ul>;"#,
    r#"let rows = items.map(({ id }) => <tr id={id} />);"#,
    r#"let Component = (props) => <For each={props.items}>{({ id }) => <li id={id} />}</For>;"#,
    r#"let renderItem = ({ id, name }) => <li id={id}>{name}</li>;"#,
    r#"function renderRow({ cells }) { return <tr>{cells}</tr>; }"#,
    r#"let Component = (props: Props) => <div />;"#,
];
pub const NO_DESTRUCTURE_INVALID: &[&str] = &[
    r#"export const A = ({ user: { name } }) => <div>{name}</div>;"#,
    r#"export const A = ({ items: [first] }) => <div>{first}</div>;"#,
    r#"export const Outer = (props) => {
  const Inner = ({ label }) => <div>{label}: {props.title}</div>;
  return <Inner label="hi" />;
};"#,
    r#"export const C = ({ a }) => {
  const props = { b: 1 };
  return <div>{a}{props.b}</div>;
};"#,
    r#"export const C = ({ a }) => {
  const f = (props) => props.x + a;
  return <div>{f({ x: 1 })}</div>;
};"#,
    r#"export const D = ({ a, b = a }) => <div>{b}</div>;"#,
    r#"export const D = ({ a: x, b = x }) => <div>{b}</div>;"#,
    r#"export const P = ({ props }) => <div>{props}</div>;"#,
    r#"let Component = ({}) => <div />"#,
    r#"let Component = ({ a }) => <div a={a} />"#,
    r#"let Component = ({ a }) => (<div a={a} />)"#,
    r#"let Component = ({ a: A }) => <div a={A} />"#,
    r#"let Component = ({ 'a': A }) => <div a={A} />"#,
    r#"let Component = ({ ['a' + '']: a }) => <div a={a} />"#,
    r#"let Component = ({ ['a' + '']: a, b }) => <div a={a} b={b} />"#,
    r#"let Component = ({ a = 5 }) => <div a={a} />"#,
    r#"let Component = ({ a = 5 }) => (<div a={a} />)"#,
    r#"let Component = ({ a: A = 5 }) => <div a={A} />"#,
    r#"let Component = ({ 'a': A = 5 }) => <div a={A} />"#,
    r#"let Component = ({ ['a' + '']: a = 5 }) => <div a={a} />"#,
    r#"let Component = ({ ['a' + '']: a = 5, b = 10, c }) => <div a={a} b={b} c={c} />"#,
    r#"let Component = ({ a = 5 }) => { 
        return <div a={a} />; 
      }"#,
    r#"let Component = ({ a = 5 }) => { 
        various();
        statements();
        return <div a={a} />; 
      }"#,
    r#"let Component = ({ ...rest }) => <div a={rest.a} />"#,
    r#"let Component = ({ a, ...rest }) => <div a={a} />"#,
    r#"let Component = ({ a, ...rest }) => (<div a={a} />)"#,
    r#"let Component = ({ a, ...other }) => <div a={a} />"#,
    r#"let Component = ({ a, ...rest }) => <div a={a} b={rest.b} />"#,
    r#"let Component = ({ a: A, ...rest }) => <div a={A} />"#,
    r#"let Component = ({ 'a': A, ...rest }) => <div a={A} />"#,
    r#"let Component = ({ ['a' + '']: A, ...rest }) => <div a={A} />"#,
    r#"let Component = ({ ['a' + '']: A, ...rest }) => <div a={A} b={rest.b} />"#,
    r#"let Component = ({ a = 5, ...rest }) => { 
        return <div a={a} b={rest.b} />; 
      }"#,
    r#"let Component = ({ a = 5, ...rest }) => (<div a={a} b={rest.b} />)"#,
    r#"let Component = ({ ['a' + '']: A = 5, ...rest }) => <div a={A} b={rest.b} />"#,
    r#"let Component = ({ prop1, prop2 }: Props) => <div p1={prop1} p2={prop2} />;"#,
    r#"let Component = Memoize(({ a }) => <div a={a} />);"#,
    r#"export const Btn = ({ size = "md", ...rest }) => <button class={size} {...rest} />;"#,
    r#"export const Btn = ({ size = "md" }) => <button class={size} />;"#,
    r#"import { createSignal } from "solid-js";
export const Btn = ({ size, ...rest }) => <button class={size} {...rest} />;"#,
    r#"import { omit } from "solid-js";
export const Btn = ({ ...others }) => <button {...others} />;"#,
    r#"import "./styles.css";
export const Btn = ({ size = "md" }) => <button class={size} />;"#,
];
pub const NO_REACT_SPECIFIC_PROPS_VALID: &[&str] = &[
    r#"let el = <div>Hello world!</div>;"#,
    r#"let el = <div class="greeting">Hello world!</div>;"#,
    r#"let el = <div class={"greeting"}>Hello world!</div>;"#,
    r#"let el = <div many other attributes class="greeting">Hello world!</div>;"#,
    r#"let el = <label for="id">Hello world!</label>;"#,
    r#"let el = <label for="id">Hello world!</label>"#,
    r#"let el = <label for={"id"}>Hello world!</label>"#,
    r#"let el = <label many other attributes for="id">Hello world!</label>"#,
    r#"let el = <PascalComponent class="greeting" for="id" />"#,
    r#"let el = <PascalComponent key={item.id} />"#,
];
pub const NO_REACT_SPECIFIC_PROPS_INVALID: &[&str] = &[
    r#"let el = <div className="greeting">Hello world!</div>"#,
    r#"let el = <div className={"greeting"}>Hello world!</div>"#,
    r#"let el = <div className="greeting" />"#,
    r#"let el = <div many other attributes className="greeting">Hello world!</div>"#,
    r#"let el = <PascalComponent className="greeting">Hello world!</PascalComponent>"#,
    r#"let el = <label htmlFor="id">Hello world!</label>"#,
    r#"let el = <label htmlFor={"id"}>Hello world!</label>"#,
    r#"let el = <label many other attributes htmlFor="id">Hello world!</label>"#,
    r#"let el = <PascalComponent htmlFor="id">Hello world!</PascalComponent>"#,
    r#"let el = <div key={item.id} />"#,
];
pub const PREFER_FOR_VALID: &[&str] = &[
    r#"let Component = (props) => <ol><For each={props.data}>{d => <li>{d.text}</li>}</For></ol>;"#,
    r#"let abc = x.map(y => y + z);"#,
    r#"let Component = (props) => {
      let abc = x.map(y => y + z);
      return <div>Hello, world!</div>;
    }"#,
];
pub const PREFER_FOR_INVALID: &[&str] = &[
    r#"let Component = (props) => <ol>{props.data.map(d => <li>{d.text}</li>)}</ol>;"#,
    r#"let Component = (props) => <>{props.data.map(d => <li>{d.text}</li>)}</>;"#,
    r#"let Component = (props) => <ol>{props.data.map(d => <li key={d.id}>{d.text}</li>)}</ol>;"#,
    r#"
      function Component(props) {
        return <ol>{props.data.map(d => <li>{d.text}</li>)}</ol>;
      }"#,
    r#"
      function Component(props) {
        return <ol>{props.data?.map(d => <li>{d.text}</li>)}</ol>;
      }"#,
    r#"let Component = (props) => <ol>{props.data.map(() => <li />)}</ol>;"#,
    r#"let Component = (props) => <ol>{props.data.map((...args) => <li>{args[0].text}</li>)}</ol>;"#,
    r#"let Component = (props) => <ol>{props.data.map((item, i) => <li>{i}</li>)}</ol>;"#,
];
pub const REACTIVITY_VALID: &[&str] = &[
    r#"function MyComponent(props) {
      return <div>Hello {props.name}</div>;
    }
    let el = <MyComponent name="Solid" />;"#,
    r#"import { createSignal, createEffect } from "solid-js";
const [first, setFirst] = createSignal("JSON");
    const [last, setLast] = createSignal("Bourne");
    createEffect(() => console.log(`${first()} ${last()}`));"#,
    r#"let Component = props => {
      return <div>{props.value || "default"}</div>;
    };"#,
    r#"let Component = props => {
      const value = () => props.value || "default";
      return <div>{value()}</div>;
    };"#,
    r#"import { createMemo } from "solid-js";
let Component = props => {
      const value = createMemo(() => props.value || "default");
      return <div>{value()}</div>;
    };"#,
    r#"import { mergeProps } from "solid-js";
let Component = _props => {
      const props = mergeProps({ value: "default" }, _props);
      return <div>{props.value}</div>;
    };"#,
    r#"import { splitProps } from "solid-js";
let Component = _props => {
      const [foo, bar, baz] = splitProps(_props, ["foo"], ["bar"]);
      return <div>{foo.foo} {bar.bar} {baz.baz}</div>;
    }"#,
    r#"import { createSignal, createEffect, untrack } from "solid-js";
let Component = () => {
      const [a, setA] = createSignal(1);
      const [b, setB] = createSignal(1);
      createEffect(() => {
        console.log(a(), untrack(b));
      });
    }"#,
    r#"import { createSignal } from "solid-js";
function Component(props) {
      const [value, setValue] = createSignal();
      return <div class={props.class}>{value()}</div>;
    }"#,
    r#"import { createSignal, createEffect } from "solid-js";
function Component(props) {
      const [value, setValue] = createSignal();
      createEffect(() => console.log(value()));
      return <div class={props.class}>{value()}</div>;
    }"#,
    r#"import { createSignal, on } from "solid-js";
const [value, setValue] = createSignal();
    on(value, () => console.log('hello'));"#,
    r#"import { createSignal, on } from "solid-js";
const [value, setValue] = createSignal();
    on([value], () => console.log('hello'));"#,
    r#"function Component(props) {
      return <div {...props} />;
    }"#,
    r#"function Component(props) {
      return <div {...props.nestedProps} />;
    }"#,
    r#"import { createSignal } from "solid-js";
function Component() {
      const [signal, setSignal] = createSignal({});
      return <div {...signal()} />;
    }"#,
    r#"import { createSignal } from "solid-js";
let c = () => {
      const [signal] = createSignal();
      const d = () => {
        function e() { // <-- e becomes a derived signal
          signal();
        }
      } // <-- d never uses it
      d(); // <-- this is fine
    };"#,
    r#"import { createSignal, createEffect } from "solid-js";
const [signal] = createSignal();
    createEffect(() => console.log(signal()));"#,
    r#"import { createSignal, createMemo } from "solid-js";
const [signal] = createSignal();
    const memo = createMemo(() => signal());"#,
    r#"const el = <button onClick={() => toggleShow(!show())}>
      {show() ? "Hide" : "Show"}
    </button>"#,
    r#"import { createSignal, createEffect } from "solid-js";
const [count] = createSignal();
    createEffect(() => {
      (() => count())()
    })"#,
    r#"import { createSignal } from "solid-js";
const [count] = createSignal();
    const el = <div>{(() => count())()}</div>"#,
    r#"import { createSignal } from "solid-js";
const [count, setCount] = createSignal();
    const el = <button type="button" onClick={() => setCount(count() + 1)}>Increment</button>;"#,
    r#"const el = <div />"#,
    r#"import { createSignal, createEffect } from "solid-js";
const [signal] = createSignal();
    createEffect(() => {
      const owner = getOwner();
      runWithOwner(owner, () => console.log(signal()));
    });"#,
    r#"import { createSignal, createEffect } from "solid-js";
const [signal] = createSignal();
    createEffect(() => {
      runWithOwner(undefined, () => console.log(signal()));
    });"#,
    r#"import { createSignal, createEffect } from "solid-js";
const [signal] = createSignal();
    createEffect(() => {
      [1, 2].forEach(() => console.log(signal()));
    });"#,
    r#"import { createEffect } from "solid-js";
function Component(props) {
      createEffect(() => {
        [1, 2].forEach(() => console.log(props.foo));
      });
      return <div />;
    }"#,
    r#"import { createEffect } from "solid-js";
function Component(bleargh /* doesn't match props regex */) {
      createEffect(() => {
        [1, 2].forEach(() => console.log(bleargh.foo));
      });
      return <div />;
    }"#,
    r#"import { createSignal } from "solid-js";
const [signal] = createSignal(5);
    setTimeout(() => console.log(signal()), 500);
    setInterval(() => console.log(signal()), 600);
    setImmediate(() => console.log(signal()));
    requestAnimationFrame(() => console.log(signal()));
    requestIdleCallback(() => console.log(signal()));"#,
    r#"import { createSignal } from "solid-js";
const [signal] = createSignal(5);
    new IntersectionObserver(() => console.log(signal()));
    new MutationObserver(() => console.log(signal()));
    new PerformanceObserver(() => console.log(signal()));
    new ReportingObserver(() => console.log(signal()));
    new ResizeObserver(() => console.log(signal()));"#,
    r#"import { createSignal, onMount } from "solid-js";
const [photos, setPhotos] = createSignal([]);
    onMount(async () => {
      const res = await fetch("https://jsonplaceholder.typicode.com/photos?_limit=20");
      setPhotos(await res.json());
    });"#,
    r#"import { createSignal, on } from "solid-js";
const [a, setA] = createSignal(1);
    const [b] = createSignal(2);
    on(b, async () => { await delay(1000); setA(a() + 1) });"#,
    r#"const Component = (props) => {
      const localRef = () => props.ref;
      const composedRef1 = useComposedRefs(localRef);
      const composedRef2 = useComposedRefs(() => props.ref);
      const composedRef3 = createComposedRefs(localRef);
    }"#,
    r#"import { createSignal } from "solid-js";
function createFoo(v) {}
    const [bar, setBar] = createSignal();
    createFoo({ onBar: () => bar() });"#,
    r#"import { createSignal } from "solid-js";
function createFoo(v) {}
    const [bar, setBar] = createSignal();
    createFoo({ onBar() { bar() } });"#,
    r#"import { createSignal } from "solid-js";
function createFoo(v) {}
    const [bar, setBar] = createSignal();
    createFoo(bar);"#,
    r#"import { createSignal } from "solid-js";
function createFoo(v) {}
    const [bar, setBar] = createSignal();
    createFoo([bar]);"#,
    r#"import { createSignal } from "solid-js";
function createFoo(v) {}
      const [bar, setBar] = createSignal();
      createFoo({ onBar: () => bar() } as object);"#,
    r#"import { createSignal } from "solid-js";
const [bar, setBar] = createSignal();
    X.createFoo(() => bar());"#,
    r#"import { createSignal } from "solid-js";
const [bar, setBar] = createSignal();
    X . Yn. createFoo(() => bar());"#,
    r#"import { createSignal } from "solid-js";
function customQuery(v) {}
      const [signal, setSignal] = createSignal();
      customQuery(() => signal());"#,
    r#"import { createSignal } from "solid-js";
function watchQuery(v) {}
      const [signal, setSignal] = createSignal();
      watchQuery(() => signal());"#,
    r#"import { createSignal } from "solid-js";
function watchQuery(v) {}
      const [signal, setSignal] = createSignal();
      watchQuery(() => signal());"#,
    r#"import { createMemo } from "solid-js";
function Component(props) {
      const value = createMemo(() => {
        const { item } = props;
        return item;
      });
      return <div>{value()}</div>;
    }"#,
    r#"import { createEffect } from "solid-js";
function Component(props) {
      createEffect(() => {
        const { onChange } = props;
        onChange();
      });
      return <div />;
    }"#,
    r#"import { createResource } from "solid-js";
const [data] = createResource(async () => {
      const res = await fetch("/api");
      return res.json();
    });"#,
    r#"import { createResource } from "solid-js";
const [data] = createResource(async () => {
      const res = await fetch("/api");
      return res.json();
    }, { initialValue: [] });"#,
    r#"import { createResource } from "solid-js";
function Component(props) {
      const [data] = createResource(() => props.id, async (id) => {
        const res = await fetch("/api/" + id);
        return res.json();
      });
      return <div>{data()}</div>;
    }"#,
    r#"import { createSignal } from "solid-js";
function Component() {
      const [count, setCount] = createSignal(0);
      window.setTimeout(() => console.log(count()), 500);
      globalThis.setInterval(() => console.log(count()), 500);
      return <div />;
    }"#,
    r#"function Saver(props) {
      const commit = () => props.onSaved && props.onSaved();
      const saveThen = () => {
        save().then(() => commit());
      };
      const saveCatch = () => {
        save().catch(() => commit());
      };
      const saveFinally = () => {
        save().finally(() => commit());
      };
      return <>
        <button onClick={saveThen}>then</button>
        <button onClick={saveCatch}>catch</button>
        <button onClick={saveFinally}>finally</button>
      </>;
    }"#,
    r#"function Component(props) {
      const commit = () => props.onDone && props.onDone();
      const start = () => {
        load().then(commit, commit);
      };
      return <button onClick={start} />;
    }"#,
    r#"import { createMemo } from "solid-js";
function Draggable(props) {
      const options = createMemo(() => ({
        onDrag: props.onDrag ? (e) => props.onDrag(e) : undefined,
        onDragEnd: props.onDragEnd && ((e) => props.onDragEnd(e)),
        onDragStart: (e) => props.onDragStart(e),
      }));
      return <div data-draggable={!!options().onDrag} />;
    }"#,
    r#"import { createSignal, mergeProps } from "solid-js";
function Component(props) {
      const [dynamic, setDynamic] = createSignal({});
      const merged = mergeProps({ start: 0 }, () => ({ end: props.end, ...dynamic() }));
      return <div>{merged.end}</div>;
    }"#,
    r#"import { createSignal, createMemo } from "solid-js";
const [count, setCount] = createSignal(0);
    const double = createMemo(() => count() * 2);
    createCounter(double);"#,
    r#"import { createMemo } from "solid-js";
function createDouble(count) {
      return createMemo(() => count() * 2);
    }"#,
    r#"import { createMemo } from "solid-js";
const wrap = (fn) => createMemo(fn);"#,
    r#"import { createEffect } from "solid-js";
function Component(props) {
      createEffect(() => {
        doSomething(() => props.toggle);
      });
      return <div />;
    }"#,
    r#"import { createSignal } from "solid-js";
const [signal, setSignal] = createSignal(1);
    const element = document.getElementById("id");
    element.addEventListener("click", () => {
      console.log(signal());
    }, { once: true });"#,
    r#"import { createSignal } from "solid-js";
const {0: signal, 1: setSignal} = createSignal(1);
    const element = document.getElementById("id");
    element.onclick = () => {
      console.log(signal());
    };"#,
    r#"import { createSignal } from "solid-js";
const {'0': signal, '1': setSignal} = createSignal(1);
    const element = document.getElementById("id");
    element.onclick = () => {
      console.log(signal());
    };"#,
    r#"import { createSignal } from "solid-js";
const [signal, setSignal] = createSignal(1);
    const element = document.getElementById("id");
    element.onclick = () => {
      console.log(signal());
    };"#,
    r#"import { createSignal } from "solid-js";
function Component() {
      const [signal, setSignal] = createSignal(1);
      return <div onClick={() => console.log(signal())} />;
    }"#,
    r#"import { createSignal } from "solid-js";
function Component() {
      const [signal, setSignal] = createSignal(1);
      const handler = () => console.log(signal());
      return <div onClick={handler} />;
    }"#,
    r#"import { createSignal } from "solid-js";
function Component() {
      const [signal, setSignal] = createSignal(1);
      return <div onClick={signal} />;
    }"#,
    r#"import { createSignal } from "solid-js";
function Component() {
      const [signal, setSignal] = createSignal(1);
      return <div on:click={() => console.log(signal())} />;
    }"#,
    r#"function Component(props) {
      return <div onClick={e => props.onClick(e)} />;
    }"#,
    r#"const Parent = props => {
      return <Child onClick={props.onClick} />;
    }"#,
    r#"const Parent = props => {
      return <Child onClick={e => props.onClick(e)} />;
    }"#,
    r#"import { createSignal } from "solid-js";
const Component = props => {
      const [signal] = createSignal();
      return <SomeContext.Provider value={signal}>{props.children}</SomeContext.Provider>;
    }"#,
    r#"function Component(props) {
      const [count, setCount] = useSignal(props.initialCount);
      return <div>{count()}</div>;
    }"#,
    r#"function Component(props) {
      const {0: count, 1: setCount} = useSignal(props.initialCount);
      return <div>{count()}</div>;
    }"#,
    r#"function Component(props) {
      const [count, setCount] = useSignal(props.defaultCount);
      return <div>{count()}</div>;
    }"#,
    r#"import { createStore } from "solid-js";
const [state, setState] = createStore({
      firstName: 'Will',
      lastName: 'Smith',
      get fullName() {
        return state.firstName + " " + state.lastName;
      }
    });"#,
    r#"import { createStore } from "solid-js";
const {0: state, 1: setState} = createStore({
      firstName: 'Will',
      lastName: 'Smith',
      get fullName() {
        return state.firstName + " " + state.lastName;
      }
    });"#,
    r#"import { createSignal, untrack } from "solid-js";
const [signal] = createSignal(5);
    untrack(() => {
      console.log(signal());
    });"#,
    r#"import { createSignal, untrack } from "solid-js";
const [value, setValue] = createSignal();
    untrack(async () => {
      const result = await loadData();
      setValue(result);
      console.log(value());
    });"#,
    r#"import { createStore } from "solid-js";
class UIStore {
      constructor() {
        const [state, setState] = createStore({ init: false });
        this.state = state;
        this.setState = setState;
      }
    }"#,
    r#"import { createSignal } from "solid-js";
const Component = () => {
      const [state, setState] = makePersisted(createSignal(false));
      return <div onClick={() => setState(!state())}>{String(state())}</div>;
    };"#,
    r#"import { createSignal } from "solid-js";
registerSignal(makePersisted(createSignal(false)));"#,
    r#"function notAComponent(something) {
      console.log(something.a);
      return <div />;
    }"#,
    r#"css`color: ${props => props.color}`;"#,
    r#"html`<div>${props => props.name}</div>`;"#,
    r#"styled.css`color: ${props => props.color};`"#,
    r#"function Component() {
      let canvas;
      return <canvas ref={canvas} />;
    }"#,
    r#"function Component() {
      let canvas;
      return (
        <canvas ref={c => {
          canvas = c;
        }} />
      );
    }"#,
    r#"import { createSignal } from "solid-js";
function Component() {
      const [index] = createSignal(0);
      let canvas;
      return (
        <canvas ref={c => {
          index();
          canvas = c;
        }} />
      );
    }"#,
    r#"import { createSignal } from "solid-js";
function Component() {
      const [canvas, setCanvas] = createSignal();
      return <canvas ref={c => setCanvas(c)} />;
    }"#,
    r#"import { createStore, mapArray } from "solid-js";
function createCustomStore() {
      const [store, updateStore] = createStore({});

      return mapArray(
        // the first argument to mapArray is a tracked scope
        () => store.path.to.field,
        (item) => ({})
      );
    }"#,
    r#"import { createStore, indexArray } from "solid-js";
function createCustomStore() {
      const [store, updateStore] = createStore({});

      return indexArray(
        // the first argument to mapArray is a tracked scope
        () => store.path.to.field,
        (item) => ({})
      );
    }"#,
    r#"import { createMemo } from "solid-js";
const m = createMemo(() => 5) as Accessor<number>;"#,
    r#"import { createMemo } from "solid-js";
const m = createMemo(() => 5)!;"#,
    r#"import { createMemo } from "solid-js";
const m = createMemo(() => 5)! as Accessor<number>;"#,
    r#"import { createMemo } from "solid-js";
const m = createMemo(() => 5) satisfies Accessor<number>;"#,
    r#"import { createSignal } from "solid-js";
const [s] = createSignal('a' as string)"#,
    r#"createFoo('a' as string)"#,
    r#"function Component(props) {
      return (
        <div>{() => {
          console.log('hello');
          return props.greeting;
        }}</div>
      );
    }"#,
    r#"import { createSignal } from "solid-js";
const [signal, setSignal] = createSignal();
    let el = <Child foo={() => signal()}></Child>"#,
    r#"function Component(props) {
      const value = props.staticValue;
    }"#,
    r#"function Component() {
      const staticValue = () => props.value;
      const value = staticValue();
    }"#,
    r#"function Component(props) {
      const count$ = observable(() => props.count);
      return <div />;
    }"#,
    r#"import { createSignal } from "solid-js";
const [signal, setSignal] = createSignal(0);
    const value$ = observable(signal);"#,
    r#"let someHook;
    function Component(props) {
      return <div use:someHook={() => props.count} />;
    }"#,
    r#"function formObjectDispatch(formObject, action) {
      const { field } = action.payload;
      formObject.findIndex((props) => props.field === field);
      formObject.findIndex((props) => props.field === field);
    }"#,
    r#"import { createEffect, createStore, createProjection } from "solid-js";
function Component() {
      const [todos, setTodos] = createStore([]);
      const selected = createProjection(draft => {
        draft.count = todos.length;
      });
      createEffect(() => console.log(selected.count));
    }"#,
    r#"import { createOptimistic } from "solid-js";
function Component(props) {
      const [name, setName] = createOptimistic(() => props.name);
      return <div>{name()}</div>;
    }"#,
    r#"import { createOptimisticStore } from "solid-js";
function Component() {
      const [state, setState] = createOptimisticStore({ items: [] });
      return <div>{state.items.length}</div>;
    }"#,
    r#"import { merge } from "solid-js";
let Component = _props => {
      const props = merge({ value: "default" }, _props);
      return <div>{props.value}</div>;
    };"#,
    r#"import { omit } from "solid-js";
let Component = props => {
      const rest = omit(props, "value");
      return <div>{rest.other}</div>;
    };"#,
    r#"import { createSignal, createEffect } from "solid-js";
const [count, setCount] = createSignal(0);
    const [double, setDouble] = createSignal(() => count() * 2);
    createEffect(() => console.log(double()));"#,
    r#"import { createStore } from "solid-js";
function Component(props) {
      const [derived, setDerived] = createStore(draft => {
        draft.name = props.name;
      });
      return <div>{derived.name}</div>;
    }"#,
    r#"import { createSignal, createMemo } from "solid-js";
const [id, setId] = createSignal(1);
    const user = createMemo(async () => {
      const response = await fetch(`/api/users/${id()}`);
      return response.json();
    });"#,
    r#"import { createSignal, createMemo } from "solid-js";
const [id, setId] = createSignal(1);
    const [format, setFormat] = createSignal("json");
    const user = createMemo(async () => {
      const fmt = format();
      const response = await fetch("/api/users/" + id());
      return fmt === "json" ? response.json() : response.text();
    });"#,
    r#"import { createSignal } from "solid-js";
const [count, setCount] = createSignal(0);
    const el = <button onClick={async () => {
      await save();
      console.log(count());
    }} />;"#,
    r#"function Component(props) {
      const save = action(function* () {
        yield api.save();
        console.log(props.value);
      });
      return <button onClick={save}>Save</button>;
    }"#,
    r#"import { createSignal, createEffect } from "solid-js";
const [count, setCount] = createSignal(0);
    createEffect(() => count(), (value) => {
      console.log(value);
    });"#,
    r#"function Component(props) {
      const pending = isPending(() => props.user);
      return <div>{latest(() => props.user.name)}</div>;
    }"#,
    r#"import { createSignal } from "solid-js";
function Component() {
      const [count, setCount] = createSignal(0);
      onSettled(() => {
        console.log(count());
      });
    }"#,
    r#"import { createSignal, createEffect } from "solid-js";
function Component() {
      const [count, setCount] = createSignal(0);
      createEffect(() => {
        flush(() => console.log(count()));
      });
    }"#,
    r#"import { createSignal } from "solid-js";
    import { dynamic } from "@solidjs/web";
    function Component() {
      const [count, setCount] = createSignal(0);
      const Test = dynamic(() => test(count()));
      return <Test />;
    }"#,
    r#"import { createSignal } from "solid-js";
    import { dynamic } from "@solidjs/web";
    function Component() {
      const [count, setCount] = createSignal(0);
      const Test = dynamic(async () => test(count()));
      return <Test />;
    }"#,
    r#"import { createSignal } from "solid-js";
    import { dynamicComponent } from "@solidjs/web";
    function Component(props) {
      const [count, setCount] = createSignal(0);
      const Test = dynamicComponent(() => test(count(), props.view));
      return <Test />;
    }"#,
    r#"import { createSignal } from "solid-js";
    import { dynamicComponent as choose } from "@solidjs/web";
    function Component() {
      const [count, setCount] = createSignal(0);
      const Test = choose(() => test(count()));
      return <Test />;
    }"#,
    r#"import { createSignal } from "solid-js";
    import { dynamicComponent } from "@solidjs/web";
    function Component(props) {
      const [count, setCount] = createSignal(0);
      const Test = dynamicComponent(async () => {
        const value = count();
        const view = props.view;
        await tick();
        return test(value, view);
      });
      return <Test />;
    }"#,
    r#"import { createDeferred, createSignal } from "solid-js";
    function Component() {
      const [id] = createSignal(1);
      const deferred = createDeferred(async () => (await fetch(`/x/${id()}`)).text());
      return <p>{deferred()}</p>;
    }"#,
    r#"import { createSignal, until } from "solid-js";
    function Component() {
      const [count] = createSignal(0);
      const ready = until(() => count() > 3);
      ready.then(() => console.log("ready"));
      return <p>{count()}</p>;
    }"#,
    r#"import { createSignal, onFlush } from "solid-js";
    function Component() {
      const [count] = createSignal(0);
      onFlush(() => {
        document.title = String(count());
      });
      return <p>{count()}</p>;
    }"#,
    r#"// Requires settings.solid.moduleSources: ["my-solid-renderer"].
      import { createSignal } from "solid-js";
      import { dynamicComponent } from "my-solid-renderer";
      function Component() {
        const [count, setCount] = createSignal(0);
        const Test = dynamicComponent(() => test(count()));
        return <Test />;
      }"#,
    r#"import { createSignal } from "solid-js";
const [count, setCount] = createSignal(5);
    const items = repeat(() => count(), (index) => index * 2);"#,
    r#"function Component(props) {
      const save = action(async () => {
        await postData(props.data);
      });
      return <button onClick={save}>Save</button>;
    }"#,
    r#"function Component(props) {
      return (
        <For each={props.items} keyed={false}>
          {(item, index) => <div data-index={index}>{item()}</div>}
        </For>
      );
    }"#,
    r#"function Component(props) {
      return (
        <For each={props.items} keyed={item => item.id}>
          {(item, index) => <div data-index={index()}>{item().name}</div>}
        </For>
      );
    }"#,
    r#"function Component(props) {
      return (
        <For each={props.items} keyed>
          {(item, index) => <div data-index={index()}>{item.name}</div>}
        </For>
      );
    }"#,
    r#"import { createSignal } from "solid-js";
const [items, setItems] = createSignal([]);
    function useCartTotal() {
      return () => items().reduce((sum, item) => sum + item.price, 0);
    }"#,
    r#"import { createSignal } from "solid-js";
const [count, setCount] = createSignal(0);
    const useDouble = () => () => count() * 2;"#,
    r#"import { createSignal } from "solid-js";
const [count, setCount] = createSignal(0);
    function useCounter() {
      return function current() { return count(); };
    }"#,
    r#"import { createSignal } from "solid-js";
const [items, setItems] = createSignal([]);
    function useTotal() {
      const initialItems = items();
      return () => initialItems.length;
    }"#,
    r#"import { createSignal } from "solid-js";
const [items, setItems] = createSignal([]);
    function useTotal() {
      const list = items();
      console.log(list);
      return () => items().length;
    }"#,
    r#"import { createSignal, createMemo } from "solid-js";
const ITEMS = ["alpha", "beta", "gamma"];
    function Filtered() {
      const [query, setQuery] = createSignal("");
      const matches = createMemo(() => {
        const q = query().toUpperCase();
        return ITEMS.filter((item) => item.toUpperCase().includes(q));
      });
      return <div>{matches().length}</div>;
    }"#,
    r#"import { createSignal, createEffect } from "solid-js";
const ITEMS = ["alpha", "beta"];
    function Component() {
      const [query, setQuery] = createSignal("");
      createEffect(() => {
        const q = query();
        console.log(ITEMS.some((item) => item === q));
      });
      return <div />;
    }"#,
    r#"import { createSignal } from "solid-js";
const [count, setCount] = createSignal(0);
    function useLabel() {
      const value = count();
      return (() => "count: " + value)();
    }"#,
    r#"import { createMemo, createSignal } from "solid-js";
    const [n] = createSignal(1);
    const block = createMemo(() => {
      const total = n();
      const share = (v) => v / total;
      return share(2);
    });"#,
    r#"import { createMemo, createSignal } from "solid-js";
    const [n] = createSignal(1);
    const fromLength = createMemo(() => Array.from({ length: 3 }, (_, i) => i * n()));"#,
    r#"import { createMemo, createSignal } from "solid-js";
    const [n] = createSignal(1);
    const items = [1, 2, 3];
    const scaled = createMemo(() => {
      const total = n();
      const scale = (v) => v * total;
      return items.map(scale);
    });"#,
];
pub const REACTIVITY_INVALID: &[&str] = &[
    r#"import { createSignal } from "solid-js";

      const Component = () => {
        const [signal] = createSignal(5);
        console.log(signal());
        return null;
      }"#,
    r#"import { createSignal } from "solid-js";

      const Component = () => {
        const [signal] = createSignal(5);
        console.log(signal());
        return <div>{signal()}</div>
      }"#,
    r#"
      const Component = props => {
        const value = props.value;
        return <div>{value()}</div>;
      }"#,
    r#"
      import { createSignal } from "my-solid-renderer";
      const Component = () => {
        const [count] = createSignal(0);
        const doubled = count() * 2;
        return <div>{doubled}</div>;
      };"#,
    r#"import { createMemo } from "solid-js";

      const Component = props => {
        const { value: valueProp } = props;
        const value = createMemo(() => valueProp || "default");
        return <div>{value()}</div>;
      };"#,
    r#"import { createMemo } from "solid-js";

      const Component = props => {
        const valueProp = props.value;
        const value = createMemo(() => valueProp || "default");
        return <div>{value()}</div>;
      };"#,
    r#"import { createSignal } from "solid-js";

      const Component = props => {
        const [value] = createSignal(props.value);
      }"#,
    r#"
      const Component = props => {
        const derived = () => props.value;
        const oops = derived();
        return <div>{oops}</div>;
      }"#,
    r#"
      function Component(something) {
        console.log(something.a);
        return <div />;
      }"#,
    r#"import { createSignal } from "solid-js";

      const Component = () => {
        const [signal] = createSignal();
        const d = () => { // <-- d becomes a derived signal
          signal();
        }
        d(); // not ok
      }"#,
    r#"import { createSignal } from "solid-js";

      const Component = () => {
        const [signal] = createSignal();
        function d() { // <-- d becomes a derived signal
          signal();
        }
        d(); // not ok
      }"#,
    r#"import { createSignal } from "solid-js";

      const Component = () => {
        const [signal] = createSignal();
        const d = () => { // <-- d becomes a derived signal
          const e = () => { // <-- e becomes a derived signal
            signal();
          }
          e();
        }
        d(); // not ok
      }"#,
    r#"import { createSignal } from "solid-js";

      const Component = () => {
        const [signal1] = createSignal();
        const d = () => { // <-- d becomes a derived signal
          const [signal2] = createSignal();
          const e = () => { // <-- e becomes a derived signal
            signal1();
            signal2();
          }
          e(); // not ok, signal2 is in scope
        }
      }"#,
    r#"import { createSignal } from "solid-js";

      const Component = () => {
        const [signal] = createSignal();
        const foo = () => { // foo becomes a derived signal
          signal();
        }
        const bar = () => { // bar becomes a derived signal
          foo();
        }
        bar(); // not ok
      }"#,
    r#"import { createSignal } from "solid-js";

      const Component = () => {
        createSignal();
      }"#,
    r#"import { createSignal } from "solid-js";

      const Component = () => {
        const [, setSignal] = createSignal();
      }"#,
    r#"import { createSignal } from "solid-js";

      const Component = () => {
        const {2: signal, 3: setSignal} = createSignal();
      }"#,
    r#"import { createMemo } from "solid-js";

      const Component = () => {
        createMemo(() => 5);
      }"#,
    r#"import { createSignal } from "solid-js";

      const Component = () => {
        const [signal] = createSignal();
        return <div>{signal}</div>
      }"#,
    r#"import { createMemo } from "solid-js";

      const Component = () => {
        const memo = createMemo(() => 5);
        return <div>{memo}</div>
      }"#,
    r#"import { createSignal } from "solid-js";

      const Component = () => {
        const [signal] = createSignal();
        return <button type={signal}>Button</button>
      }"#,
    r#"import { createSignal, createMemo } from "solid-js";

      const Component = () => {
        const [signal] = createSignal("world");
        const memo = createMemo(() => "hello " + signal)
      }"#,
    r#"import { createSignal, createMemo } from "solid-js";

      const Component = () => {
        const [signal] = createSignal("world");
        const memo = createMemo(() => `hello ${signal}`)
      }"#,
    r#"import { createSignal, createMemo } from "solid-js";

      const Component = () => {
        const [signal] = createSignal(5);
        const memo = createMemo(() => -signal)
      }"#,
    r#"import { createSignal, createMemo } from "solid-js";

      const Component = (props) => {
        const [signal] = createSignal(5);
        const memo = createMemo(() => props.array[signal])
      }"#,
    r#"
      const Component = props => {
        return <div onClick={props.onClick} />;
      }"#,
    r#"import { createEffect } from "solid-js";

      const Component = props => {
        createEffect(props.theEffect);
      }"#,
    r#"
      const Component = props => {
        return <SomeContext.Provider value={props.value}>{props.children}</SomeContext.Provider>;
      }"#,
    r#"
      const Component = props => {
        return <SomeProvider value={props.value}>{props.children}</SomeProvider>;
      }"#,
    r#"import { createSignal } from "solid-js";

      const Component = props => {
        const [signal] = createSignal();
        return <SomeContext.Provider value={signal()} someOtherProp={props.foo}>{props.children}</SomeContext.Provider>;
      }"#,
    r#"
      const MyContext = createContext();
      const Component = props => {
        return <MyContext value={props.value}>{props.children}</MyContext>;
      }"#,
    r#"import { createSignal, createEffect } from "solid-js";

      const owner = getOwner();
      const [signal] = createSignal();
      createEffect(() => runWithOwner(owner, () => console.log(signal())));"#,
    r#"import { createSignal, createEffect } from "solid-js";

      function Component() {
        const owner = getOwner();
        const [signal] = createSignal();
        createEffect(() => runWithOwner(owner, () => console.log(signal())));
      }"#,
    r#"
      function Component(props) {
        const style = props.big ? () => ({ fontSize: props.size }) : undefined;
        return <div style={style && style()} />;
      }"#,
    r#"
      import { createSignal } from "solid-js";
      import { dynamic } from "some-lib";
      function Component() {
        const [count, setCount] = createSignal(0);
        const Test = dynamic(() => test(count()));
        return <Test />;
      }"#,
    r#"
      import { createSignal } from "solid-js";
      import { dynamicComponent } from "some-lib";
      function Component() {
        const [count, setCount] = createSignal(0);
        const Test = dynamicComponent(() => test(count()));
        return <Test />;
      }"#,
    r#"import { createSignal, createEffect } from "solid-js";

      const [count, setCount] = createSignal(0);
      createEffect(async () => {
        await Promise.resolve();
        console.log(count());
      });"#,
    r#"import { createSignal, createEffect } from "solid-js";

      const [photos, setPhotos] = createSignal([]);
      createEffect(async () => {
        const res = await fetch("https://jsonplaceholder.typicode.com/photos?_limit=20");
        setPhotos(await res.json());
      });"#,
    r#"import { createSignal } from "solid-js";

      const [signal] = createSignal("red");
      css`color: ${signal}`;"#,
    r#"import { createSignal } from "solid-js";

      const [signal] = createSignal("red");
      const f = () => signal();
      css`color: ${f}`;"#,
    r#"import { createStore, mapArray } from "solid-js";

      function createCustomStore() {
        const [store, updateStore] = createStore({});
        return mapArray(
          [],
          (item) => store.path.to.field
        );
      }"#,
    r#"import { createSignal, mapArray } from "solid-js";

      const [array] = createSignal([]);
      const result = mapArray(array, (item, i) => {
        i()
      });"#,
    r#"import { createSignal, indexArray } from "solid-js";

      const [array] = createSignal([]);
      const result = indexArray(array, (item) => {
        item()
      });"#,
    r#"import { createSignal } from "solid-js";

      const [signal] = createSignal();
      let el = <Component staticProp={signal()} />;"#,
    r#"import { createSignal } from "solid-js";

      const [signal] = createSignal(0);
      useExample(signal())"#,
    r#"import { createSignal } from "solid-js";

      const [signal] = createSignal(0);
      useExample([signal()])"#,
    r#"import { createSignal } from "solid-js";

      const [signal] = createSignal(0);
      useExample({ value: signal() })"#,
    r#"import { createSignal } from "solid-js";

      const [signal] = createSignal(0);
      useExample((() => signal())())"#,
    r#"import { merge } from "solid-js";

      const Component = _props => {
        const props = merge({ value: "default" }, _props);
        const value = props.value;
        return <div>{value}</div>;
      };"#,
    r#"import { omit } from "solid-js";

      const Component = props => {
        const rest = omit(props, "value");
        console.log(rest.other);
        return null;
      };"#,
    r#"import { createProjection } from "solid-js";

      const Component = () => {
        const projected = createProjection(draft => {});
        console.log(projected.value);
        return null;
      };"#,
    r#"import { createOptimistic } from "solid-js";

      const Component = () => {
        const [value, setValue] = createOptimistic(0);
        console.log(value());
        return null;
      };"#,
    r#"import { createOptimisticStore } from "solid-js";

      const Component = () => {
        const [state, setState] = createOptimisticStore({});
        console.log(state.value);
        return null;
      };"#,
    r#"import { createSignal, createMemo } from "solid-js";

      const [id, setId] = createSignal(1);
      const user = createMemo(async () => {
        const response = await fetch("/api/users");
        return response.json() + id();
      });"#,
    r#"import { createMemo } from "solid-js";

      function Component(props) {
        const data = createMemo(async () => {
          const response = await fetch("/api");
          return response.json() + props.suffix;
        });
        return <div>{data()}</div>;
      }"#,
    r#"
      import { createSignal } from "solid-js";
      import { dynamic } from "@solidjs/web";
      const [count, setCount] = createSignal(1);
      const Test = dynamic(async () => {
        await tick();
        return test(count());
      });"#,
    r#"
      import { createSignal } from "solid-js";
      import { dynamicComponent } from "@solidjs/web";
      const [count, setCount] = createSignal(1);
      const Test = dynamicComponent(async () => {
        await tick();
        return test(count());
      });"#,
    r#"
      import { dynamicComponent as choose } from "@solidjs/web";
      function Component(props) {
        const Test = choose(async () => {
          await tick();
          return props.view;
        });
        return <Test />;
      }"#,
    r#"import { createSignal } from "solid-js";

      const [count, setCount] = createSignal(1);
      const [derived, setDerived] = createSignal(async () => {
        await tick();
        return count() * 2;
      });"#,
    r#"import { createSignal, createMemo } from "solid-js";

      const [urls, setUrls] = createSignal([]);
      const [weight, setWeight] = createSignal(1);
      const total = createMemo(async () => {
        let sum = 0;
        for (const url of urls()) {
          sum += (await fetch(url)).size * weight();
        }
        return sum;
      });"#,
    r#"import { createSignal } from "solid-js";

      const [items, setItems] = createSignal([]);
      function useCartTotal() {
        const list = items();
        return () => list.reduce((sum, item) => sum + item.price, 0);
      }"#,
    r#"import { createSignal } from "solid-js";

      const [items, setItems] = createSignal([]);
      function useCount() {
        const total = items().length;
        return () => total;
      }"#,
    r#"import { createSignal } from "solid-js";

      const [theme, setTheme] = createSignal("dark");
      function Component() {
        const current = theme();
        return <button onClick={() => console.log(current)}>theme</button>;
      }"#,
    r#"import { createSignal } from "solid-js";

      const [count, setCount] = createSignal(0);
      const useStale = () => {
        const value = count();
        return () => value + 1;
      };"#,
    r#"import { createSignal } from "solid-js";

      const [n] = createSignal(1);
      const Component = () => {
        const current = n();
        const onClick = () => console.log(current);
        return <button onClick={onClick}>x</button>;
      };"#,
    r#"import { createSignal } from "solid-js";

      const [n] = createSignal(1);
      const Component = () => {
        const current = n();
        function onClick() {
          console.log(current);
        }
        return <button onClick={onClick}>x</button>;
      };"#,
    r#"import { createSignal } from "solid-js";

      const [n] = createSignal(1);
      function Component() {
        const current = n();
        const onClick = () => console.log(current);
        return <button onClick={onClick}>x</button>;
      }"#,
    r#"import { createSignal, createMemo } from "solid-js";

      const [n] = createSignal(1);
      const total = createMemo(() => {
        const value = n();
        const read = () => value;
        return read;
      });"#,
    r#"import { createSignal } from "solid-js";

      const [count, setCount] = createSignal(0);
      function useStale() {
        const value = count();
        return () => value + 1;
      }"#,
    r#"import { createSignal, createResource } from "solid-js";

      const [id, setId] = createSignal(1);
      const [data] = createResource(async () => id(), async (v) => fetch("/api/" + v));"#,
    r#"
      function Component(props) {
        const { item } = props;
        return <div>{item}</div>;
      }"#,
];

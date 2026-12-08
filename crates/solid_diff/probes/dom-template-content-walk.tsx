// #286: an element inside a `<template>` element. The parser puts a template's children in its
// inert `content`, so the walk `_el$.firstChild` the official compiler (Babel plugin 2.0.3 and
// 2.0.4, `@solidjs/compiler` 2.0.4) emits finds `null`, and the client build throws on the
// first property set, insert or event (`Cannot set properties of null`). This compiler emits
// the same walk: the same throw. SSR and hydration render the markup.
export const Static = () => (
  <template>
    <div innerHTML="<b>x</b>">
      <i>kid</i>
    </div>
  </template>
);

export const Dynamic = (props) => (
  <template>
    <div innerHTML={props.html} />
  </template>
);

export const Inserted = (props) => (
  <template>
    <span>{props.x}</span>
  </template>
);

export const Plain = () => (
  <template>
    <p class="a">static</p>
  </template>
);

export default function App() {
  return <main><Plain /><Dynamic html="<i>c</i>" /></main>;
}

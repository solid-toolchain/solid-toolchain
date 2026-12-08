// #386 (corpus audit P1): prefer-for where the list reads nothing reactive: a const list's item member, a
// namespace import, a const made by a call, a plain module object's member. ark toc examples,
// platform/dev, kobalte stories, kitchen-sink.
import { For } from "solid-js";
import * as platform from "./platform-ns";
const items = [{ v: "a", lines: 2 }, { v: "b", lines: 3 }];
const sections = ["Intro", "Details"].map((label) => ({ label }));
export function Toc() {
  return (
    <div>
      {items.map((item) => (
        <section><For each={Array.from({ length: item.lines })}>{() => <div class="line" />}</For></section>
      ))}
      <ul><For each={Object.entries(platform)}>{([name, value]) => <li class={value ? "y" : "n"}>{name}</li>}</For></ul>
      <For each={sections}>{({ label }) => <p>{label}</p>}</For>
      {([["/", "Home"], ...(auth.status === "loggedOut" ? [["/login", "Login"]] : [])] as const).map(([to, label]) => {
        return <a href={to}>{label}</a>;
      })}
      <button onClick={() => auth.login()}>login</button>
    </div>
  );
}

interface Auth { status: "loggedOut" | "loggedIn"; login: () => void }
const auth: Auth = { status: "loggedOut", login: () => { auth.status = "loggedIn"; } };

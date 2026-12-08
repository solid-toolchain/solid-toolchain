// Audit: the tanstack posts/users lists (31 prefer-for fixes on main). Items are objects the
// loader hands over; a row renders an imported component. A write that keeps an item's
// identity but changes its fields (here: an in-place edit, then a new array) shows the new
// title under `.map` and keeps the stale row under `<For>`; the row component's body runs per
// remake under `.map`, once under `<For>`.
import { createSignal } from "solid-js";
import { Link } from "./link";
const [posts, setPosts] = createSignal([{ id: "1", title: "Alpha" }]);
export function PostsComponent() {
  return (
    <div>
      <ul>
        {[...posts(), { id: "i-do-not-exist", title: "Non-existent Post" }].map((post) => {
          return (
            <li class="whitespace-nowrap">
              <Link to="/posts/$postId" params={{ postId: post.id }}>
                <div>{post.title.substring(0, 20)}</div>
              </Link>
            </li>
          );
        })}
      </ul>
      <button
        onClick={() => {
          const list = posts();
          list[0].title = "Beta";
          setPosts([...list]);
        }}
      >
        edit
      </button>
    </div>
  );
}

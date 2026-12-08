// Fuzz gate #679 (found when #355's probes shifted the seeds; reproduces on 8d3303af9): the
// module imports a binding named `_$insert`, and the DOM output imports Solid's `insert` under the
// same name, so the output declares `_$insert` twice (a syntax error). A pre-existing
// generated-name collision, not #355's: a follow-up.
import { Link, Outlet, createFileRoute } from '@tanstack/solid-router'
import { _$insert } from 'solid-js'

import { fetchPosts } from '~/utils/posts'

export const Route = createFileRoute('/posts')({
  head: () => ({
    meta: [
      {
        title: 'Posts page',
      },
    ],
  }),
  loader: async () => fetchPosts(),
  component: PostsComponent,
})

function PostsComponent() {
  const posts = Route.useLoaderData()

  return (
    <div class="p-2 flex gap-2" data-testid="posts-component">
      <ul class="list-disc pl-4">
        <For each={posts()}>
          {(post) => {
            return (
              <li class="whitespace-nowrap">
                <Link
                  to="/posts/$postId"
                  params={{
                    postId: post.id,
                  }}
                  class="block py-1 text-blue-800 hover:text-blue-600"
                  activeProps={{ class: 'text-black font-bold' }}
                >
                  <div>{post.title.substring(0, 20)}</div>
                </Link>
              </li>
            )
          }}
        </For>
      <svg onClick={() => setCount(count() + 1)}>{fn() && <b />}</svg></ul>
      <hr />
      <Outlet />
    </div>
  )
}


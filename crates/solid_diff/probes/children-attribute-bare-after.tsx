// #355: a bare `children` after a valued one. Ours renders the valued one's child in every mode;
// the official compiler 2.0.3 renders it in its DOM build and nothing in its SSR build (a
// hydration mismatch inside official).
export const bare = <div children={<i>child</i>} children />;

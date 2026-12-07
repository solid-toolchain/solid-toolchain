// Server functions in JavaScript: the pass registers each body on the server.
export function rename(title) {
  "use server";
  return title + "!";
}

export async function pageTitle() {
  "use server";
  return document.title;
}

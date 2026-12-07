// Server functions: a body the client never runs.
export function saveTitle(title: string) {
  "use server";
  return document.title + title;
}

export async function loadCount() {
  "use server";
  return window.localStorage.length;
}

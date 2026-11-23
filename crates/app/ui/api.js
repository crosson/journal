// The only file that talks to the daemon. Each call matches a command in
// crates/app/src/commands.rs. IDs are hex text.

const tauri = window.__TAURI__;

function call(name, args) {
  return tauri.core.invoke(name, args);
}

export const journals = () => call("journals");
export const openJournal = (id) => call("open_journal", { id });
export const topics = () => call("topics");
export const posts = (topic, start) => call("posts", { topic, start });
export const post = (id) => call("post", { id });
export const comments = (post, start) => call("comments", { post, start });
export const comment = (id) => call("comment", { id });
export const reveal = (id) => call("reveal", { id });
export const sort = () => call("sort");
export const setSort = (sort) => call("set_sort", { sort });
export const setDrawer = (id, open) => call("set_drawer", { id, open });
export const markRead = (post, lastActivity) =>
  call("mark_read", { post, lastActivity });

// Calls `handle(journalId)` each time a journal changes.
export function onJournalChanged(handle) {
  return tauri.event.listen("journal-changed", (event) => handle(event.payload));
}

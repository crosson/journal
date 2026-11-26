// Shared by the drawing modules. main.js fills these in once at start.

export const hooks = {
  // Show what went wrong.
  report: () => {},
  // Load everything again and redraw.
  refresh: async () => {},
  // Redraw one topic in place.
  drawTopic: () => {},
  // Close an open post from its bottom, keeping your place.
  closePost: () => {},
  // Open a post and start editing it.
  editPost: async () => {},
  // Open a post and quote it in your comment.
  quotePost: async () => {},
  // Show someone's page, and go back to the topics.
  openPerson: () => {},
  closePerson: () => {},
  // Go to a post in its topic, open.
  showPost: async () => {},
  // Open a journal by id (a promise).
  openJournal: async () => {},
  // Show the journals you put away, and go back.
  openPutAway: () => {},
  closePutAway: () => {},
  // Open the wizard to start a journal, or the page to join one.
  startJournal: () => {},
  joinJournal: () => {},
  // Fork the open journal.
  forkJournal: () => {},
  // Show the search page, and go back to the topics.
  openSearch: () => {},
  closeSearch: () => {},
  // Show your notifications, and go back to the topics.
  openNotices: () => {},
  closeNotices: () => {},
  // Show the mods' waiting page, and go back to the topics.
  openWaiting: () => {},
  closeWaiting: () => {},
  // Show the journal's info page, and go back to the topics.
  openInfo: () => {},
  closeInfo: () => {},
  // Show the page for running the journal, redraw it, and go back.
  openManage: () => {},
  refreshManage: () => {},
  closeManage: () => {},
};

// Run a click's work; show what went wrong, if anything.
export function act(work) {
  Promise.resolve(work).catch((error) => hooks.report(error));
}

// Run a write, then show the result at once rather than waiting for the
// change alert.
export function write(work) {
  act(Promise.resolve(work).then(() => hooks.refresh()));
}

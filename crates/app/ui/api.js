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
export const comments = (post, start, newest = false) => call("comments", { post, start, newest });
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

// Search the open journal. `order` is "best" or "newest".
// Resolves to { results, more }.
export const search = (text, order, start) => call("search", { text, order, start });

// Who you are here, and what you may do.
export const you = () => call("you");
export const starred = (post) => call("starred", { post });

// Writing. Each returns the new entry's ID. `mentions` are identity IDs;
// `@[n]` in the text is the n-th (SPEC §12.1).
export const newPost = (topic, title, text, mentions = []) =>
  call("new_post", { topic, title, text, mentions });
export const addComment = (post, text, quotes, mentions = []) =>
  call("add_comment", { post, text, quotes, mentions });
// `title` is null for comments.
export const edit = (target, title, text, mentions = []) =>
  call("edit", { target, title, text, mentions });
export const remove = (target) => call("delete", { target });
export const star = (post, on) => call("star", { post, on });

// Mod actions. `reason` is spam, off_topic, rules, or other; null undoes.
export const hide = (target, reason) => call("hide", { target, reason });
export const unhide = (target) => call("unhide", { target });
export const pin = (post, reason) => call("pin", { post, reason });
export const lock = (post, reason) => call("lock", { post, reason });

// People: their page and posts here, and your petnames for them.
export const petnames = () => call("petnames");
// Resolves to null when saved, or a free name to offer if it was taken.
export const setPetname = (id, name) => call("set_petname", { id, name });
export const removePetname = (id) => call("remove_petname", { id });
export const person = (id) => call("person", { id });
export const postsBy = (id, start) => call("posts_by", { id, start });
// What people say about themselves: id -> { display_name, bio }.
// Everyone's display names and bios. Pass the stamp you have; `profiles`
// comes back null when nothing changed. Resolves to { stamp, profiles }.
export const profiles = (since) => call("profiles", { since: since ?? null });

// Notifications (SPEC §12.1).
// Resolves to { notices, unseen, level }; each notice has `seen`.
export const notices = () => call("notices");
export const markNoticesSeen = () => call("mark_notices_seen");
export const setWatch = (post, on) => call("set_watch", { post, on });
// "all", "replies_and_mentions", or "none".
export const setNotifyLevel = (level) => call("set_notify_level", { level });

// Your seed (SPEC §4.1): "none", "plain", or "sealed".
export const seedState = () => call("seed_state");
export const newSeedWords = () => call("new_seed_words");
export const saveSeed = (words, passphrase) => call("save_seed", { words, passphrase });

// Import an identity made on a website (SPEC §4.4): fetch the journal,
// find who the words made, then import and lock the seed.
export const importFetch = (link) => call("import_fetch", { link });
export const importFind = (journal, words) => call("import_find", { journal, words });
export const importFinish = (journal, words, passphrase, keep) =>
  call("import_finish", { journal, words, passphrase, keep });
export const protectSeed = (passphrase) => call("protect_seed", { passphrase });
// Your 24 words again, to back them up. Needs your passphrase.
export const seedWords = (passphrase) => call("seed_words", { passphrase });

// The name others see next to your sigil in the open journal, and a bio.
export const setMyName = (name, bio, passphrase) =>
  call("set_my_name", { name, bio, passphrase });

// Forgot your passphrase: your 24 words and a new passphrase.
export const resetPassphrase = (words, passphrase) =>
  call("reset_passphrase", { words, passphrase });

// Join a journal (SPEC §6.6). `via` and `folder` may be empty or null.
// Resolves to { journal, member }.
export const joinJournal = (link, passphrase, via, folder) =>
  call("join_journal", { link, passphrase, via, folder });

// Fork the open journal (SPEC §7.4). Resolves to { journal, link }.
export const members = () => call("members");
export const forkJournal = (parent, name, isPrivate, coAdmins, keepMods) =>
  call("fork_journal", { parent, name, private: isPrivate, coAdmins, keepMods });

// Start a journal (SPEC §6.8). Resolves to { journal, invite }.
export const createJournal = (plan, passphrase) =>
  call("create_journal", { plan, passphrase });

// What sync is doing with the open journal, for the status bar.
// Resolves to { state, ... }; see crates/daemon/src/sync_status.rs.
export const syncState = () => call("sync_state");

// Mods: let a held post or comment show, or a member off probation.
export const approve = (target) => call("approve", { target });
// What waits for a mod. Resolves to { items, more, probation }.
export const waiting = () => call("waiting");

// Your devices in the open journal, this one first.
export const devices = () => call("devices");
// A fresh year for this device's cert. Needs your passphrase.
export const renewDevice = (passphrase) => call("renew_device", { passphrase });
// What a pasted pair code would pair. Signs nothing.
export const previewPair = (code) => call("preview_pair", { code });
// Let that browser post as you for 30 days. Needs your passphrase.
export const pairBrowser = (code, passphrase) => call("pair_browser", { code, passphrase });
// Turn off one of your devices. Needs your passphrase.
export const turnOffDevice = (cert, passphrase) => call("turn_off_device", { cert, passphrase });
export const changePassphrase = (old, next) => call("change_passphrase", { old, new: next });

// The open journal's info page.
export const journalInfo = () => call("journal_info");
export const imagePolicy = () => call("image_policy");
// Links in posts: check one (resolves to { url, host }, the domain in
// punycode), then open it in the browser once you say yes.
export const checkLink = (url) => call("check_link", { url });
export const openLink = (url) => call("open_link", { url });
export const checkImage = (url) => call("check_image", { url });
export const renderImage = (url, hash, requestId) =>
  call("render_image", { url, hash, requestId });
export const cancelImage = (requestId) => call("cancel_image", { requestId });
// Members whose names start with `query`, for the "@" picker. People in
// `post` (an ID, or null) come first. At most 8, as { id, name, sigil }.
export const findMembers = (query, post) => call("find_members", { query, post });
// Personal hide and mute, only on this computer (SPEC §9.5).
// Resolves to { people: [{ id, name, sigil }], posts: [{ id, title }] }.
export const mutes = () => call("mutes");
export const setMute = (person, on) => call("set_mute", { person, on });
export const blockedNodes = () => call("blocked_nodes");
export const blockNode = (node) => call("block_node", { node });
export const unblockNode = (node) => call("unblock_node", { node });
export const automaticBlocks = () => call("automatic_blocks");
export const networkLimits = () => call("network_limits");
export const appVersion = () => call("app_version");
export const setNetworkLimits = (sessions, sessionsEach, remembered) =>
  call("set_network_limits", { sessions, sessionsEach, remembered });
export const setHidden = (post, on) => call("set_hidden", { post, on });
// Journals on this computer (SPEC §12.2). Never the open one.
export const putAwayJournal = (id) => call("put_away_journal", { id });
export const putAwayJournals = () => call("put_away_journals");
export const bringBackJournal = (id) => call("bring_back_journal", { id });
// Names of other journals here that keep this one's key.
export const keyKeptFor = (id) => call("key_kept_for", { id });
export const deleteJournal = (id) => call("delete_journal", { id });
// An invite link for `uses` people.
export const makeInvite = (uses) => call("make_invite", { uses });

// Admins: topics. In `updateTopic`, leave out (undefined) what stays.
export const createTopic = (title, description, modsOnly) =>
  call("create_topic", { title, description, modsOnly });
export const updateTopic = (topic, change) => call("update_topic", { topic, ...change });
export const moveTopic = (topic, up) => call("move_topic", { topic, up });

// People. Reasons are "spam", "off_topic", "rules", or "other"; a sweep
// is "none", "hide", or "prune".
export const grantMod = (target) => call("grant_mod", { target });
export const removeMod = (target, reason) => call("remove_mod", { target, reason });
export const stepDown = (role) => call("step_down", { role });
export const revokeMember = (target, reason, sweep, branch) =>
  call("revoke_member", { target, reason, sweep, branch });

// Settings: { admission, inviteQuota, probationPosts, probationApproval,
// postMaxBytes, archiveWarnBytes }. Leave out what stays the same.
export const changeSettings = (changes) => call("change_settings", changes);

// Admins (SPEC §6.9). `proposeAdmin` resolves to true when done at once,
// false when other admins must approve first.
export const admins = () => call("admins");
export const proposeAdmin = (target, add, reason) =>
  call("propose_admin", { target, add, reason });
export const addApproval = (block, approval) => call("add_approval", { block, approval });
export const finishProposal = (block) => call("finish_proposal", { block });
export const cancelProposal = (block) => call("cancel_proposal", { block });
export const readProposal = (block) => call("read_proposal", { block });
export const approveProposal = (block) => call("approve_proposal", { block });
// Proposals inside the journal. `approveVote` resolves to true when your
// yes made the majority and the change was done.
export const approveVote = (id) => call("approve_vote", { id });
export const cancelVote = (id) => call("cancel_vote", { id });
export const voteToBlock = (id) => call("vote_to_block", { id });

// New volumes and archiving (SPEC §7.2). `archiveJournal` resolves to true
// when done, false when other admins must agree first.
export const startVolume = (name, months) => call("start_volume", { name, months });
export const volumes = () => call("volumes");
export const archiveJournal = (successor) => call("archive_journal", { successor });
// Move to the new volume the open, archived journal continues in.
export const joinVolume = () => call("join_volume");

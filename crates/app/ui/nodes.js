// Nodes you block by hand (SPEC §15.4): this app won't sync with them in
// any journal. Only on this computer; a blocked node learns it only when it tries to sync.

import * as api from "./api.js";
import { button, el } from "./dom.js";
import { act, hooks } from "./hooks.js";

// A node ID is long; the start is enough to tell them apart. Hover for all.
export function nodeText(node) {
  const text = el("code", "node-id", `${node.slice(0, 16)}…`);
  text.title = node;
  return text;
}

export function blockButton(node, blocked, redraw) {
  const label = blocked ? "Unblock" : "Block";
  return button("link", label, () => {
    const work = blocked ? api.unblockNode(node) : api.blockNode(node);
    act(work.then(() => {
      hooks.report(blocked ? "Unblocked." : "Blocked. This app won't sync with it.");
      redraw();
    }));
  });
}

export function blockedBox(nodes, redraw) {
  const box = el("div", "petname-form");
  box.append(el("h2", "", "Blocked nodes"));
  box.append(el("p", "quiet hint", "Computers this app won't sync with, in any journal. Only on this computer. A blocked node learns it only if it tries to sync with you."));
  if (nodes.length === 0) box.append(el("p", "quiet", "None right now."));
  for (const node of nodes) {
    const row = el("div", "device");
    row.append(nodeText(node), blockButton(node, true, redraw));
    box.append(row);
  }
  const typed = el("input", "title-box");
  typed.placeholder = "A node ID to block";
  const block = () => act(api.blockNode(typed.value).then(() => {
    hooks.report("Blocked. This app won't sync with it.");
    redraw();
  }));
  const row = el("div", "form-buttons");
  row.append(typed, button("send", "Block", block));
  box.append(row);
  return box;
}

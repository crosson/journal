// The Advanced drawer on your own page: settings most people never need.

import * as api from "./api.js";
import { button, el } from "./dom.js";
import { act, hooks } from "./hooks.js";
import { blockButton, blockedBox, nodeText } from "./nodes.js";

export async function loadAdvanced() {
  const [blocked, automatic, limits, version] = await Promise.all([
    api.blockedNodes(),
    api.automaticBlocks(),
    api.networkLimits(),
    api.appVersion(),
  ]);
  return { blocked, automatic, limits, version };
}

export function advancedDrawer(open, data, toggle, redraw) {
  const drawer = el("section", open ? "advanced open" : "advanced");
  const head = button("advanced-head", "Advanced", toggle);
  head.setAttribute("aria-expanded", String(open));
  drawer.append(head);
  if (!open || !data) return drawer;
  drawer.append(
    blockedBox(data.blocked, redraw),
    automaticBox(data.automatic, redraw),
    limitsForm(data.limits),
    el("p", "quiet hint", `Journal ${data.version}`),
  );
  return drawer;
}

// Nodes this app blocked by itself. They run out on their own.
function automaticBox(blocks, redraw) {
  const box = el("div", "petname-form");
  box.append(el("h2", "", "Blocked for now by this app"));
  box.append(el("p", "quiet hint", "Nodes that broke the rules or opened too many sessions at once. Each block ends on its own."));
  if (blocks.length === 0) box.append(el("p", "quiet", "None right now."));
  for (const block of blocks) {
    const row = el("div", "device");
    const left = `${block.minutes_left} min left · ${block.why}`;
    row.append(nodeText(block.node), el("span", "meta", left), blockButton(block.node, false, redraw));
    box.append(row);
  }
  return box;
}

const FIELDS = [
  ["sessions", "Sessions at once, from all nodes"],
  ["sessions_each", "Sessions at once, from one node"],
  ["remembered", "Nodes the block list remembers"],
];

function limitsForm(limits) {
  const box = el("div", "petname-form");
  box.append(el("h2", "", "Network limits"));
  box.append(el("p", "quiet hint", "Raise these only if this computer is a busy seed. Takes effect when you restart the app."));
  const inputs = FIELDS.map(([key, label], i) => {
    const input = el("input", "title-box");
    input.inputMode = "numeric";
    input.value = String(limits[key]);
    const row = el("label", "limit-row", label);
    row.append(input, el("span", "meta", `default ${limits.defaults[i]}`));
    box.append(row);
    return input;
  });
  const save = () => {
    const typed = inputs.map((input) => input.value.trim());
    if (!typed.every((text) => /^[0-9]{1,7}$/.test(text))) {
      hooks.report("Use whole numbers only.");
      return;
    }
    const [sessions, each, remembered] = typed.map(Number);
    act(api.setNetworkLimits(sessions, each, remembered).then(() => {
      hooks.report("Saved. Restart the app to use them.");
    }));
  };
  const useDefaults = () => {
    inputs.forEach((input, i) => { input.value = String(limits.defaults[i]); });
  };
  const row = el("div", "form-buttons");
  row.append(button("send", "Save", save), button("link", "Use defaults", useDefaults));
  box.append(row);
  return box;
}

// The line along the bottom: what the app is doing with the open journal.

import * as api from "./api.js";
import { hooks } from "./hooks.js";
import { ago } from "./time.js";

// How often to ask the daemon.
const LOOK_EVERY_MS = 2000;

const bar = document.getElementById("status");
// Clicking the line opens the journal's info page, where sync says more.
bar.addEventListener("click", () => hooks.openInfo());
bar.title = "About this journal";
let opening = true;
let asking = false;

// Start asking, and keep the line up to date.
export function startStatus() {
  setInterval(look, LOOK_EVERY_MS);
  look();
}

// The page is loading a journal; say so until it is drawn.
export function setOpening(isOpening) {
  opening = isOpening;
  look();
}

async function look() {
  if (asking) return;
  asking = true;
  try {
    show(opening ? { state: "opening" } : await api.syncState());
  } catch {
    // No journal open yet, or none could open: nothing to say.
    bar.hidden = true;
  } finally {
    asking = false;
  }
}

function show(status) {
  bar.textContent = words(status);
  bar.dataset.state = status.state;
  bar.hidden = false;
}

export function words(status, now = Date.now()) {
  switch (status.state) {
    case "opening":
      return "Opening…";
    case "off":
      return "Sync is off";
    case "syncing":
      return "Syncing…";
    case "connecting":
      return "Looking for peers…";
    case "up_to_date": {
      const peers = status.peers === 1 ? "1 peer" : `${status.peers} peers`;
      const when = ago(now - status.synced_ms_ago, now);
      return `Up to date · ${peers} · synced ${when}`;
    }
    case "offline":
      return "Offline: can't reach anyone";
    case "alone":
      return "No one to sync with yet";
    default:
      return "";
  }
}

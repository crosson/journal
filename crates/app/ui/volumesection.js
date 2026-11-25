// A new volume and archiving, for admins (SPEC §7.2). A new volume is a
// new journal with the same people, topics, pins, and recent posts; the
// old one is then archived: read-only for good, pointing to the new one.

import * as api from "./api.js";
import { button, el } from "./dom.js";
import { act, hooks } from "./hooks.js";

const MONTHS = [3, 6, 12, 24];

// What you typed, by journal id: { name, months, successor, sure }.
const typed = new Map();
// Volumes here that continue the open journal, as last loaded.
let volumes = [];

export async function loadVolumes() {
  volumes = await api.volumes();
}

function form(journal) {
  if (!typed.has(journal.id)) {
    typed.set(journal.id, { name: `${journal.name} Vol 2`, months: 12, successor: "", sure: false });
  }
  const mine = typed.get(journal.id);
  if (mine.successor === "" && volumes.length > 0) mine.successor = volumes[0].id;
  return mine;
}

export function volumeSection(journal, needed) {
  const mine = form(journal);
  return [
    el("h2", "", "New volume and archive"),
    el("p", "quiet hint", "When a journal gets big or old, start a new volume: a new journal with the same members, admins, topics, pinned posts, and the posts active lately. Then archive this one so everyone moves over."),
    newVolumeForm(mine),
    archiveForm(mine, needed),
  ];
}

function newVolumeForm(mine) {
  const box = el("div", "manage-form");
  box.append(el("span", "", "1. Start a new volume"));
  const name = el("input", "title-box");
  name.maxLength = 64;
  name.value = mine.name;
  name.dataset.field = "volume:name";
  name.addEventListener("input", () => {
    mine.name = name.value;
  });
  const months = el("select");
  for (const n of MONTHS) {
    const option = el("option", "", `Bring posts active in the last ${n} months`);
    option.value = String(n);
    months.append(option);
  }
  months.value = String(mine.months);
  months.addEventListener("change", () => {
    mine.months = Number(months.value);
  });
  const start = async () => {
    const made = await api.startVolume(mine.name, mine.months);
    mine.successor = made.id;
    hooks.report(`Started “${made.name}”. Archive this one when you are ready.`);
    await loadVolumes();
    hooks.refreshManage();
  };
  const buttons = el("div", "form-buttons");
  buttons.append(button("send", "Start new volume", () => act(start())));
  box.append(name, months, buttons);
  return box;
}

function archiveForm(mine, needed) {
  const box = el("div", "manage-form");
  box.append(el("span", "", "2. Archive this journal"));
  const pick = el("select");
  for (const volume of volumes) {
    const option = el("option", "", `It continues in ${volume.name}`);
    option.value = volume.id;
    pick.append(option);
  }
  const none = el("option", "", "No new volume: just freeze it");
  none.value = "none";
  pick.append(none);
  pick.value = mine.successor || "none";
  pick.addEventListener("change", () => {
    mine.successor = pick.value === "none" ? "none" : pick.value;
  });
  box.append(pick);
  box.append(el("p", "warning-text", "Archiving can't be undone. The journal becomes read-only for everyone, for good. Anything written after this moment that hasn't reached you yet won't count."));
  const sure = el("label", "show-secret");
  const check = el("input");
  check.type = "checkbox";
  check.checked = mine.sure;
  check.addEventListener("change", () => {
    mine.sure = check.checked;
    hooks.refreshManage();
  });
  sure.append(check, "I understand");
  box.append(sure);
  const archive = async () => {
    const successor = mine.successor && mine.successor !== "none" ? mine.successor : null;
    const done = await api.archiveJournal(successor);
    mine.sure = false;
    hooks.report(done
      ? "Archived. Everyone sees it once they sync."
      : "Proposed. It happens once enough admins agree.");
    await hooks.refresh();
  };
  const label = needed === 0 ? "Archive this journal" : "Propose archiving";
  const go = button("send", label, () => act(archive()));
  go.disabled = !mine.sure;
  const buttons = el("div", "form-buttons");
  buttons.append(go);
  box.append(buttons);
  return box;
}

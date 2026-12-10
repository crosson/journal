// The journal's settings, for admins (SPEC §13.4). Only what you change
// is sent; each change counts for what comes after it.

import * as api from "./api.js";
import { button, el } from "./dom.js";
import { act, hooks } from "./hooks.js";

const KB = 1024;
const MB = 1024 * 1024;

// What you typed, kept across redraws. Null until the form is first drawn.
let typed = null;

// Forget typed values, as after saving or opening another journal.
export function resetSettings() {
  typed = null;
}

export function settingsSection(info) {
  if (!typed) {
    typed = {
      admission: info.admission,
      inviteQuota: info.invite_quota,
      probationPosts: info.probation_posts,
      probationApproval: info.probation_approval,
      postKb: Math.round(info.post_max_bytes / KB),
      warnMb: Math.round(info.archive_warn_bytes / MB),
      images: info.images === "click",
    };
  }
  const form = el("div", "manage-form");
  form.append(
    field("How people get in", admissionPicker(info), joiningHint()),
    field("Invites each member may give", numberBox("inviteQuota", 0, 255), "Mods and admins have no limit. 0 means only they invite."),
    field("Approved posts before new members post freely", numberBox("probationPosts", 0, 50), "0 means no probation. People who already joined keep the number they joined with."),
    checkRow("probationApproval", "A mod approves new members' posts and comments before they show"),
    field("Images in posts and comments", checkRow("images", "Allow readers to click and load checked images"), "Enabling this may make older app versions read-only. Readers can keep images off. Loading tells the image site their IP address."),
    field("Longest post or comment, in KB", numberBox("postKb", 1, 64), "Up to 64 KB."),
    field("Warn admins when the journal passes, in MB", numberBox("warnMb", 1, 1_000_000), "Only a warning; posting never stops."),
  );
  const buttons = el("div", "form-buttons");
  buttons.append(button("send", "Save settings", () => act(save(info))));
  form.append(buttons);
  return [el("h2", "", "Settings"), form];
}

function joiningHint() {
  if (typed.admission === "invite") return "";
  return "Joining without an invite isn't in the app yet, so for now people still need one.";
}

function admissionPicker(info) {
  const pick = el("select");
  const choices = [
    ["invite", "With an invite"],
    ["approval", "Ask, and a mod lets them in"],
  ];
  // A private journal can't let just anyone in (SPEC §13.4).
  if (!info.private) choices.push(["open", "Anyone can join"]);
  for (const [value, label] of choices) {
    const option = el("option", "", label);
    option.value = value;
    pick.append(option);
  }
  pick.value = typed.admission;
  pick.addEventListener("change", () => {
    typed.admission = pick.value;
    hooks.refreshManage();
  });
  return pick;
}

function numberBox(key, min, max) {
  const box = el("input", "number-box");
  box.type = "number";
  box.min = String(min);
  box.max = String(max);
  box.value = String(typed[key]);
  box.dataset.field = `settings:${key}`;
  box.addEventListener("input", () => {
    typed[key] = box.value;
  });
  return box;
}

function checkRow(key, text) {
  const label = el("label", "show-secret");
  const check = el("input");
  check.type = "checkbox";
  check.checked = typed[key];
  check.addEventListener("change", () => {
    typed[key] = check.checked;
  });
  label.append(check, text);
  return label;
}

function field(text, control, hint) {
  const box = el("div", "field");
  box.append(el("span", "", text), control);
  if (hint) box.append(el("span", "quiet hint", hint));
  return box;
}

// A whole number in range, or an error to show.
function whole(value, min, max, what) {
  const n = Number(value);
  if (!Number.isInteger(n) || n < min || n > max) {
    throw new Error(`${what} must be a whole number from ${min} to ${max}.`);
  }
  return n;
}

async function save(info) {
  const changes = {};
  if (typed.admission !== info.admission) changes.admission = typed.admission;
  const quota = whole(typed.inviteQuota, 0, 255, "Invites");
  if (quota !== info.invite_quota) changes.inviteQuota = quota;
  const posts = whole(typed.probationPosts, 0, 50, "Approved posts");
  if (posts !== info.probation_posts) changes.probationPosts = posts;
  if (typed.probationApproval !== info.probation_approval) {
    changes.probationApproval = typed.probationApproval;
  }
  const postBytes = whole(typed.postKb, 1, 64, "Longest post") * KB;
  if (postBytes !== info.post_max_bytes) changes.postMaxBytes = postBytes;
  const warnBytes = whole(typed.warnMb, 1, 1_000_000, "The warning size") * MB;
  if (warnBytes !== info.archive_warn_bytes) changes.archiveWarnBytes = warnBytes;
  const images = typed.images ? "click" : "off";
  if (images !== info.images) changes.images = images;
  if (Object.keys(changes).length === 0) return hooks.report("Nothing changed.");
  await api.changeSettings(changes);
  resetSettings();
  hooks.report("Settings saved. They count from now on.");
  await hooks.refresh();
}

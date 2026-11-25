// What a mod or admin may do to one person, and stepping down from your
// own role. The Manage page and person pages share these.

import { REASONS } from "./actions.js";
import * as api from "./api.js";
import { button, el } from "./dom.js";
import { act, hooks } from "./hooks.js";
import { isAdmin, isMod, state } from "./state.js";

// id -> which form is open: "remove", "unmod", "unadmin", or "stepdown".
const asking = new Map();
// What the remove form holds, by id.
const removing = new Map();

// The buttons, or the open form, for `who`: { id, name, role, member }.
// `admins` is how many admins the journal has now.
export function personTools(who, admins, redraw) {
  const box = el("div", "person-tools");
  const form = asking.get(who.id);
  if (form === "remove") box.append(removeForm(who, redraw));
  else if (form === "unmod") box.append(unmodForm(who, redraw));
  else if (form === "stepdown") box.append(stepDownForm(who, admins, redraw));
  else if (form === "unadmin") box.append(unadminForm(who, redraw));
  else box.append(...toolButtons(who, redraw));
  return box;
}

function open(id, form, redraw) {
  asking.set(id, form);
  redraw();
}

function close(id, redraw) {
  asking.delete(id);
  removing.delete(id);
  redraw();
}

// Write, then load everything again.
async function done(id, work) {
  await work;
  asking.delete(id);
  removing.delete(id);
  await hooks.refresh();
}

function toolButtons(who, redraw) {
  const you = state.you && state.you.id === who.id;
  const buttons = [];
  if (you && who.role) {
    buttons.push(button("link", "Step down", () => open(who.id, "stepdown", redraw)));
    return buttons;
  }
  if (!who.member || you) return buttons;
  if (who.role === null && isAdmin()) {
    buttons.push(button("link", "Make mod", () => act(done(who.id, api.grantMod(who.id)))));
  }
  if (who.role !== "admin" && isAdmin()) {
    buttons.push(button("link", "Make admin", () => act(propose(who.id, api.proposeAdmin(who.id, true, null)))));
  }
  if (who.role === "admin" && isAdmin()) {
    buttons.push(button("link", "Remove as admin…", () => open(who.id, "unadmin", redraw)));
  }
  if (who.role === "mod" && isAdmin()) {
    buttons.push(button("link", "Remove as mod…", () => open(who.id, "unmod", redraw)));
  }
  if (who.role === null && isMod()) {
    buttons.push(button("link", "Remove from journal…", () => open(who.id, "remove", redraw)));
  }
  return buttons;
}

function reasonPicker(value, onPick) {
  const pick = el("select");
  for (const [reason, label] of REASONS) {
    const option = el("option", "", label);
    option.value = reason;
    pick.append(option);
  }
  pick.value = value;
  pick.addEventListener("change", () => onPick(pick.value));
  return pick;
}

function labelled(text, control) {
  const label = el("label", "level");
  label.append(el("span", "quiet", text), control);
  return label;
}

function removeForm(who, redraw) {
  if (!removing.has(who.id)) removing.set(who.id, { reason: "spam", sweep: "none", branch: false });
  const typed = removing.get(who.id);
  const form = el("div", "manage-form");
  form.append(el("p", "warning-text", `Remove ${who.name} from this journal. Everyone sees this, with the reason. They can only come back with a new invite.`));
  form.append(labelled("Why", reasonPicker(typed.reason, (reason) => {
    typed.reason = reason;
  })));
  const sweep = el("select");
  const sweeps = [["none", "Leave their posts as they are"], ["hide", "Hide all they wrote"]];
  if (isAdmin()) sweeps.push(["prune", "Remove all they wrote for good"]);
  for (const [value, label] of sweeps) {
    const option = el("option", "", label);
    option.value = value;
    sweep.append(option);
  }
  sweep.value = typed.sweep;
  sweep.addEventListener("change", () => {
    typed.sweep = sweep.value;
  });
  form.append(labelled("Their posts", sweep));
  const branchLabel = el("label", "show-secret");
  const branch = el("input");
  branch.type = "checkbox";
  branch.checked = typed.branch;
  branch.addEventListener("change", () => {
    typed.branch = branch.checked;
  });
  branchLabel.append(branch, "Also remove everyone who joined through their invites (not mods or admins)");
  form.append(branchLabel);
  const go = () => api.revokeMember(who.id, typed.reason, typed.sweep, typed.branch);
  const buttons = el("div", "form-buttons");
  buttons.append(
    button("send", "Remove", () => act(done(who.id, go()))),
    button("link", "Cancel", () => close(who.id, redraw)),
  );
  form.append(buttons);
  return form;
}

function unmodForm(who, redraw) {
  let reason = "other";
  const form = el("div", "manage-form");
  form.append(el("p", "quiet hint", `${who.name} stays a member. Everyone sees this, with the reason.`));
  form.append(labelled("Why", reasonPicker(reason, (picked) => {
    reason = picked;
  })));
  const buttons = el("div", "form-buttons");
  buttons.append(
    button("send", "Remove as mod", () => act(done(who.id, api.removeMod(who.id, reason)))),
    button("link", "Cancel", () => close(who.id, redraw)),
  );
  form.append(buttons);
  return form;
}

// An admin change: done at once with one admin, else a proposal.
async function propose(id, work) {
  const doneNow = await work;
  asking.delete(id);
  hooks.report(doneNow
    ? "Done. Everyone sees it once they sync."
    : "Proposal made. Send it to the other admins from Manage › Admins.");
  await hooks.refresh();
}

function unadminForm(who, redraw) {
  let reason = "other";
  const form = el("div", "manage-form");
  form.append(el("p", "quiet hint", `${who.name} stays a member. With other admins, they must approve first.`));
  form.append(labelled("Why", reasonPicker(reason, (picked) => {
    reason = picked;
  })));
  const buttons = el("div", "form-buttons");
  const go = () => propose(who.id, api.proposeAdmin(who.id, false, reason));
  buttons.append(
    button("send", "Remove as admin", () => act(go())),
    button("link", "Cancel", () => close(who.id, redraw)),
  );
  form.append(buttons);
  return form;
}

function stepDownForm(who, admins, redraw) {
  const form = el("div", "manage-form");
  const last = who.role === "admin" && admins <= 1;
  const warning = last
    ? "You are the only admin. With no admins, no one can change topics or settings, or add admins again. Only a fork would bring them back."
    : `You stop being ${who.role === "admin" ? "an admin" : "a mod"} here, and stay a member. Getting it back takes another admin.`;
  form.append(el("p", "warning-text", warning));
  const buttons = el("div", "form-buttons");
  buttons.append(
    button("send", "Step down", () => act(done(who.id, api.stepDown(who.role)))),
    button("link", "Cancel", () => close(who.id, redraw)),
  );
  form.append(buttons);
  return form;
}

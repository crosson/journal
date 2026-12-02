// The parts of your own page that only you see: changing your
// passphrase, your devices in this journal (SPEC §4.4), and who you
// muted and what you hid (SPEC §9.5).

import * as api from "./api.js";
import { button, el } from "./dom.js";
import { act, hooks, write } from "./hooks.js";
import { person } from "./sigil.js";
import { secretBox, showToggle } from "./secret.js";
import { pairBox, turnOffButton } from "./pairbox.js";
import { forgotLink } from "./setuppage.js";

const DAY_MS = 24 * 60 * 60 * 1000;
// Warn this close to a cert running out, as the daemon does.
const WARN_DAYS = 30;
const MIN_PASSPHRASE = 8;

export function passphraseForm(redraw) {
  const box = el("div", "petname-form");
  box.append(el("h2", "", "Your passphrase"));
  box.append(el("p", "quiet hint", "It locks your seed on this computer."));
  const old = secretBox("Passphrase now");
  const first = secretBox("New passphrase");
  const second = secretBox("The new one again");
  const save = async () => {
    if (first.value.length < MIN_PASSPHRASE) {
      return hooks.report(`Use at least ${MIN_PASSPHRASE} characters. A few words work well.`);
    }
    if (first.value !== second.value) return hooks.report("The two new ones don't match.");
    await api.changePassphrase(old.value, first.value);
    hooks.report("Passphrase changed.");
    redraw();
  };
  const row = el("div", "form-buttons");
  row.append(button("send", "Change passphrase", () => act(save())));
  box.append(old, first, second, showToggle([old, first, second]), row, forgotLink(redraw));
  return box;
}

// Each device that may sign as you here. Today that is this computer; a
// browser you pair later shows here too.
export function mutedBox(mutes) {
  const box = el("div", "petname-form");
  box.append(el("h2", "", "Muted and hidden"));
  box.append(el("p", "quiet hint", "Only on this computer. Nobody is told."));
  if (mutes.people.length === 0 && mutes.posts.length === 0) {
    box.append(el("p", "quiet", "Nothing right now."));
  }
  for (const who of mutes.people) {
    const row = el("div", "device");
    row.append(person(who.id, who.name, who.sigil));
    row.append(button("link", "Unmute", () => write(api.setMute(who.id, false))));
    box.append(row);
  }
  for (const post of mutes.posts) {
    const row = el("div", "device");
    row.append(el("span", "", post.title || "A post you hid"));
    row.append(button("link", "Show again", () => write(api.setHidden(post.id, false))));
    box.append(row);
  }
  return box;
}

export function devicesBox(devices, redraw) {
  const box = el("div", "petname-form");
  box.append(el("h2", "", "Your devices here"));
  for (const device of devices) box.append(deviceRow(device, redraw));
  const mine = devices.find((d) => d.this_device);
  if (mine && !mine.revoked) box.append(renewForm(mine, redraw));
  box.append(pairBox(redraw));
  return box;
}

function deviceRow(device, redraw) {
  const row = el("div", "device");
  let name = device.label;
  if (device.this_device) name += " (this computer)";
  if (device.site) name += ` (${device.site})`;
  row.append(el("span", "", name));
  const parts = [device.kind, `since ${dateText(device.since)}`];
  parts.push(device.revoked ? "revoked" : expiryText(device.expires));
  row.append(el("span", "meta", parts.join(" · ")));
  if (!device.this_device && !device.revoked) row.append(turnOffButton(device, row, redraw));
  return row;
}

function renewForm(device, redraw) {
  const form = el("div", "renew");
  const soon = daysLeft(device.expires) <= WARN_DAYS;
  const hint = soon
    ? "This computer stops being able to post here when it runs out. Renew it now."
    : "It renews by itself when you type your passphrase within 60 days of the end.";
  form.append(el("p", soon ? "warning-text" : "quiet hint", hint));
  const secret = secretBox("Your passphrase");
  const renew = async () => {
    await api.renewDevice(secret.value);
    document.getElementById("renew-warning").hidden = true;
    hooks.report("Renewed for another year.");
    redraw();
  };
  const row = el("div", "form-buttons");
  row.append(secret, showToggle([secret]), button("send", "Renew", () => act(renew())));
  form.append(row);
  return form;
}

// True when this computer's cert here runs out within the warning time.
export function needsRenewing(devices) {
  const mine = devices.find((d) => d.this_device);
  return Boolean(mine) && !mine.revoked && daysLeft(mine.expires) <= WARN_DAYS;
}

function daysLeft(time) {
  return Math.floor((time - Date.now()) / DAY_MS);
}

function expiryText(time) {
  const left = daysLeft(time);
  if (left < 0) return `ran out ${dateText(time)}`;
  if (left <= WARN_DAYS) return `runs out in ${left} days`;
  return `good until ${dateText(time)}`;
}

function dateText(time) {
  return new Date(time).toLocaleDateString();
}

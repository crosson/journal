// Admins on the Manage page (SPEC §6.9): who they are, the warning when
// there are few, and proposals waiting for admins to agree. Proposals
// travel inside the journal; copy and paste stays for admins who can't
// sync with each other.

import * as api from "./api.js";
import { button, el } from "./dom.js";
import { act, hooks } from "./hooks.js";
import { copyText } from "./setuppage.js";
import { nameFor, person } from "./sigil.js";
import { ago } from "./time.js";

// What the daemon said: { admins, needed, votes, proposals }.
let shown = null;
// Approval blocks typed in, by proposal block.
const pasted = new Map();
// Approving someone else's proposal: what you pasted, what it does, and
// the approval block to send back.
const incoming = { text: "", read: null, reply: null };
// The copy-and-paste part is open.
let byHand = false;

export async function loadAdmins() {
  shown = await api.admins();
}

// Other admins who must agree to an admin change or an archive.
export function approvalsNeeded() {
  return shown?.needed ?? 0;
}

export function adminsSection() {
  if (!shown) return [];
  const lines = [el("h2", "", "Admins")];
  const count = shown.admins.length;
  if (count < 3) {
    const word = count === 1 ? "1 admin" : `${count} admins`;
    lines.push(el("p", "warning-text", `This journal has ${word}. Losing or leaking one key could lock you out or hand over control. Three admins is safest.`));
  }
  for (const admin of shown.admins) {
    const row = el("div", "info-line");
    row.append(person(admin.id, admin.name, admin.sigil));
    lines.push(row);
  }
  const rule = shown.needed === 0
    ? "You are the only admin, so changes to the admins happen at once."
    : `Adding or removing an admin needs ${shown.needed} other admin${shown.needed === 1 ? "" : "s"} to approve.`;
  lines.push(el("p", "quiet hint", `${rule} Make or remove admins from the People list above.`));
  if (shown.votes.length > 0) lines.push(el("h2", "", "Waiting for admins to agree"));
  for (const vote of shown.votes) lines.push(voteBox(vote));
  lines.push(...byHandSection());
  return lines;
}

function voteBox(vote) {
  const box = el("div", "manage-form proposal");
  const head = el("div", "info-line");
  head.append(person(vote.proposer, vote.proposer_name, vote.proposer_sigil), ` proposes · ${ago(vote.time)}`);
  box.append(head, el("div", "manage-title", what(vote)));
  box.append(el("p", "quiet", `${vote.agreed} of ${vote.majority} admins agree.`));
  const buttons = el("div", "form-buttons");
  if (!vote.you_agreed) {
    const last = vote.agreed + 1 >= vote.majority;
    const yes = async () => {
      const done = await api.approveVote(vote.id);
      hooks.report(done ? "Done. Everyone sees it once they sync." : "Approved. Waiting for more admins.");
      await hooks.refresh();
    };
    buttons.append(button("send", last ? "Approve and do it" : "Approve", () => act(yes())));
  }
  if (vote.yours) {
    const cancel = async () => {
      await api.cancelVote(vote.id);
      await hooks.refresh();
    };
    buttons.append(button("link", "Cancel proposal", () => act(cancel())));
  }
  const copy = async () => {
    await api.voteToBlock(vote.id);
    byHand = true;
    await reload();
  };
  buttons.append(button("link", "Copy as a block…", () => act(copy())));
  box.append(buttons);
  return box;
}

// For admins who can't sync with each other.
function byHandSection() {
  const toggle = button("link", byHand ? "Hide copy and paste" : "Can't sync with the other admins? Use copy and paste", () => {
    byHand = !byHand;
    hooks.refreshManage();
  });
  if (!byHand) return [toggle];
  const lines = [toggle, el("h2", "", "By copy and paste")];
  for (const proposal of shown.proposals) lines.push(proposalBox(proposal));
  lines.push(...incomingBox());
  return lines;
}

// "Make ~x an admin", in words.
function what(proposal) {
  if (proposal.kind === "archive") {
    return proposal.target ? "Archive this journal; it continues in a new volume" : "Archive this journal";
  }
  const name = nameFor(proposal.target, proposal.name);
  if (proposal.kind === "add_admin") return `Make ${name} an admin`;
  const why = proposal.reason ? ` (${proposal.reason.replaceAll("_", " ")})` : "";
  return `Remove ${name} as admin${why}`;
}

function proposalBox(proposal) {
  const box = el("div", "manage-form proposal");
  box.append(el("div", "manage-title", what(proposal)));
  const ready = proposal.approvals >= shown.needed;
  box.append(el("p", ready ? "" : "quiet", `${proposal.approvals} of ${shown.needed} approvals in.`));
  box.append(el("p", "quiet hint", "Send this to the other admins. They paste it on their Manage page and send back an approval."));
  box.append(el("code", "invite-link", proposal.block));
  const copy = el("div", "form-buttons");
  copy.append(button("link", "Copy", () => act(copyText(proposal.block, "Copied. Send it to the other admins."))));
  box.append(copy);
  const answer = el("input", "title-box");
  answer.placeholder = "Paste an approval (jrnl-approve:…)";
  answer.value = pasted.get(proposal.block) ?? "";
  answer.dataset.field = `approval:${proposal.block.slice(-16)}`;
  answer.addEventListener("input", () => pasted.set(proposal.block, answer.value));
  const add = async () => {
    await api.addApproval(proposal.block, pasted.get(proposal.block) ?? "");
    pasted.delete(proposal.block);
    await reload();
  };
  const finish = async () => {
    await api.finishProposal(proposal.block);
    hooks.report("Done. Everyone sees it once they sync.");
    await hooks.refresh();
  };
  const cancel = async () => {
    await api.cancelProposal(proposal.block);
    await reload();
  };
  const buttons = el("div", "form-buttons");
  buttons.append(answer, button("link", "Add", () => act(add())));
  box.append(buttons);
  const end = el("div", "form-buttons");
  const doIt = button("send", "Do it", () => act(finish()));
  doIt.disabled = !ready;
  end.append(doIt, button("link", "Cancel proposal", () => act(cancel())));
  box.append(end);
  return box;
}

function incomingBox() {
  const lines = [el("h2", "", "Approve a block another admin sent")];
  const box = el("textarea", "text-box");
  box.rows = 2;
  box.placeholder = "Paste a proposal (jrnl-propose:…)";
  box.value = incoming.text;
  box.dataset.field = "manage:incoming";
  box.addEventListener("input", () => {
    incoming.text = box.value;
    incoming.read = null;
    incoming.reply = null;
  });
  lines.push(box);
  if (!incoming.read) {
    const read = async () => {
      incoming.read = await api.readProposal(incoming.text);
      hooks.refreshManage();
    };
    const row = el("div", "form-buttons");
    row.append(button("link", "Read it", () => act(read())));
    lines.push(row);
    return lines;
  }
  lines.push(el("p", "manage-title", `${what(incoming.read)}?`));
  if (!incoming.reply) {
    const yes = async () => {
      incoming.reply = await api.approveProposal(incoming.text);
      hooks.refreshManage();
    };
    const row = el("div", "form-buttons");
    row.append(button("send", "Approve", () => act(yes())));
    lines.push(row);
    return lines;
  }
  lines.push(el("p", "quiet hint", "Send this back to the admin who asked."));
  lines.push(el("code", "invite-link", incoming.reply));
  const row = el("div", "form-buttons");
  row.append(button("link", "Copy", () => act(copyText(incoming.reply, "Copied. Send it back."))));
  lines.push(row);
  return lines;
}

async function reload() {
  await loadAdmins();
  hooks.refreshManage();
}

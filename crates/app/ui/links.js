// Links in posts (SPEC §15): nothing opens by itself. A click shows the
// real address, with its domain in punycode so lookalikes stand out, and
// opens it in your browser only if you say so.

import * as api from "./api.js";
import { button, el } from "./dom.js";
import { act } from "./hooks.js";

let asking = null;

// Catch every click on a link in `page`.
export function watchLinks(page) {
  page.addEventListener("click", (event) => {
    if (event.defaultPrevented) return;
    const link = event.target.closest("a");
    if (!link) return;
    event.preventDefault();
    const href = link.getAttribute("href");
    if (href) act(ask(href));
  });
  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape") close();
  });
}

async function ask(href) {
  const link = await api.checkLink(href);
  close();
  asking = el("div", "link-ask");
  asking.setAttribute("role", "dialog");
  asking.setAttribute("aria-label", "Open this link?");
  asking.append(el("p", "", "Open this link in your browser?"));
  asking.append(el("p", "link-host", link.host));
  asking.append(el("p", "link-url", link.url));
  const row = el("div", "form-buttons");
  const open = button("send", "Open", () => act(api.openLink(link.url).then(close)));
  row.append(open, button("link", "Cancel", close));
  asking.append(row);
  document.body.append(asking);
  open.focus();
}

function close() {
  asking?.remove();
  asking = null;
}

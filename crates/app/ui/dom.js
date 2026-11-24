// Building the page. Everything is made with `el` and plain text.
// `setSafeHtml` is the only way HTML gets in: it takes words the daemon
// already turned into safe HTML (SPEC §8). Nothing else may use innerHTML.

export function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

export function button(className, text, onClick) {
  const node = el("button", className, text);
  node.type = "button";
  node.addEventListener("click", onClick);
  return node;
}

export function clear(node) {
  node.replaceChildren();
}

// Only for `html` fields from the daemon, never for anything else.
// Links show where they go when you hover; they never open in the app.
export function setSafeHtml(node, html) {
  node.innerHTML = html;
  for (const link of node.querySelectorAll("a")) {
    link.title = link.getAttribute("href") || "";
  }
}

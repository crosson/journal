// Building the page. Everything is made with `el` and plain text.
// `setSafeHtml` is the only way HTML gets in: it takes words the daemon
// already turned into safe HTML (SPEC §8). Nothing else may use innerHTML.

export function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

export function clear(node) {
  node.replaceChildren();
}

// Only for `html` fields from the daemon, never for anything else.
export function setSafeHtml(node, html) {
  node.innerHTML = html;
}

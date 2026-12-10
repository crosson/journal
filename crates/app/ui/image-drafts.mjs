// Pure draft helpers so image checks can preserve each Markdown source span.

const IMAGE = /(!\[([^\]]*)\]\()((?:https?):\/\/[^\s)]+)(?:\s+(?:"[^"]*"|'[^']*'|\([^)]*\)))?\)/g;

export function imageLinks(text) {
  const searchable = withoutCode(text);
  const found = [];
  for (const match of searchable.matchAll(IMAGE)) {
    const index = match.index;
    found.push({
      before: match[1],
      url: match[3],
      markdown: text.slice(index, index + match[0].length),
      index,
    });
  }
  return found;
}

export function imageBatch(links, start, size) {
  if (links.length === 0) return { links: [], next: 0, more: false };
  const batch = links.slice(start, start + size);
  const next = (start + batch.length) % links.length;
  return { links: batch, next, more: next !== 0 };
}

export function rewriteImageHashes(text, checked) {
  const updates = [...checked].sort((a, b) => b.index - a.index);
  for (const link of updates) {
    if (text.slice(link.index, link.index + link.markdown.length) !== link.markdown) continue;
    const replacement = `${link.before}${link.url} "jrnl-image:blake3:${link.hash}")`;
    text = text.slice(0, link.index) + replacement + text.slice(link.index + link.markdown.length);
  }
  return text;
}

// Put checked hashes into the text as it is now. The writer may have
// typed while the checks ran, so each link is found again by its
// Markdown; a link they changed or removed is left alone.
export function applyImageChecks(text, checked) {
  const left = [...checked];
  const placed = [];
  for (const link of imageLinks(text)) {
    const at = left.findIndex((done) => done.markdown === link.markdown);
    if (at === -1) continue;
    placed.push({ ...link, hash: left[at].hash });
    left.splice(at, 1);
  }
  return rewriteImageHashes(text, placed);
}

function withoutCode(text) {
  const chars = text.split("");
  let offset = 0;
  let fence = null;
  for (const line of text.match(/[^\n]*\n|[^\n]+$/g) ?? []) {
    const fenceStart = line.match(/^ {0,3}(`{3,}|~{3,})/);
    if (fence) {
      blank(chars, offset, offset + line.length);
      if (fenceStart && fenceStart[1][0] === fence.char && fenceStart[1].length >= fence.size) {
        fence = null;
      }
    } else if (fenceStart) {
      fence = { char: fenceStart[1][0], size: fenceStart[1].length };
      blank(chars, offset, offset + line.length);
    } else if (/^( {4}|\t)/.test(line)) {
      blank(chars, offset, offset + line.length);
    } else {
      blankInlineCode(chars, line, offset);
    }
    offset += line.length;
  }
  return chars.join("");
}

function blankInlineCode(chars, line, offset) {
  for (let at = 0; at < line.length;) {
    if (line[at] !== "`") {
      at += 1;
      continue;
    }
    let end = at + 1;
    while (line[end] === "`") end += 1;
    const delimiter = line.slice(at, end);
    const close = findRun(line, end, delimiter.length);
    if (close === -1) {
      at = end;
      continue;
    }
    blank(chars, offset + at, offset + close + delimiter.length);
    at = close + delimiter.length;
  }
}

function findRun(line, start, size) {
  for (let at = start; at < line.length;) {
    const found = line.indexOf("`", at);
    if (found === -1) return -1;
    let end = found + 1;
    while (line[end] === "`") end += 1;
    if (end - found === size) return found;
    at = end;
  }
  return -1;
}

function blank(chars, start, end) {
  for (let at = start; at < end; at += 1) {
    if (chars[at] !== "\n" && chars[at] !== "\r") chars[at] = " ";
  }
}

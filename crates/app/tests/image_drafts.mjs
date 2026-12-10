import assert from "node:assert/strict";
import test from "node:test";

import { imageBatch, imageLinks, rewriteImageHashes } from "../ui/image-drafts.mjs";

test("image links include old titles and skip Markdown code", () => {
  const text = [
    "`![inline](https://example.com/inline.png)`",
    "![one](https://example.com/one.png 'old title')",
    "```md",
    "![sample](https://example.com/sample.png)",
    "```",
    "    ![indented](https://example.com/indented.png)",
    "![two](http://example.com/two.gif)",
  ].join("\n");
  assert.deepEqual(imageLinks(text).map((link) => link.url), [
    "https://example.com/one.png",
    "http://example.com/two.gif",
  ]);
});

test("batches cover the links once and handle an empty draft", () => {
  const links = Array.from({ length: 12 }, (_, index) => ({ index }));
  const first = imageBatch(links, 0, 10);
  const second = imageBatch(links, first.next, 10);
  assert.equal(first.links.length, 10);
  assert.equal(first.more, true);
  assert.deepEqual(second.links, links.slice(10));
  assert.equal(second.more, false);
  assert.deepEqual(imageBatch([], 0, 10), { links: [], next: 0, more: false });
});

test("hash rewrites use source positions when identical Markdown repeats", () => {
  const one = "![board](https://example.com/board.png)";
  const text = `${one}\n${one}\n${one}`;
  const links = imageLinks(text);
  const changed = rewriteImageHashes(text, [
    { ...links[0], hash: "a".repeat(64) },
    { ...links[2], hash: "b".repeat(64) },
  ]);
  assert.match(changed, new RegExp(`jrnl-image:blake3:${"a".repeat(64)}`));
  assert.match(changed, new RegExp(`jrnl-image:blake3:${"b".repeat(64)}`));
  assert.equal(changed.split("jrnl-image:blake3:").length - 1, 2);
  assert.equal(changed.split("\n")[1], one);
});

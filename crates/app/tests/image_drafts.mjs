import assert from "node:assert/strict";
import test from "node:test";

import { applyImageChecks, imageBatch, imageLinks, rewriteImageHashes } from "../ui/image-drafts.mjs";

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

test("checked hashes go into text typed during the check", () => {
  const start = "![a](https://example.com/a.png)";
  const [link] = imageLinks(start);
  const checked = [{ ...link, hash: "ab" }];
  const now = `New words first.\n${start}\nAnd after.`;
  assert.equal(
    applyImageChecks(now, checked),
    'New words first.\n![a](https://example.com/a.png "jrnl-image:blake3:ab")\nAnd after.',
  );
});

test("a link changed during the check keeps no hash", () => {
  const [link] = imageLinks("![a](https://example.com/a.png)");
  const now = "![a](https://example.com/other.png) more";
  assert.equal(applyImageChecks(now, [{ ...link, hash: "ab" }]), now);
});

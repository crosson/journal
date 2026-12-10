import assert from "node:assert/strict";
import test from "node:test";

import { createImageQueue, imageLoadWanted } from "../ui/image-loader.mjs";

function gate() {
  let release;
  const promise = new Promise((resolve) => { release = resolve; });
  return { promise, release };
}

test("image loads stay under the concurrency limit", async () => {
  const queue = createImageQueue(2);
  const waits = [gate(), gate(), gate()];
  let active = 0;
  let mostActive = 0;
  const jobs = waits.map((wait, index) => queue(async () => {
    active += 1;
    mostActive = Math.max(mostActive, active);
    await wait.promise;
    active -= 1;
    return index;
  }, () => true));

  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.equal(active, 2);
  waits[0].release();
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.equal(active, 2);
  waits[1].release();
  waits[2].release();
  assert.deepEqual(await Promise.all(jobs), [0, 1, 2]);
  assert.equal(mostActive, 2);
});

test("queued image loads are skipped when their post closes", async () => {
  const queue = createImageQueue(1);
  const first = gate();
  let postOpen = true;
  let ranSecond = false;
  const active = queue(() => first.promise, () => postOpen);
  const queued = queue(() => {
    ranSecond = true;
    return "loaded";
  }, () => postOpen);

  await new Promise((resolve) => setTimeout(resolve, 0));
  postOpen = false;
  first.release("done");
  assert.equal(await active, "done");
  assert.equal(await queued, null);
  assert.equal(ranSecond, false);
});

function readerState() {
  return {
    imagesAllowed: true,
    imagesOff: false,
    imagesAuto: true,
    postOpen: new Set(["p1"]),
    topicOpen: new Map([["t1", true]]),
  };
}

test("images load only while the journal, reader, and post allow it", () => {
  assert.equal(imageLoadWanted(readerState(), "p1", "t1", true), true);
  const cases = [
    (state) => { state.imagesAllowed = false; },
    (state) => { state.imagesOff = true; },
    (state) => { state.postOpen.clear(); },
    (state) => { state.topicOpen.set("t1", false); },
  ];
  for (const change of cases) {
    const state = readerState();
    change(state);
    assert.equal(imageLoadWanted(state, "p1", "t1", false), false);
  }
  const manual = readerState();
  manual.imagesAuto = false;
  assert.equal(imageLoadWanted(manual, "p1", "t1", true), false);
  assert.equal(imageLoadWanted(manual, "p1", "t1", false), true);
});

test("queued image loads are skipped when the reader turns images off", async () => {
  const queue = createImageQueue(1);
  const first = gate();
  const state = readerState();
  let ranSecond = false;
  const wanted = () => imageLoadWanted(state, "p1", "t1", false);
  const active = queue(() => first.promise, wanted);
  const queued = queue(() => {
    ranSecond = true;
    return "loaded";
  }, wanted);

  await new Promise((resolve) => setTimeout(resolve, 0));
  state.imagesOff = true;
  first.release("done");
  assert.equal(await active, "done");
  assert.equal(await queued, null);
  assert.equal(ranSecond, false);
});

// Keep automatic image downloads from slowing down post expansion.
export function createImageQueue(limit) {
  const waiting = [];
  let active = 0;

  function startNext() {
    while (active < limit && waiting.length > 0) {
      const item = waiting.shift();
      if (!item.isActive()) {
        item.resolve(null);
        continue;
      }
      active += 1;
      Promise.resolve()
        .then(item.load)
        .then(item.resolve, item.reject)
        .finally(() => {
          active -= 1;
          startNext();
        });
    }
  }

  return (load, isActive) => new Promise((resolve, reject) => {
    waiting.push({ load, isActive, resolve, reject });
    startNext();
  });
}

// May this image load now? Both the journal and the reader must allow
// it, and its post must still be open where the reader can see it.
export function imageLoadWanted(state, postId, topicId, automatic) {
  return state.imagesAllowed
    && !state.imagesOff
    && state.postOpen.has(postId)
    && Boolean(state.topicOpen.get(topicId))
    && (!automatic || state.imagesAuto);
}

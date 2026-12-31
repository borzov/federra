const assert = require("node:assert/strict");
const { test } = require("node:test");
const { mediaDeltas, assertMedia } = require("./matrixrtc-media.cjs");

const before = { tracks: { a: ["audio", 600, 1], v: ["video", 100] } };
test("count only decoded frames and audible samples from the same receiver", () => {
    const live = { tracks: { a: ["audio", 620, 2], v: ["video", 104] } };
    assert.deepEqual(mediaDeltas(before, live), { audio: [20], video: [4] });
    const silent = { tracks: { a: ["audio", 640, 1], other: ["video", 500] } };
    assert.deepEqual(mediaDeltas(before, silent), { audio: [], video: [] });
    assert.throws(() => assertMedia(before, silent, 1), assert.AssertionError);
});
test("a stopped source fails the live check even with active audio", () => {
    const stopped = { tracks: { a: ["audio", 750, 2], v: ["video", 100] } };
    assert.throws(() => assertMedia(before, stopped, 1), assert.AssertionError);
    assertMedia(before, stopped, 1, 0);
});

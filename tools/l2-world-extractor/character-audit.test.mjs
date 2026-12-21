import { test } from "node:test";
import assert from "node:assert/strict";
import { animation, auditMotion, compareBones, Reader, sampleLocal, weights } from "./character-audit.mjs";

const reader = (data, size = data.length) =>
  new Reader(data, { offset: 0, size }, ["None", "root", "idle"]);

test("names resolve only through unique complete paths, including reordered siblings", () => {
  const bone = (name, parent = 0) => ({ name, parent });
  const rig = [bone("root"), bone("left"), bone("right"), bone("tip", 1), bone("tip", 2)];
  const other = [rig[0], rig[2], rig[1], bone("tip", 2), bone("wrong", 1)];
  assert.deepEqual(compareBones(rig, other), {
    moved: [{ name: "left", index: 1, target: 2 }, { name: "right", index: 2, target: 1 }],
    unresolved: [{ name: "tip", index: 4 }]
  });
  assert.equal(compareBones(rig, [...rig, rig[3]]).unresolved[0].index, 3);
});

test("positive weights use section slots, zero weights may have a sentinel", () => {
  const v = Buffer.alloc(52);
  v.set([1, 0, 255, 255], 32);
  v.writeFloatLE(0.75, 36);
  v.writeFloatLE(0.25, 40);
  const read = () => weights(reader(v), [[5, 9]]);
  assert.deepEqual(read(), { vertices: 1, blended: 1, maxError: 0, used: [9, 5] });
  v[32] = 255;
  assert.throws(read, /slot/);
  v[32] = 1;
  v.writeFloatLE(0.4, 36);
  assert.throws(read, /sum/);
  v.writeFloatLE(NaN, 36);
  assert.throws(read, /nonfinite/);
});

test("animation checks motion offsets, parent order and sequence extent", () => {
  const bytes = Buffer.alloc(78);
  bytes.set([0, 1, 0, 0, 0, 1, 1]);
  bytes.writeInt32LE(25, 15);
  bytes[19] = 1;
  bytes.writeInt32LE(25, 20);
  bytes[25] = 1;
  bytes[30] = 2;
  bytes.writeInt32LE(12, 36);
  bytes.writeFloatLE(15, 41);
  assert.deepEqual(animation(reader(bytes)).clips,
    [{ name: "idle", frames: 12, rate: 15, start: 0 }]);
  assert.throws(() => animation(reader(bytes, 77)), /bounds/);
  bytes[20] = 26;
  assert.throws(() => animation(reader(bytes)), /motion extent/);
  bytes[11] = 1;
  assert.throws(() => animation(reader(bytes)), /parent/);
});

test("compact values stop at export boundary", () => {
  const bytes = Buffer.from([0x46, 1]);
  assert.equal(reader(bytes).compact(), 70);
  assert.throws(() => reader(bytes, 1).compact(), /bounds/);
});

test("sparse local keys interpolate across the loop, including opposite quaternion signs", () => {
  const track = {
    times: [0, 3], rotations: [[0, 0, 0, 1], [0, 0, 0, -1]],
    positions: [[0, 0, 0], [6, 0, 0]]
  };
  assert.deepEqual(sampleLocal(track, 1.5, 4), { position: [3, 0, 0], rotation: [0, 0, 0, 1] });
  assert.equal(sampleLocal(track, 3.5, 4).position[0], 3);
  assert.deepEqual(sampleLocal(track, 4, 4), sampleLocal(track, 0, 4));
  track.positions = [[1, 2, 3]];
  track.rotations[1] = [1, 0, 0, 0];
  const mid = sampleLocal(track, 1.5, 4);
  assert.deepEqual(mid.position, [1, 2, 3]);
  assert.ok(Math.abs(mid.rotation[0] - Math.SQRT1_2) < 1e-12);
});

function motionFixture() {
  const bytes = Buffer.alloc(96);
  bytes.writeFloatLE(4, 12);
  bytes[24] = bytes[29] = 1; // one bone, one track
  bytes[34] = 2;
  bytes.writeFloatLE(1, 47);
  bytes.writeFloatLE(1, 63);
  bytes[67] = 1; // constant translation
  bytes[80] = 2;
  bytes.writeFloatLE(3, 85);
  return bytes;
}

test("motion validation consumes one bounded block and checks sequence duration", () => {
  const bytes = motionFixture();
  assert.deepEqual(auditMotion(reader(bytes), 4, 1), {
    tracks: 1, rotationKeys: 2, positionKeys: 1, sparse: 1, maxNormError: 0, sampledPoses: 9
  });
  assert.throws(() => auditMotion(reader(bytes), 3, 1), /header/);
  assert.throws(() => auditMotion(reader(bytes, 95), 4, 1), /bounds/);
  assert.throws(() => auditMotion(reader(Buffer.concat([bytes, Buffer.alloc(1)])), 4, 1), /tail/);
});

test("inconsistent tracks fail before sampling", () => {
  for (const [offset, value, reason] of [[25, 1, /index/], [47, 0, /norm/], [85, 0, /times/],
    [85, 4, /times/], [85, NaN, /nonfinite/], [89, 1, /root/]]) {
    const bytes = motionFixture();
    bytes.writeFloatLE(value, offset);
    assert.throws(() => auditMotion(reader(bytes), 4, 1), reason);
  }
});

import test from 'node:test';
import assert from 'node:assert/strict';
import {decodeMesh, compare, checkNormals, projectedWinding} from './bsp-webgpu-precision.mjs';

test('projection checks perspective winding, counts clipped triangles and measures altitude', () => {
  const ids = Uint32Array.of(0,1,2);
  const reference = [0,0,1, 2,0,2, 0,3,3];
  const check = data => projectedWinding(ids, reference, data);
  assert.equal(check(reference).tested, 1);
  const flip = check([0,0,1, 0,1,1, 1,0,1]);
  assert.equal(flip.reversed, 1);
  assert.equal(flip.maxDefectWidthPx, 960*540/Math.hypot(960,540));
  assert.equal(check([0,0,1, 0,0,1, 1,0,1]).collapsed, 1);
  assert.throws(() => check([0,0,0, 0,0,1, 1,0,1]), /depth/);
  reference[2] = -1;
  assert.equal(check(reference).outside, 1);
});

test('GPU normals require a written sample and positive orientation', () => {
  const mesh = decodeMesh(fixture());
  const sample = (z, tag = 1) => checkNormals(mesh, Float32Array.of(0, 0, z, tag));
  assert.throws(() => sample(1, 0), /Invalid GPU normal/);
  assert.throws(() => sample(NaN), /Invalid GPU normal/);
  assert.deepEqual(sample(2), {collapsed: 0, reversed: 0, minCosine: 1});
  assert.deepEqual(sample(-2), {collapsed: 0, reversed: 1, minCosine: -1});
  assert.deepEqual(sample(0), {collapsed: 1, reversed: 0, minCosine: null});
});

function fixture() {
  const bytes = new ArrayBuffer(100);
  const view = new DataView(bytes);
  new Uint8Array(bytes).set(new TextEncoder().encode('BSPIDX01'));
  view.setUint32(8, 3, true);
  view.setUint32(12, 1, true);
  view.setFloat64(40, 1, true);
  view.setFloat64(72, 1, true);
  view.setUint32(92, 1, true);
  view.setUint32(96, 2, true);
  return bytes;
}

test('BSPIDX01 rejects inconsistent sizes, invalid indices and nonfinite coordinates', () => {
  assert.throws(() => decodeMesh(new ArrayBuffer(16)), /header/);
  assert.throws(() => decodeMesh(fixture().slice(0, 99)), /dimensions/);
  const bytes = fixture();
  new DataView(bytes).setUint32(96, 3, true);
  assert.throws(() => decodeMesh(bytes), /index/);
  new DataView(bytes).setFloat64(16, NaN, true);
  assert.throws(() => decodeMesh(bytes), /range/);
});

test('readback distinguishes collapsed and reversed triangles', () => {
  const mesh = decodeMesh(fixture());
  const result = mesh.positions.slice();
  assert.deepEqual(compare(mesh, result), {collapsed: 0, reversed: 0, maxError: 0});
  result[7] = 0;
  assert.deepEqual(compare(mesh, result), {collapsed: 1, reversed: 0, maxError: 1});
  result[7] = -1;
  assert.deepEqual(compare(mesh, result), {collapsed: 0, reversed: 1, maxError: 2});
  result[7] = Infinity;
  assert.throws(() => compare(mesh, result), /Nonfinite/);
  mesh.positions[7] = 0;
  assert.throws(() => compare(mesh, mesh.positions), /Degenerate/);
});

test('premature f32 rounding merges distinct corners', () => {
  const mesh = decodeMesh(fixture());
  mesh.positions[0] = mesh.positions[6] = 1 - 2**-30;
  assert.equal(compare(mesh, Float32Array.from(mesh.positions)).collapsed, 1);
});

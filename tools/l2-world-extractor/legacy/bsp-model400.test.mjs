import test from 'node:test';
import assert from 'node:assert/strict';
import {readIndex, validateTree, edgeTable, overlappingX, nearestSourceCorner, nodeEvidence} from './bsp-model400.mjs';

test('count nodes rather than surfaces and preserve contact byte order', () => {
  const surfaces = [{ref:151,face:4,material:-3,word:9},{ref:10,face:0,material:-3,word:9}];
  const r = nodeEvidence([
    {surface:0,byte:5,pair:[0,2]},
    {surface:0,byte:5,pair:[2,0]},
    {surface:1,byte:5,pair:[2,2]},
    {surface:1,byte:1,pair:[2,2]},
  ],surfaces,new Set([10]));
  assert.deepEqual(r.groups.map(g => [g.sheetMaterial,g.byte,g.count,g.unequal]),
    [[null,5,2,2],[-3,5,1,0],[-3,1,1,0]]);
  assert.deepEqual(r.contacts.map(c=>c.pair),[[0,2],[2,0]]);
});

test('distinguish an f32 rounding match from a different native corner', () => {
  const brush = {sourceProperties: {location:[131073,0,0], prePivot:[1,0,0]},
    polygons:[{vertices:[[5,0,0],[1/256,0,0],[0,1,0]]}]};
  const result = nearestSourceCorner(brush, 0, [131072,0,0]);
  assert.equal(result.corner, 1);
  assert.equal(result.roundedMatch, true);
  assert.equal(result.distanceUE, 1/256);
  assert.equal(nearestSourceCorner(brush, 0, [131072+1/32,0,0]).roundedMatch, false);
});

test('compact model indices retain sign and reject corrupt continuation', () => {
  const decode = (...bytes) => readIndex(Buffer.from(bytes), {offset: 0});
  assert.equal(decode(0x81), -1);
  assert.equal(decode(0x6a,0x29), 2666);
  assert.equal(decode(0x7a,0x91,7), 58490);
  assert.throws(() => decode(0x40), /Truncated/);
  assert.throws(() => decode(0x40,128,128,128,16), /overflow/);
});

test('native node links must form one rooted tree', () => {
  const tree = (...rows) => validateTree(rows.map(links => ({links})));
  tree([1,-1,2], [], []);
  assert.throws(() => tree([1,1], []), /Invalid/);
  assert.throws(() => tree([0]), /Invalid/);
  assert.throws(() => tree([2]), /Invalid/);
  assert.throws(() => tree([], []), /Unreachable/);
});

test('overlap includes partial and reverse edges but excludes endpoint touches and offsets', () => {
  const points = [[0,0,0],[4,0,0],[2,0,0],[1,1,1],[1,1e-10,0],[2,1e-10,0]];
  const table = edgeTable([[0,1,3],[2,0,3],[4,5,3]].map((ids,ref) => ({ids,ref,face:0})));
  assert.deepEqual(overlappingX(table, points, [1,0,0], 3).map(e => e.ref), [0,1]);
  assert.equal(overlappingX(table, points, [2,0,0], 3).length, 1);
  assert.throws(() => edgeTable([{ids:[0,1,0]}]), /loop/);
});

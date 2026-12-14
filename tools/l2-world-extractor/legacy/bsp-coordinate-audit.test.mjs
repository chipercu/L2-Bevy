import test from 'node:test';
import assert from 'node:assert/strict';
import {compareCoordinates} from './bsp-coordinate-audit.mjs';

test('model coordinate support counts distinct corners within each brush', () => {
  const brush = {
    ref: 151, sourceProperties: {location: [1,2,3], prePivot: [1,0,0]},
    polygons: [{vertices: [[1,2,3], [1,2,3], [4,5,6]]}],
  };
  const result = compareCoordinates([brush, {...brush, ref: 2}], [[1,4,6], [1,4,6]]);
  assert.equal(result.corners, 4);
  assert.equal(result.contacts.length, 1);
  assert.deepEqual(result.summary, {candidate: 2, subtractFirst: 2, roundedOffset: 2, locationOnly: 0});
});

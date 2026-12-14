import test from 'node:test';
import assert from 'node:assert/strict';
import {contactSupport} from './bsp-contact-support.mjs';

function sample(xs, orders) {
  const brushes = xs.map((x,ref) => ({
    ref,orderIndex: orders[ref],
    sourceProperties: {location:[131072,0,0], prePivot:[0,0,0]},
    polygons:[{vertices:[[x,-1,0],[x,1,0],[x+2,1,0]]}],
  }));
  const polygons = brushes.map(({ref}) => ({ref,face:0,ids:[0]}));
  return contactSupport([...polygons,...polygons], [[131072,0,0]], brushes,[0]);
}

test('a point can lie on the world f32 edge only after rounding', () => {
  const report = sample([1/1024,0],[0,1]);
  const rows = report.details[0].rows;
  assert.equal(rows.length,2);
  assert.equal(rows[0].source.kind,'other');
  assert.equal(rows[0].rounded.kind,'edge');
  assert.equal(rows[1].source.kind,'edge');
});

test('order evidence counts points once, including conflicting anchors', () => {
  const brushes = [2,1,0].map((orderIndex, ref) => ({
    ref,orderIndex,sourceProperties:{location:[0,0,0],prePivot:[0,0,0]},
    polygons:[{vertices:[[ref===1 ? 1/32 : 0,0,0],[1,1,0],[1,0,1]]}],
  }));
  const polygons = brushes.map(({ref}) => ({ref,face:0,ids:[0]}));
  const check = rows => contactSupport(rows,[[0,0,0]],brushes,[]).distances[0];
  assert.equal(check(polygons.slice(0,2)).later,1);
  assert.equal(check(polygons.slice(1)).earlier,1);
  assert.equal(check(polygons).mixed,1);
  assert.equal(check(polygons).points,1);
});

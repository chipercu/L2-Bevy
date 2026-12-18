import test from 'node:test';
import assert from 'node:assert/strict';
import {encodePreview} from './bsp-zone-preview.mjs';

const tree={
  nodes:[{p:[0,0,1,0],links:[-1,-1,8],leaves:[2,3],pair:[1,2]}],
  polygons:[{ids:[0,1,2],ref:42}],
  positions:[[0,0,0],[1,0,0],[0,1,0]]
};

test('zone preview retains original coordinate triples, pairs and portal flag',()=>{
  const b=encodePreview(tree,[{id:0}]);
  assert.equal(b.length,84);
  assert.equal(b.toString('ascii',0,4),'BZP1');
  assert.equal(b.readUInt32LE(4),1);
  assert.equal(b.readUInt32LE(8),3);
  assert.equal(b.readInt32LE(28),-1);
  assert.equal(b.readInt32LE(36),2);
  assert.deepEqual([...b.subarray(44,48)],[1,2,1,3]);
  assert.equal(b.readFloatLE(60),1);
  assert.equal(b.readFloatLE(76),1);
  assert.equal(encodePreview(tree,[])[46],0);
});
test('reject imprecise coordinates, invalid loops and shell misclassification',()=>{
  assert.throws(()=>encodePreview({...tree,positions:[[1/3,0,0],...tree.positions]},[]),/f32/);
  assert.throws(()=>encodePreview({...tree,polygons:[{ids:[0,1]}]},[]),/loop/);
  assert.throws(()=>encodePreview({...tree,polygons:[{ids:[0,1,2],ref:125}]},[]),/shell/);
});

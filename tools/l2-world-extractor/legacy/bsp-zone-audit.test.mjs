import test from 'node:test';
import assert from 'node:assert/strict';
import {compareActors,inspectZones,locate,reachable} from './bsp-zone-audit.mjs';

const plane = {p:[1,0,0,1],pair:[1,2],surface:0,links:[-1,-1,-1],leaves:[0,1],mask:6n};
const surfaces = [{word:0x04000109,material:-129,ref:8}];
const rows = [1n,6n,6n,8n].map(adjacency=>({adjacency}));

test('a second portal can connect a non-neighbor, including zone zero only if linked',()=>{
  const graph = [1n,6n,14n,12n].map(adjacency=>({adjacency}));
  assert.deepEqual(reachable(graph,1),[1,2,3]);
  assert.deepEqual(reachable(graph,0),[0]);
});

test('third link extends subtree coverage but does not select a point branch',()=>{
  const tree = [{...plane,mask:14n,links:[-1,-1,1]},
    {...plane,pair:[3,3],mask:8n,leaves:[-1,-1],surface:1}];
  const r = inspectZones(tree,[...surfaces,{word:0x08000109}],rows);
  assert.equal(r.portals.length,1);
  assert.equal(r.portals[0].material,-129);
  assert.deepEqual(locate(tree,[1,0,0],true),{zone:2,leaf:1});
  assert.deepEqual(locate(tree,[1,0,0],false),{zone:1,leaf:0});
  assert.deepEqual(locate(tree,[0,0,0],true),{zone:1,leaf:0});
});
test('reject inconsistent masks, connectivity, missing and duplicated leaves',()=>{
  for (const [change,error] of [[{mask:2n},/mask/],[{pair:[1,4]},/zone/],
    [{leaves:[0,0]},/Invalid leaf/],[{leaves:[0,2]},/Gap/]]) {
    assert.throws(()=>inspectZones([{...plane,...change}],surfaces,rows),error);
  }
  assert.throws(()=>inspectZones([plane],[{word:0}],rows),/Adjacency/);
});
test('omit unspecified regions and compare stored leaves independently',()=>{
  const actors = [{type:'A',zone:null,leaf:-1,position:[1,0,0]},
    {type:'A',name:'A1',zone:2,leaf:1,position:[0.99999999,0,0]},
    {type:'A',name:'A2',zone:1,leaf:1,position:[1,0,0]}];
  const leaves = new Map([[0,1],[1,2]]);
  const r = compareActors([plane],actors,leaves,true,true);
  assert.deepEqual(r.classes.A,{total:3,tested:2,zoneErrors:1,leafTests:2,leafErrors:0,storedZoneErrors:1});
  assert.deepEqual(r.mismatches.map(a=>a.name),['A2']);
  assert.equal(compareActors([plane],actors,leaves,false,true).classes.A.leafErrors,1);
});
test('guard against invalid point queries',()=>{
  assert.throws(()=>locate([plane],[NaN,0,0],true),/Invalid/);
  assert.throws(()=>locate([{...plane,links:[0,0,-1]}],[0,0,0],true),/cycle/);
});

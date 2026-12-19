import {clientFile} from "../../../scripts/client-sources.mjs";
import {bspFixture} from './bsp-research-path.mjs';
import assert from 'node:assert/strict';
import {existsSync} from 'node:fs';
import test from 'node:test';
import {layerAreas} from './bsp-coverage.mjs';
import {checkExport,footprint,inspectCoverage,layouts,sampleOwner,searchLists} from './bsp-v212.mjs';

const bow = [[0,0],[2,2],[0,2],[2,0]];

test('interval splits enumerate distinct triangulations in boundary order',()=>{
  for (const [i,count] of [1,2,5,14,42].entries()) {
    const size = i+3, list = layouts(size);
    assert.equal(new Set(list.map(row=>row.map(t=>t.join()).sort().join('|'))).size,count);
    assert.ok(list.every(row=>row.length===size-2 && row.every(([a,b,c])=>a<b && b<c)));
  }
  assert.throws(()=>layouts(8),/loop size/);
});

test('equal areas can cover different regions on a crossing loop',()=>{
  const r = footprint(bow), c = r.coverage.both;
  assert.equal(r.nonzero,2);
  assert.deepEqual([c.common,c.variable],[2,2]);
  assert.deepEqual(c.classes.map(t=>t.area),[3,3]);
  assert.deepEqual(c.classes.map(t=>t.hits).sort(),['0','1']);
  assert.ok(r.variants.every(t=>t.reversed===1));
  const shifted = footprint(bow.map(([x,y])=>[x-262144,y+131072]));
  assert.equal(shifted.coverage.both.variable,2);
});

test('convex, reversed, collinear and overlapping contours retain winding information',()=>{
  const square = [[0,0],[2,0],[2,2],[0,2]];
  assert.equal(footprint(square).coverage.positive.common,4);
  assert.equal(footprint(square.slice().reverse()).coverage.negative.common,4);
  assert.equal(footprint([[0,0],[1,0],[2,0]]).coverage.both.common,0);
  const points = [[0,0],[3,0],[2,0],[2,2],[0,2]];
  const r = footprint(points);
  assert.equal(r.coverage.both.variable,1);
  assert.equal(r.nonzero,4);
  for (const [i,row] of layouts(points.length).entries()) {
    const triangles = row.map(t=>t.map(j=>points[j]));
    const id = r.variants[i].group.both;
    const area = r.coverage.both.classes.find(c=>c.id===id).area;
    assert.ok(Math.abs(area-layerAreas([triangles])[1])<1e-12);
  }
});

test('list search accepts unaligned reordered triples and rejects incomplete evidence',()=>{
  const rows = [{id:5,start:21,pointIds:[100,120,101,130]}];
  for (const width of [2,4]) for (const [format,ids] of [
    ['section',[21,22,23,24]],['local',[0,1,2,3]],['point',rows[0].pointIds]]) {
    const buf = Buffer.alloc(1+6*width,255);
    [3,2,0,1,0,2].forEach((x,i)=>buf.writeUIntLE(ids[x],1+i*width,width));
    assert.deepEqual(searchLists(buf,rows),[{id:5,format,width,at:1,variant:1}]);
    assert.deepEqual(searchLists(buf.subarray(0,-1),rows),[]);
    buf.writeUIntLE(ids[1],1+4*width,width);
    assert.deepEqual(searchLists(buf,rows),[]);
  }
  assert.throws(()=>checkExport(Buffer.from('Begin Brush Name=Other')),/Unexpected/);
});

test('V198 does not assign an ambiguous boundary probe to a coverage class',()=>{
  const source = {coverage:{both:{probes:[[-81920,50]],classes:[{id:0,hits:'1'}],fan:0}}};
  const row = {source,u:0,v:2,sign:1,axis:1};
  const hit = sampleOwner([[[0,0,1],[0,1,0],[1,1,0]]],row);
  assert.equal(hit.hits,'?');
  assert.equal(hit.match,null);
  assert.throws(()=>sampleOwner([],row),/Missing/);
});

const preview = ['v208-run','v208-trace','v203-trace'].map(p=>bspFixture(p+'/visual-preview'))
  .find(p=>existsSync(p+'/diagnostic-collision.bci1'));
const available = preview && [clientFile("Maps/17_22.unr"),'bsp-v188-test2.bundle/candidate.json',
  bspFixture('v199/out/myLevel.t3d'),clientFile("System-ru/Engine.u"),bspFixture('v199/L2Editor/Engine.u')].every(existsSync);
test('Model400 classification is stable in local coordinates and keeps all nodes rejected',{skip:!available},()=>{
  const model = bspFixture('v207-ucc/t3d/Model400.t3d');
  const {rows,hits,model:editor} = inspectCoverage(preview,existsSync(model)?model:undefined);
  if (editor) assert.equal(editor.polygons,0);
  assert.deepEqual(hits,[]);
  assert.equal(rows.length,16);
  assert.ok(rows.every(t=>t.stable));
  const variants = rows.flatMap(r=>r.source.variants);
  assert.equal(variants.length,269);
  assert.equal(variants.filter(v=>!v.reversed).length,110);
  assert.ok(variants.every(v=>v.reversed+v.zero>0));
  assert.deepEqual(rows.filter(t=>!t.source.coverage.both.variable).map(r=>r.id),[68,340,1069,2119,2122,2151]);
  assert.deepEqual(rows.filter(t=>t.depthRangeUE>0).map(r=>r.id),[1109,2151]);
  assert.equal(rows.reduce((n,r)=>n+r.source.coverage.both.probes.length,0),29);
  assert.equal(rows.flatMap(t=>t.source.coverage.both.stableProbeF32).filter(x=>!x).length,3);
  assert.ok(rows.flatMap(t=>t.local.coverage.both.stableProbeF32).every(Boolean));
  for (const row of rows) {
    const {classes} = row.source.coverage.both;
    assert.equal(new Set(classes.map(c=>c.hits)).size,classes.length);
    if (row.v198) assert.notEqual(row.v198.match,null);
  }
  assert.equal(rows.find(t=>t.id===1666).source.coverage.both.classes.length,12);
  assert.deepEqual(rows.filter(t=>t.v198?.fanMatches).map(t=>t.id),[1113,1117]);
});

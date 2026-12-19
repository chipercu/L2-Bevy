import {clientFile} from "../../../scripts/client-sources.mjs";
import {bspFixture} from './bsp-research-path.mjs';
import assert from 'node:assert/strict';
import {existsSync} from 'node:fs';
import test from 'node:test';
import {extract} from './bsp-direct.mjs';
import {checkPoint,readCells,terminalPaths,traceSection} from './bsp-plane-cells.mjs';
import {checkControls,compareContacts,interiorSamples} from './bsp-v220.mjs';

const root = {links:[-1,-1,-1],leaves:[-1,0],pair:[0,1]};
const cell = {id:0,planes:[{node:0,side:0}],bounds:[-2,-2,-2,2,2,2]};

test('world f32 count excludes endpoints, including near a change of exponent',()=>{
  assert.equal(interiorSamples(-1-2**-23,-1+2**-24),1);
  assert.equal(interiorSamples(-1-2**-25,-1),0);
  assert.equal(interiorSamples(-1,-1+2**-24),0);
  assert.throws(()=>interiorSamples(-1,1),/negative/);
});

test('clip an open X interval at a rational cut and reject stale half-spaces',()=>{
  const nodes = [{...root,p:[3,4,0,1]}];
  const line = [[0,0,0],[1,0,0],[1,1]];
  const spans = traceSection(nodes,[cell],...line);
  assert.deepEqual(spans.map(s=>s.xUE),[[0,1/3],[1/3,1]]);
  assert.deepEqual(spans.map(s=>s.cutNodes),[[null,0],[0,null]]);
  assert.deepEqual(spans.map(s=>s.leaf),[-1,0]);
  assert.throws(()=>traceSection(nodes,[],...line),/interval mismatch/);
  assert.throws(()=>traceSection(nodes,[cell,cell],...line),/Duplicate/);
  assert.throws(()=>traceSection(nodes,[{...cell,planes:[]}],...line),/interval mismatch/);
  assert.throws(()=>traceSection(nodes,[cell],[1,0,0],[0,0,0],[1,0]),/increasing/);
});

test('transverse sign breaks a tie without adding a finite epsilon to the position',()=>{
  const nodes = [{...root,p:[0,-1,0,-149852]}];
  const line = [[0,149852,0],[1,149852,0]];
  assert.equal(traceSection(nodes,[cell],...line,[1e-24,1])[0].leaf,-1);
  assert.equal(traceSection(nodes,[cell],...line,[-1e-24,1])[0].leaf,0);
  assert.throws(()=>traceSection(nodes,[cell],...line,[0,1]),/Ambiguous/);
  assert.throws(()=>checkPoint(nodes,[cell],line[0],false),/control point/);
  assert.throws(()=>terminalPaths([{...root,links:[0,-1,-1]}]),/tree/);
  assert.throws(()=>terminalPaths([{...root,pair:[1,1]}]),/terminal branch/);
});

test('pinned Model5 rejects corrupted offsets, plane directions, bounds and truncation',
  {skip:!existsSync(clientFile("Maps/17_23.unr"))},()=>{
    extract('17_23',undefined,(name,tree)=>{
      const cells = readCells(name,tree);
      const data = Buffer.from(tree.data), planeOffsets = [...tree.planeOffsets];
      const read = ()=>readCells(name,{...tree,data,planeOffsets});
      planeOffsets[cells[0].id] = 1;
      assert.throws(read,/Unreferenced/);
      planeOffsets[cells[0].id] = 0;
      const start = 12164, first = data.readInt32LE(start);
      data.writeInt32LE(first^0x40000000,start);
      assert.throws(read,/ordered path/);
      data.writeInt32LE(first,start);
      data.writeFloatLE(NaN,start+4*(cells[0].planes.length+1));
      assert.throws(read,/bounds/);
      assert.throws(()=>readCells(name,{...tree,data:data.subarray(0,12619)}),/prefix/);
    });
  });

const dir = bspFixture('v216-ue2');
test('stored volumes and box subtraction agree in every V216 control cell',
  {skip:!existsSync(dir+'/Maps/Entry.unr')},()=>{
    assert.deepEqual(checkControls(dir),[
      {name:'Entry',records:6,planes:18,probes:27,open:1},
      {name:'SkyLevel',records:6,planes:18,probes:175,open:3},
    ]);
  });

const preview = [bspFixture('v217-trace'),bspFixture('v214-trace'),bspFixture('v214-run'),bspFixture('v203-trace')]
  .map(d=>d+'/visual-preview').find(d=>existsSync(d+'/solid-owners.csv'));
test('V198 four-ray contacts differ from the saved cells at both ends and inside the narrow sector',
  {skip:!preview || !existsSync(clientFile("Maps/17_22.unr")) || !existsSync(clientFile("Maps/17_23.unr"))},()=>{
    const {tables,segments} = compareContacts(preview);
    assert.deepEqual(tables,{Model5:{records:11,planes:37},Model400:{records:791,planes:4485}});
    assert.equal(segments.length,3);
    const [short,a,b] = segments;
    const states = s=>s.section.rows.map(r=>r.changes.map(c=>Number(c.volume)).join(''));
    assert.deepEqual(states(short),['0','10','10','0']);
    assert.deepEqual(states(a),['0','0','1','01']);
    assert.deepEqual(states(b),['0','0','1','1']);
    assert.equal(short.section.rows[1].changes[1].cut,2537);
    assert.deepEqual(short.section.rows[1].changes.map(c=>c.interiorF32),[1,0]);
    assert.equal(short.planes.find(p=>p.id===2537).owner,'338/1');
    assert.equal(a.section.rows[3].changes[1].cut,356);
    assert.equal(a.section.rows[3].changes[0].interiorF32,0);
    assert.equal(a.planes.find(p=>p.id===356).owner,'299/0');
    assert.ok(Math.abs(short.sectors[3].differentMM-0.02131764034857)<1e-12);
    assert.equal(short.sectors[1].differentMM,short.lengthMM);
    assert.equal(a.sectors[2].differentMM,0.078125);
    for (const s of [a,b]) {
      assert.deepEqual(s.sectors[1].owners,['151/3','299/3']);
      assert.equal(s.sectors[1].paired,false);
      assert.ok(s.sectors[1].angle>0 && s.sectors[1].angle<0.00018);
    }
    assert.ok(Math.abs(a.sectors[1].differentMM+b.sectors[1].differentMM-3659.921875)<1e-9);
  });

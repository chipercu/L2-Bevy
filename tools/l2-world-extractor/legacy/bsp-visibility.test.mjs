import {clientFile} from "../../../scripts/client-sources.mjs";
import {bspFixture} from './bsp-research-path.mjs';
import assert from 'node:assert/strict';
import {existsSync} from 'node:fs';
import test from 'node:test';
import {buildScene} from './bsp-visibility.mjs';

const haveMap=existsSync(clientFile("Maps/17_22.unr"));
const preview=[bspFixture('v217-trace'),bspFixture('v214-trace'),bspFixture('v214-run')]
  .map(d=>d+'/visual-preview').find(d=>existsSync(d+'/solid-owners.csv'));

test('three native sightlines terminate beyond the direct neighbors of the camera',
  {skip:!haveMap || !preview || !existsSync('assets/world/bsp/visual-preview/zones.bzp1')},()=>{
    const {routes,frames,triangles}=buildScene(preview);
    assert.equal(triangles,6706);
    assert.equal(frames.length,41);
    assert.deepEqual(routes.slice(0,3).map(r=>[r.zone,...r.portals,r.wall,...r.wallZones]),
      [[11,0,190,288,0,15],[8,1247,2023,2041,0,7],[13,588,1865,1884,0,10]]);
    for (const r of routes.slice(0,3)) {
      const filter=frames.find(f=>f.name===r.name+'-neighbors').values[8];
      assert.equal(filter,(1<<r.zone)|(1<<2));
      assert.ok(r.wallZones.every(z=>!(filter&(1<<z))));
    }
    const plane=routes.find(r=>r.name==='plane');
    assert.deepEqual([plane.zone,plane.leaf,plane.back.zone,plane.back.leaf],[2,768,11,269]);
    const near=routes.find(r=>r.name==='near');
    assert.deepEqual([near.zone,near.leaf],[2,63]);
    assert.deepEqual(routes.filter(r=>!r.solidCandidates).map(r=>r.name),['near']);
  });

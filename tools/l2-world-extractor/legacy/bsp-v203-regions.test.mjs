import assert from 'node:assert/strict';
import test from 'node:test';
import {isolatedRegion,layerOverlap} from './bsp-v203-regions.mjs';
import {raster} from './bsp-contact-raster.mjs';

test('reject a different collision mesh before opening the GPU',async ()=>{
  await assert.rejects(raster(new ArrayBuffer(230320),'',''),/V198/);
});

test('parallel layers overlap in projection without filling an original hole twice',()=>{
  const t = y=>[[0,y,0],[1,y,0],[0,y,1]];
  const layer = layerOverlap({z:[],v:[t(0)]},[t(0.001)]);
  assert.deepEqual(layer.baseY,[0]);
  assert.deepEqual(layer.otherY,[0.001]);
  assert.equal(layer.overlap,0.5);
  assert.equal(layer.union.onlyV198,0.5);
});

test('opposing box caps cancel, exterior corners retain owner, crossing triangles count',()=>{
  const tree = {positions:[],polygons:[],nodes:[]};
  const sources = [], ops = [];
  for (const [i,ref] of [170,222].entries()) {
    const start = tree.positions.length;
    for (const z of [i,i+1]) for (const x of [0,1]) for (const y of [0,1])
      tree.positions.push([x,y,z+24241]);
    const polygons = [[0,1,3,2],[4,6,7,5],[0,4,5,1],[2,3,7,6],[0,2,6,4],[1,5,7,3]]
      .map((loop,face)=>{
        const ids = loop.map(j=>j+start);
        if (face!==1-i) {
          tree.polygons.push({ref,face,ids});
          tree.nodes.push({p:[0,0,1,0],links:[-1,-1],pair:[0,1],leaves:[-1,0]});
        }
        return {vertices:ids.map(j=>tree.positions[j])};
      });
    sources.push({ref,orderIndex:i,polygons});
    ops.push({ref,operation:'subtract',affine:[1,0,0,0,1,0,0,0,1,0,0,0]});
  }
  const run = ()=>isolatedRegion(tree,{brushes:sources},{brushes:ops,origin:[0,0,0]},
    new Map([[170,'solid'],[222,'solid']]),new Map([[1,{ref:1,v:[[[0,0,0],[1,250,0],[1,0,1]]]}]]));
  const r = run();
  assert.deepEqual(r.internal,[[170,1],[222,0]]);
  assert.equal(r.exterior.length,10);
  assert.equal(r.highTriangles[0].box[0][2],0);
  assert.equal(r.highTriangles[0].strictlyInside,false);
  tree.polygons[0].ref=222;
  assert.throws(run,/owner/);
});

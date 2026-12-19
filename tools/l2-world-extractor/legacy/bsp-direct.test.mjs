import {clientFile} from "../../../scripts/client-sources.mjs";
import {bspFixture} from './bsp-research-path.mjs';
import assert from 'node:assert/strict';
import {existsSync,readFileSync} from 'node:fs';
import test from 'node:test';
import {extract} from './bsp-direct.mjs';
import {triangulate} from './bsp-direct-geometry.mjs';
import {inspect} from './bsp-space-audit.mjs';
import {parseLevel} from './bsp-t3d-audit.mjs';

const normal = [0,0,1];
const flat = ps=>ps.map(p=>[...p,0]);

function checkLoop(points,indices,n) {
  const edges = new Map();
  function add(a,b) {
    const k = Math.min(a,b)+'/'+Math.max(a,b);
    edges.set(k,(edges.get(k)??0)+Math.sign(b-a));
  }
  assert.equal(indices.length,3*(points.length-2));
  for (let i=0;i<points.length;i++) add(i,(i+1)%points.length);
  for (let i=0;i<indices.length;i+=3) {
    const [a,b,c] = indices.slice(i,i+3);
    const [p,q,r] = [a,b,c].map(j=>points[j]);
    const [x,y,z] = q.map((v,j)=>v-p[j]), [u,v,w] = r.map((v,j)=>v-p[j]);
    assert.ok((y*w-z*v)*n[0]+(z*u-x*w)*n[1]+(x*v-y*u)*n[2]>0);
    add(a,b); add(b,c); add(c,a);
  }
  // The axis swap requires each mesh boundary to oppose the native loop.
  for (const sum of edges.values()) assert.equal(sum,0);
}

test('keep collinear corners and concavities with the reflected winding',()=>{
  for (const ps of [[[0,0],[1,0],[2,0],[2,1],[0,1]],[[0,0],[3,0],[3,3],[2,1],[0,3]]]) {
    const {render,indices} = triangulate(flat(ps),normal);
    checkLoop(render,indices,[0,1,0]);
  }
  assert.throws(()=>triangulate(flat([[0,0],[0,1],[1,1]]),normal),/positive/);
  assert.throws(()=>extract('17_21'),/Unsupported/);
});

test('distinguish native reversals, crossings and collapse only at f32',()=>{
  const issue = ps=>triangulate(flat(ps),normal);
  assert.equal(issue([[0,0],[2,0],[1,0],[0,1]]).sourceIssue,'backtrack');
  assert.equal(issue([[0,0],[2,2],[0,2],[2,0]]).sourceIssue,'cross');
  assert.deepEqual(issue([[0,0],[1e-6,0],[0,1]]),{sourceIssue:null,renderIssue:'collapsed'});
});

function batches(bytes) {
  assert.equal(bytes.toString('ascii',0,4),'BSM1');
  const map = new Map();
  let off=8;
  for (let i=0;i<bytes.readUInt32LE(4);i++) {
    const id=bytes.readInt32LE(off), n=bytes.readUInt32LE(off+4), count=bytes.readUInt32LE(off+8);
    off+=12;
    const vec = width=>Array.from({length:n},()=>Array.from({length:width},()=>{
      off+=4;
      return bytes.readFloatLE(off-4);
    }));
    assert.ok(!map.has(id));
    map.set(id,{points:vec(3),normals:vec(3),uv:vec(2),indices:Array.from({length:count},()=>{
      off+=4;
      return bytes.readUInt32LE(off-4);
    }),vertex:0,index:0});
  }
  assert.equal(off,bytes.length);
  return map;
}

function checkMesh({files,report:r}) {
  for (const [group,mesh] of Object.entries(r.meshes)) {
    const wire = batches(files[mesh.file]);
    for (const node of r.nodes.filter(n=>n.group===group && n.draw)) {
      const s = r.surfaces[node.surface], batch = wire.get(s.material);
      const {firstVertex,firstIndex,indexCount} = node.draw;
      assert.equal(firstVertex,batch.vertex);
      assert.equal(firstIndex,batch.index);
      const [nx,ny,nz] = node.p, normal = [nx,nz,ny];
      const base = r.positions[s.base];
      for (const id of node.ids) {
        const [x,y,z] = r.positions[id], k = batch.vertex++;
        assert.deepEqual(batch.points[k],[(x+81920)/100,z/100,(y-147456)/100].map(Math.fround));
        assert.deepEqual(batch.normals[k],normal);
        assert.deepEqual(batch.uv[k],s.vectors.slice(1).map(i=>{
          const [u,v,w] = r.vectors[i];
          return Math.fround((x-base[0])*u+(y-base[1])*v+(z-base[2])*w+0);
        }));
      }
      batch.index+=indexCount;
      checkLoop(batch.points.slice(firstVertex,batch.vertex),
        batch.indices.slice(firstIndex,batch.index).map(i=>i-firstVertex),normal);
    }
    for (const b of wire.values()) {
      assert.equal(b.vertex,b.points.length);
      assert.equal(b.index,b.indices.length);
    }
  }
}

const maps = ['17_22','17_23'];
const available = maps.every(m=>existsSync(clientFile("Maps/"+m+".unr")));
test('direct UNR to BSM1 preserves every accepted loop and isolates all exceptions',{skip:!available},()=>{
  const sky = [];
  for (const region of maps) {
    const result = extract(region), r = result.report;
    checkMesh(result);
    assert.equal(r.meshes.sky.nodes,53);
    assert.equal(r.meshes.sky.triangles,76);
    assert.equal(r.meshes.other.triangles,region==='17_22'?7246:16);
    assert.deepEqual(r.fan,region==='17_22'?{affected:392,zero:490,reversed:52}:
      {affected:0,zero:0,reversed:0});
    assert.deepEqual(r.rejected.map(n=>n.id),region==='17_22'?
      [68,340,930,948,951,1069,1107,1109,1113,1117,1666,1667,1712,2119,2122,2151]:[]);
    for (const issue of r.rejected) {
      assert.equal(issue.sourceIssue,issue.renderIssue);
      assert.equal(r.nodes[issue.id].draw,null);
    }
    sky.push(r.nodes.filter(n=>n.group==='sky').map(n=>{
      const s = r.surfaces[n.surface];
      return JSON.stringify([s.face,s.materialName,s.word,n.ids.map(i=>r.positions[i]),
        r.positions[s.base],s.vectors.slice(1).map(i=>r.vectors[i])]);
    }).sort());
  }
  assert.deepEqual(sky[0],sky[1]);
});

const audited = available && [bspFixture('v199/out/myLevel.t3d'),bspFixture('v199/neighbor/myLevel.t3d'),
  'bsp-v188-test2.bundle/candidate.json'].every(existsSync);
test('native indices and bindings agree with the bundle and T3D audit',{skip:!audited},()=>{
  for (const region of maps) {
    const {report:r} = extract(region);
    const dir = region==='17_22'?'out':'neighbor';
    const actors = parseLevel(readFileSync(bspFixture('v199/'+dir+'/myLevel.t3d'),'latin1'));
    const brushes = new Map(actors.filter(a=>a.type==='Brush').map(a=>[a.name,a]));
    const xyz = v=>['X','Y','Z'].map(k=>Number(new RegExp(k+'=([^,)]+)').exec(v)?.[1]));
    let bases=0;
    for (const s of r.surfaces) {
      const {fields,polygons} = brushes.get(s.brush);
      const {Origin,TextureU,TextureV} = polygons[s.face];
      for (const [i,axis] of [TextureU,TextureV].entries()) {
        const vector = r.vectors[s.vectors[i+1]];
        assert.ok(axis.every((x,k)=>Math.abs(x-vector[k])<=0.000384));
      }
      const pivot = xyz(fields.PrePivot), location = xyz(fields.Location);
      if (![...pivot,...location].every(Number.isFinite)) continue;
      const base = Origin.map((x,k)=>x+(location[k]-pivot[k]));
      assert.ok(base.every((x,k)=>Math.abs(x-r.positions[s.base][k])<0.046));
      bases++;
    }
    assert.equal(bases,region==='17_22'?1063:38);
    inspect(region==='17_23',{onTree:tree=>{
      assert.deepEqual(r.positions,tree.positions);
      assert.deepEqual(r.surfaces.map(({brush,materialName,...s})=>s),tree.surfaces);
      assert.deepEqual(r.nodes.map(({id,ids,group,draw,...node})=>node),tree.nodes);
      assert.deepEqual(r.nodes.map(n=>n.ids),tree.polygons.map(p=>p.ids));
    }});
  }
});

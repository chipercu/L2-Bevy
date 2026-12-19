import {clientFile} from "../../../scripts/client-sources.mjs";
// Isolated sensitivity experiment only. Never writes back to a bundle or installs assets.
import {createHash} from 'node:crypto';
import {existsSync,mkdirSync,readFileSync,writeFileSync} from 'node:fs';
import {join,resolve as absolute} from 'node:path';
import {spawnSync} from 'node:child_process';
import {pathToFileURL} from 'node:url';
import {prepare} from './bsp-prepare.mjs';
import {openPackage} from './unreal-package.mjs';
import {encodeGeometry} from './bsp-binary.mjs';
import {candidateReview} from './bsp-candidate.mjs';
import {resolve} from './bsp-resolve.mjs';
import {candidate} from './bsp-role-candidate.mjs';
import {roles} from './bsp-roles.mjs';
import {plan,sourceCut} from './bsp-v221.mjs';
import {readReplayMesh} from './bsp-history.mjs';

const source = clientFile("Maps/17_22.unr"), bundle = 'bsp-v188-test2.bundle';
const hash = b=>createHash('sha256').update(b).digest('hex');
const read = name=>readFileSync(join(bundle,name));
const write = (dir,name,data)=>writeFileSync(join(dir,name),data,{flag:'wx'});
const identity = '1,0,0,0,1,0,0,0,1';
export const trials = {original:[],wall:[299],step:[237],both:[299,237],corner:[299,237,309]};

function input() {
  const digest = hash(readFileSync(source));
  if (digest!=='c6fb3504f369d07035e456f132d0e4c3923017824d771011d98cdc3bfbbad4b5')
    throw Error('Unexpected region');
  const review = JSON.parse(read('candidate.json'));
  const fresh = prepare(openPackage(source),digest,review.policy);
  if (JSON.stringify(review)!==JSON.stringify(fresh.review) ||
      !fresh.geometry.equals(read('geometry.bsp1')) || !fresh.overlay.equals(read('reviewed.bse1')) ||
      !fresh.ops.equals(read('operations.bin'))) throw Error('Baseline mismatch');
  return fresh;
}

// Move exactly two corners in a private brush clone, including every use
// on the adjacent polygons. Reject a broken ring instead of fixing it up.
export function align(brush,face,y) {
  const b = structuredClone(brush), p = b.polygons[face];
  const selected = p.vertices.filter(v=>v[1]!==y);
  const uses = new Map(selected.map(v=>[v.join(),[]]));
  if (!Number.isFinite(y) || p.vertices.length!==4 || uses.size!==2 || selected.length!==2 ||
      selected[0][1]!==selected[1][1] || p.normal[1]!==-1)
    throw Error('Expected two displaced corners');
  return movePair(b,face,uses,1,y,y-selected[0][1],[0,-1,0]);
}

function movePair(b,face,uses,axis,value,shift,normal) {
  const changed = new Set();
  for (const [i,poly] of b.polygons.entries()) {
    poly.vertices = poly.vertices.map(v=>{
      const faces = uses.get(v.join());
      if (!faces) return v;
      faces.push(i);
      changed.add(i);
      return v.map((x,k)=>k===axis?value:x);
    });
    if (new Set(poly.vertices.map(v=>v.join())).size!==poly.vertices.length)
      throw Error('Collapsed corner');
  }
  if ([...uses.values()].some(a=>a.length!==3 || new Set(a).size!==3))
    throw Error('Incomplete corner incidence');
  b.polygons[face].normal = normal;
  return {brush:b,change:{ref:b.ref,face,axis,shift,incident:[...changed]}};
}

// Independent test of the X extent of 309/2. Use the actual intersection
// with 338/1 at the height and Y of the edge, never a rounded mesh point.
function corner(brush,op,anchor,adj) {
  const b = structuredClone(brush);
  const [a,bottom,c,d] = b.polygons[1].vertices;
  const placed = anchor.polygons[1].vertices.map(v=>v.map((x,k)=>x+adj.affine[9+k]));
  const x = sourceCut(placed,d.map((v,k)=>v+op.affine[9+k]))-op.affine[9];
  if (c[0]!==d[0] || c[1]!==d[1] || a[0]!==bottom[0] || a[1]!==bottom[1] ||
      d[1]<=a[1] || a[2]!==d[2] || bottom[2]!==c[2]) throw Error('Unexpected vertical edge');
  const slope = (x-a[0])/(d[1]-a[1]);
  return movePair(b,1,new Map([c,d].map(v=>[v.join(),[]])),0,x,x-d[0],
    [-1,slope,0].map(n=>n/Math.hypot(1,slope)));
}

function variant(base,refs) {
  const report = structuredClone(base.report), changes = [];
  for (const ref of refs) {
    const [face,peer,side] = ref===299?[3,151,3]:ref===237?[0,272,0]:[1,338,1];
    const target = report.brushes.find(b=>b.ref===ref), anchor = report.brushes.find(b=>b.ref===peer);
    const [op,adj] = [target,anchor].map(b=>base.review.brushes[b.orderIndex]);
    if ([op,adj].some(a=>a.affine.slice(0,9).join()!==identity) || op.operation!==adj.operation)
      throw Error('Unexpected operation or transform');
    const ys = new Set(anchor.polygons[side].vertices.map(v=>v[1]+adj.affine[10]));
    if (ref!==309 && ys.size!==1) throw Error('Anchor is not axial');
    const {brush,change} = ref===309?corner(target,op,anchor,adj):align(target,face,[...ys][0]-op.affine[10]);
    report.brushes[target.orderIndex] = brush;
    changes.push(change);
  }
  const geometry = encodeGeometry(report);
  const review = candidateReview(report,geometry,base.audit,base.review.policy,base.review.origin);
  const {overlay,ops} = resolve(report,geometry,review,true);
  const policy = candidate(report,geometry);
  const roleBytes = roles(report,geometry,policy);
  if (JSON.stringify(policy.brushes)!==JSON.stringify(candidate(base.report,base.geometry).brushes))
    throw Error('Role changed');
  if (!ops.equals(base.ops) || !overlay.subarray(36).equals(base.overlay.subarray(36)))
    throw Error('Placement or operation changed');
  return {changes,geometry,overlay,ops,roleBytes};
}

export function run(exe,preview,label) {
  if (!/^v222-[a-z0-9-]+$/.test(label)) throw Error('Expected new v222-* directory in target');
  const base = input(), {request} = plan(preview), root = join('target',label);
  const compiler = absolute(exe), cap = 'docs/diagnostics/17_22-brush78-cap.txt';
  const results = {compiler:hash(readFileSync(compiler)),cap:hash(readFileSync(cap)),runs:{}};
  mkdirSync(root);
  write(root,'original-roles.json',JSON.stringify(candidate(base.report,base.geometry),null,2));
  for (const [name,refs] of Object.entries(trials)) {
    const dir = join(root,name), images = join(dir,'preview');
    mkdirSync(dir);
    const {changes,geometry,overlay,ops,roleBytes} = variant(base,refs);
    const files = {'trial.bsp1':geometry,'trial.bse1':overlay,'trial.ops':ops,'trial.roles':roleBytes};
    for (const [file,bytes] of Object.entries(files)) write(dir,file,bytes);
    write(dir,'history.txt',request);
    const args = [...Object.keys(files).map(f=>join(dir,f)),join(dir,'out'),
      '--experimental','--repair-source','--reviewed-cap',cap];
    const env = {...process.env,L2_BSP_DIAGNOSTIC_BUDGET:'100000000',
      L2_BSP_PREVIEW_DIRECTORY:images,L2_BSP_HISTORY_PROBES:join(dir,'history.txt')};
    delete env.L2_BSP_SURFACE_POLICY;
    const r = spawnSync(compiler,args,{env,encoding:'utf8',windowsHide:true,maxBuffer:16*1024*1024});
    if (r.error) throw r.error;
    write(dir,'compile.log',r.stderr);
    const stop = r.stderr.trim().split(/\r?\n/).at(-1);
    if (r.status!==1 || stop!=='Error: "contact collision precision loss"' || existsSync(args[4]))
      throw Error('Unexpected compiler exit '+r.status+' '+stop);
    if (name==='original') readReplayMesh(images);
    if (name==='both') {
      delete env.L2_BSP_PREVIEW_DIRECTORY;
      delete env.L2_BSP_HISTORY_PROBES;
      args[4] = join(dir,'strict-output');
      const strict = spawnSync(compiler,args,{env,encoding:'utf8',windowsHide:true,maxBuffer:16*1024*1024});
      if (strict.error) throw strict.error;
      write(dir,'strict.log',strict.stderr);
      if (strict.status!==1 || !strict.stderr.trimEnd().endsWith('Error: "solid render precision loss"') ||
          existsSync(args[4])) throw Error('Expected strict rejection before export');
    }
    results.runs[name] = {changes,geometry:hash(geometry),stop};
    console.log(name,stop);
  }
  write(root,'runs.json',JSON.stringify(results,null,2));
}

if (process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href) {
  const [exe,preview,label,...extra] = process.argv.slice(2);
  if (!label || extra.length) throw Error('Expected compiler, pinned V198 preview and v222-* directory name');
  run(exe,preview,label);
}

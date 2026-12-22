import fs from 'node:fs';
import {scanPackage} from './materials/package-tables.mjs';
import {geometry} from './usx-geometry.mjs';
import {clientFile} from '../../scripts/client-sources.mjs';
import {normalEvidence} from './usx-normal-diagnostics.mjs';

const rows=[],rejected=[];
const summary={packages:0,models:0,pairedModels:0,oppositePairs:0,short:0,negative:0,nearTangent:0,noDirection:0};
for(const file of fs.readdirSync(clientFile('StaticMeshes')).filter(f=>/\.usx$/i.test(f))){
  summary.packages++;
  let raw;
  const pkg=scanPackage(fs.readFileSync(clientFile('StaticMeshes/'+file)),file,
    {textureMetadata:false,onPackage:r=>raw=r});
  for(const e of pkg.exports.filter(e=>e.classPath==='Engine.StaticMesh')){
    summary.models++;
    let g;
    try{g=geometry(pkg,raw,e,true);}
    catch(err){
      if(!err.problems)throw err;
      rejected.push(e.path);
      continue;
    }
    if(!g.shortNormals.length&&!g.zeroNormals.length)continue;
    const stats=normalEvidence(g);
    if(stats.oppositePairs)summary.pairedModels++;
    for(const [key,value] of Object.entries(stats))summary[key]+=value;
    rows.push({path:e.path,...stats});
  }
}
console.log(JSON.stringify({summary,rejected,rows}));

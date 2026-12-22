import fs from 'node:fs';
import {scanPackage} from './materials/package-tables.mjs';
import {geometry} from './usx-geometry.mjs';
import {clientFile} from '../../scripts/client-sources.mjs';
import {meshInputs} from '../../scripts/asset-library.mjs';
import {importGraph} from '../../web/material-import.mjs';
import {lower} from '../../web/material-model.mjs';

import {classify,bindingEvidence} from './usx-uv-diagnostics.mjs';

// Resolve source links only. No user overrides, texture baking or publication.
const revision=JSON.parse(fs.readFileSync('content/.registry/registry.json')).current;
const {byId}=meshInputs('.',revision);
const paths=new Map();
for(const a of byId.values()){
  const key=a.path.toLowerCase();
  paths.set(key,paths.has(key)?null:a);
}

// Only inspect UTX export names in the configured client's texture directory.
const textureFiles=new Map(),exportsByFile=new Map();
const dir=clientFile('Textures');
if(dir&&fs.existsSync(dir)){
  for(const name of fs.readdirSync(dir)){
    const key=name.toLowerCase();
    if(key.endsWith('.utx'))textureFiles.set(key,textureFiles.has(key)?null:name);
  }
}
function lookup(path){
  if(!path)return 'empty';
  const key=path.split('.')[0].toLowerCase()+'.utx';
  if(!textureFiles.has(key))return 'no-utx';
  const file=textureFiles.get(key);
  if(!file)return 'ambiguous-utx';
  if(!exportsByFile.has(file)){
    const source=clientFile('Textures/'+file);
    if(!source)return 'unavailable';
    const pkg=scanPackage(fs.readFileSync(source),file,{textureMetadata:false});
    exportsByFile.set(file,new Set(pkg.exports.map(e=>e.path.toLowerCase())));
  }
  return exportsByFile.get(file).has(path.toLowerCase())?'present-in-utx':'absent-in-utx';
}
async function inspect(path){
  if(!path)return 'empty';
  const a=paths.get(path.toLowerCase());
  if(!a)return 'unknown';
  if(a.kind==='texture')return 'texture';
  try{
    const g=await importGraph(a,byId,async t=>({image:t.id.repeat(4)}));
    const {uvChannel,secondaryUV,maskUV,missingUV}=lower(g);
    return missingUV?'unknown':Math.max(uvChannel??0,secondaryUV??0,maskUV??0);
  }catch(e){return 'unsupported: '+e.message;}
}
const rows=[],errors=[];
const summary={packages:0,models:0,required:0,overruns:0,status:{}};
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
      errors.push({path:e.path,...err});
      continue;
    }
    if(!g.partialUV.length)continue;
    const slots=[];
    for(const {slot,material,faces,hi} of g.sections){
      if(faces)slots.push({slot,path:material.path,hi,need:await inspect(material.path)});
    }
    const usage=classify(g.partialUV,slots);
    for(const slot of slots){
      if(slot.need!=='texture'&&!Number.isInteger(slot.need)){
        slot.evidence=bindingEvidence(slot.path,paths,byId,lookup);
      }
    }
    summary.required+=usage.required;
    summary.overruns+=usage.overruns;
    summary.status[usage.status]=(summary.status[usage.status]??0)+1;
    rows.push({restoredUV1:g.partialUV[0][0]===1&&g.additional.length>0,usage,path:e.path,count:g.count,partial:g.partialUV,slots});
  }
}
console.log(JSON.stringify({revision,summary,errors,rows}));

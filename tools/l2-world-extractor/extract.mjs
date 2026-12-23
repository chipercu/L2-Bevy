import {exportTextures} from './textures.mjs';
import fs from 'node:fs';
import path from 'node:path';
import {execFileSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';
const diagnostic=fileURLToPath(new URL("../../.local/editor-tools/l2-diagnostics"+(process.platform==="win32"?".exe":""),import.meta.url));
import {openPackage} from './legacy/unreal-package.mjs';
import {readExportObject} from './legacy/unreal-props.mjs';
import {extractTerrainFromUnr} from './legacy/height-from-unr.mjs';
const json=(p,v)=>fs.writeFileSync(p,JSON.stringify(v,null,2));
export function inventory(root){const files=[]; for(const dir of ['Maps','Textures','StaticMeshes','System','Animations','Sounds','SysTextures']){const p=path.join(root,dir);if(fs.existsSync(p))for(const e of fs.readdirSync(p,{withFileTypes:true}))if(e.isFile()&&/\.(unr|utx|usx|u|ukx|uax)$/i.test(e.name))files.push(path.join(p,e.name));}return files;}
function load(file){const b=fs.readFileSync(file);const h=b.subarray(0,28).toString('utf16le');if(!['Lineage2Ver111','Lineage2Ver121'].includes(h))throw Error('Unsupported header: '+h);const p=openPackage(file);for(const e of p.exports)if(e.size<0||(e.size>0&&(e.dataOffset<0||e.dataOffset+e.size>p.data.length)))throw Error('Invalid export range');return p;}
function dependencies(files,maps){
 return JSON.parse(execFileSync(diagnostic,['archive-dependencies'],{
   input:JSON.stringify([files,maps]),maxBuffer:128*1024*1024,windowsHide:true
 }));
}
export function regionDependencies(files,maps){
 return dependencies(files,maps).region;
}
export function run({client,map,output,preparedTextures=null,modes=['raw','terrain','actors','dependencies']}){const files=inventory(client);const file=files.find(f=>path.basename(f).toLowerCase()===map.toLowerCase()&&/\.unr$/i.test(f));if(!file)throw Error('Map not found');const p=load(file);fs.mkdirSync(output,{recursive:true});const final=path.join(output,'source','Maps',path.parse(map).name);fs.mkdirSync(path.dirname(final),{recursive:true});const out=fs.mkdtempSync(path.join(path.dirname(final),'.stage-'));try{if(fs.existsSync(final))fs.cpSync(final,out,{recursive:true});const report={map,output:final,exporterVersion:"0.2.12",decoderRevision:5,version:p.version,license:p.license,names:p.names.length,imports:p.imports.length,exports:p.exports.length,warnings:[],modes};const save=(n,v)=>json(path.join(out,n),v);
let textureRegistry=[];if(!modes.includes('textures'))try{textureRegistry=JSON.parse(fs.readFileSync(path.join(output,'texture-registry.json'),'utf8'));}catch(e){if(e.code!=='ENOENT')throw e;}if(modes.includes('textures')){const r=textureRegistry=(preparedTextures??exportTextures(files,output));report.textures={total:r.length,success:r.filter(x=>!x.error).length,errors:r.filter(x=>x.error)};}
if(modes.includes('raw')){
  // Build separately so a failed export cannot change the previous archive.
  const temp=fs.mkdtempSync(path.join(out,'.raw-'));
  const generated=path.join(temp,'generated');
  report.sha256=execFileSync(diagnostic,['archive-raw',file,generated],{encoding:'utf8',windowsHide:true}).trim();
  const raw=path.join(out,'raw');
  fs.mkdirSync(raw,{recursive:true});
  for(const name of fs.readdirSync(generated))fs.renameSync(path.join(generated,name),path.join(raw,name));
  fs.rmdirSync(generated);
  fs.rmdirSync(temp);
}
if(modes.includes('dependencies')){
 const {results}=dependencies(files,[path.basename(file)]);
 save('dependencies.json',results);
 report.dependencyPackages=results.length;
 report.unresolvedDependencies=results.flatMap(x=>x.links||[]).filter(x=>x.status!=='found').length;
}
if(modes.includes('actors')||modes.includes('terrain')){const objects=[];for(const [i,e] of p.exports.entries()){if(!e.size)continue;const cls=p.objectName(e.classRef);if(!modes.includes('actors')&&!/TerrainInfo$/i.test(cls))continue;try{objects.push({index:i+1,...readExportObject(p,e)});}catch(err){objects.push({index:i+1,className:cls,error:err.message});}}if(modes.includes('actors'))save('objects.json',objects);const terrains=objects.filter(x=>/TerrainInfo$/i.test(x.className));save('terrain-properties.json',terrains);save('vegetation.json',terrains.map(x=>({index:x.index,name:x.name,layers:x.props?.DecoLayers??null})));const region=out;fs.mkdirSync(region,{recursive:true});const lookup=new Map(textureRegistry.map(x=>[x.ref.toLowerCase(),x]));const links=terrains.map(t=>({index:t.index,layers:t.props?.Layers??null,decoLayers:t.props?.DecoLayers??null}));json(path.join(region,'terrain-layers.json'),links);const refs=new Set();for(const t of links)for(const l of [...(t.layers||[]),...(t.decoLayers||[])])if(l)for(const k of ['Texture','AlphaMap','DensityMap','ScaleMap','ColorMap'])if(typeof l[k]==='string')refs.add(l[k]);const bindings=[...refs].map(ref=>({ref,texture:lookup.get(ref.toLowerCase())??null}));json(path.join(region,'texture-bindings.json'),bindings);report.unresolvedTerrainTextures=bindings.filter(x=>!x.texture||x.texture.error).map(x=>x.ref);report.propertyErrors=objects.filter(x=>x.error).length;report.warnings.push('Property decoding is best effort; raw bytes are authoritative.');}
if(modes.includes('terrain')){try{const r=extractTerrainFromUnr({unrFile:file,client});if(!r.ok)throw Error(r.error);const region=out;fs.mkdirSync(region,{recursive:true});fs.writeFileSync(path.join(region,'height.bin'),r.bin);report.height={width:r.width,height:r.height,zMin:r.zMin,zMax:r.zMax};report.warnings.push(...r.groundWarnings.filter(w=>!textureRegistry.some(t=>!t.error&&w.endsWith("нет диффуза базы "+t.ref))));if(r.ground)save('ground-legacy.json',r.ground);}catch(e){report.warnings.push('Terrain: '+e.message);report.terrainFailed=true;}}
if(report.terrainFailed)throw Error(report.warnings.join('; '));save('report.json',report);const backup=final+'.previous';if(fs.existsSync(backup))throw Error('Recovery directory exists: '+backup);if(fs.existsSync(final))fs.renameSync(final,backup);try{fs.renameSync(out,final);}catch(e){if(fs.existsSync(backup))fs.renameSync(backup,final);throw e;}fs.rmSync(backup,{recursive:true,force:true});return report;}finally{fs.rmSync(out,{recursive:true,force:true});}}

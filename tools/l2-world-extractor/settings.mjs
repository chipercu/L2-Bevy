import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
const dir=process.env.L2_EXTRACTOR_CONFIG_DIR || path.join(process.env.LOCALAPPDATA || path.join(os.homedir(),'.config'),'L2WorldExtractor');
export const file=path.join(dir,'settings.json');
const modes=['raw','dependencies','terrain','actors','textures'];
export function normalize(a){if(!a||typeof a!=='object'||Array.isArray(a))throw Error('Invalid settings');return {version:1,textureProfile:a.textureProfile==='archive'?'archive':'standard',textureScope:a.textureScope==='all'?'all':'region',texturePolicy:['full','retry'].includes(a.texturePolicy)?a.texturePolicy:'incremental',client:typeof a.client==='string'?a.client:'',output:typeof a.output==='string'?a.output:'',map:typeof a.map==='string'?a.map:'',maps:Array.isArray(a.maps)?[...new Set(a.maps.filter(x=>typeof x==='string'))].slice(0,1000):[],modes:Array.isArray(a.modes)?modes.filter(m=>a.modes.includes(m)):modes};}
export function load(){try{return normalize(JSON.parse(fs.readFileSync(file,'utf8')))}catch(e){if(e.code==='ENOENT')return null;throw e;}}
export function save(a){const s=normalize(a);fs.mkdirSync(dir,{recursive:true});const tmp=file+'.tmp';fs.writeFileSync(tmp,JSON.stringify(s,null,2)+'\n',{mode:0o600});fs.renameSync(tmp,file);return s;}

import path from 'node:path';
import fs from 'node:fs/promises';

export function inside(base,file){
  const relative=path.relative(base,file);
  return relative==='' || (!path.isAbsolute(relative)&&relative!=='..'&&!relative.startsWith('..'+path.sep));
}
export function sensitivePath(file){
  return /(?:^|[\\/])(?:security-local|credentials|secrets)(?:[\\/]|$)/i.test(file) ||
    /\.(?:pem|key|p12|pfx|crt|cer|sql|sqlite|sqlite3|db|bak|log|map|tmp)$/i.test(file);
}
export function locateStatic(url,root,assets){
  const rel=decodeURIComponent(url.split('?')[0]);
  if(!rel.startsWith('/') || /[\\:\x00-\x1f\x7f]/.test(rel) ||
     rel.split('/').some(part=>part.startsWith('.') || /[. ]$/.test(part))) return null;
  const asset=rel==='/assets'||rel.startsWith('/assets/');
  const base=asset?assets:root;
  const tail=asset?rel.slice('/assets'.length):rel==='/'?'/index.html':rel;
  const file=path.resolve(base,'.'+tail);
  return inside(base,file)&&!sensitivePath(path.relative(base,file))?{base,file}:null;
}
export async function resolveStatic(target){
  const [base,file]=await Promise.all([fs.realpath(target.base),fs.realpath(target.file)]);
  if(!inside(base,file)||sensitivePath(path.relative(base,file))||path.relative(base,file).split(path.sep).some(part=>part.startsWith('.'))) return null;
  return file;
}

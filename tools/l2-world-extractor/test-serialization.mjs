import assert from 'node:assert/strict';
import path from 'node:path';
import {openPackage} from './legacy/unreal-package.mjs';
import {readTexture,rgba} from './textures.mjs';
for(const file of process.argv.slice(2)){
 const p=openPackage(file),formats={};let count=0;
 for(const e of p.exports){if(p.objectName(e.classRef)!=='Engine.Texture')continue;
 const {f,mips,palette}=readTexture(p,e);const m=mips[0];assert.equal(rgba(m,f,palette).length,m.w*m.h*(f===10?2:4));formats[f]=(formats[f]||0)+1;count++;}
 console.log(JSON.stringify({file:path.basename(file),version:p.version,license:p.license,count,formats}));
}

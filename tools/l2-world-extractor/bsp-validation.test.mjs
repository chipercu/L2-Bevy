import test from 'node:test';
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {encodeGeometry} from './legacy/bsp-binary.mjs';
import {candidateReview} from './legacy/bsp-candidate.mjs';
import {validateBspContents} from '../diagnostic-client.mjs';
const sha=bytes=>createHash('sha256').update(bytes).digest('hex');
const sourceHash='a'.repeat(64);
const polygon={materialRef:-1,flags:0,base:[0,0,0],normal:[0,0,1],textureU:[1,0,0],textureV:[0,1,0],vertices:[[0,0,0],[1,0,0],[0,1,0]]};
const report={schemaVersion:1,complete:true,coordinateSystem:'UE source units',sourceSha256:sourceHash,brushes:[{ref:7,orderIndex:0,name:'Brush7',csgOper:1,modelRef:3,polysRef:4,polygons:[polygon]}]};
const transform={location:[100,200,300],prePivot:[1,2,3],mainScale:{scale:[1,1,1],shearRate:0},postScale:{scale:[1,1,1],shearRate:0},rotation:null,rawCsg:{type:1,rawHex:'01'}};
const audit={complete:true,sourceSha256:sourceHash,version:123,license:37,brushes:[{ref:7,orderIndex:0,modelRef:3,polysRef:4,transform}]};
const policy={rotation:'assume-zero',pivot:'location-minus-prepivot',order:'level-array',operations:{1:'union'}};
const json=Buffer.from(JSON.stringify(report));
const geometry=encodeGeometry(report);
function prepared(){
 const review=candidateReview(report,geometry,audit,policy,[2000,3000,4000]);
 // Frozen synthetic Brush7 output of the old resolver. The validator must
 // reject mutations independently of the Rust producer.
 const overlay=Buffer.from('QlNFMWonmj6TPUV4r/Rl9nmXpk7YEiKoBUnBOT4ZBtDyA+xKAAAAAABAn0AAAAAAAHCnQAAAAAAAQK9AAQAAAAcAAAAAAAAAAADwPwAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAPA/AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA8D8AAAAAAMBYQAAAAAAAwGhAAAAAAACQckA=','base64');
 const ops=Buffer.of(0);
 const members={'editable.json':json,'geometry.bsp1':geometry,'reviewed.bse1':overlay,'operations.bin':ops};
 const manifest={experimental:true,sourceSha256:sourceHash,files:Object.fromEntries(Object.entries(members).map(([name,value])=>[name,{bytes:value.length,sha256:sha(value)}]))};
 return {editable:json,geometry,reviewed:overlay,operations:ops,manifest,review};
}
test('candidate passes explicit origin into BSE1; validates complete prepared bundle',()=>{
 const a=prepared();
 assert.deepEqual(a.review.origin,[2000,3000,4000]);
 assert.equal(a.reviewed.readDoubleLE(36),2000);
 assert.equal(a.reviewed.readDoubleLE(44),3000);
 assert.equal(a.reviewed.readDoubleLE(52),4000);
 assert.deepEqual(validateBspContents(a),{brushes:1,geometrySha256:sha(geometry),experimental:true});
 assert.equal(validateBspContents({...a,manifest:null}).experimental,false);
});
test('rejects BSP source, CSG operation and overlay inconsistencies',()=>{
 const a=prepared();
 assert.throws(()=>validateBspContents({...a,geometry:Buffer.from('bad')}),/geometry mismatch/);
 assert.throws(()=>validateBspContents({...a,operations:Buffer.of(5)}),/Unsupported CSG/);
 assert.throws(()=>validateBspContents({...a,operations:Buffer.alloc(0)}),/empty/);
 const swapped=Buffer.from(a.reviewed);swapped.writeInt32LE(999,64);
 assert.throws(()=>validateBspContents({...a,reviewed:swapped}),/brush order/);
 const mismatch=Buffer.from(a.reviewed);mismatch[4]^=1;
 assert.throws(()=>validateBspContents({...a,reviewed:mismatch}),/digest mismatch/);
 const invalidManifest={...a.manifest,sourceSha256:'0'.repeat(64)};
 assert.throws(()=>validateBspContents({...a,manifest:invalidManifest}),/source mismatch/);
 const stale={...a.manifest,files:{...a.manifest.files,'operations.bin':{bytes:1,sha256:'0'.repeat(64)}}};
 assert.throws(()=>validateBspContents({...a,manifest:stale}),/manifest member mismatch/);
});
test('rejects malformed or missing per-region affine origin',()=>{
 assert.throws(()=>candidateReview(report,geometry,audit,policy,[1,2]),/origin/);
 assert.throws(()=>candidateReview(report,geometry,audit,policy,[1,Infinity,3]),/origin/);
 assert.throws(()=>candidateReview(report,geometry,audit,{...policy,operations:{}},[0,0,0]),/CSG decision/);
});

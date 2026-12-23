import test from 'node:test';
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {encodeGeometry} from './legacy/bsp-binary.mjs';
import {candidateReview} from './legacy/bsp-candidate.mjs';
import {validateBspContents} from '../diagnostic-client.mjs';
import {prepareBsp,defaultReviewedCapFor,validateDiagnosticOutcome} from './bsp-pipeline.mjs';
import {mkdtempSync,mkdirSync,writeFileSync,rmSync,existsSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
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

test('automatic BSP preflight protects original client and rejects unsafe policy/output',async()=>{
 const root=mkdtempSync(join(tmpdir(),'bsp-auto-guard-'));
 try{
   const client=join(root,'client'),maps=join(client,'Maps');
   mkdirSync(maps,{recursive:true});
   const source=join(maps,'18_22.unr');writeFileSync(source,'synthetic-only');
   const policyFile=join(root,'policy.json');writeFileSync(policyFile,JSON.stringify(policy));
   const inside=join(client,'output');
   await assert.rejects(prepareBsp({mode:'experimental',source,output:inside}),/outside original client/);
   assert.equal(existsSync(inside+'.bundle'),false);
   const outside=join(root,'output');
   await assert.rejects(prepareBsp({mode:'experimental',source,output:outside,policyFile}),/explicit finite policy.origin/);
   assert.equal(existsSync(outside+'.bundle'),false);
   mkdirSync(outside);
   await assert.rejects(prepareBsp({mode:'experimental',source,output:outside,policyFile}),/Destination already exists/);
 }finally{rmSync(root,{recursive:true,force:true});}
});

test('reviewed Brush78 cap is automatic only for explicitly selected 17_22 UNR',()=>{
 const cap=defaultReviewedCapFor({auto:true,source:'C:/LineageII/Maps/17_22.unr'});
 assert.match(cap,/17_22-brush78-cap\.txt$/);
 assert.equal(defaultReviewedCapFor({auto:false,source:'C:/LineageII/Maps/17_22.unr'}),null);
 assert.equal(defaultReviewedCapFor({auto:true,source:'C:/LineageII/Maps/17_23.unr'}),null);
 assert.equal(defaultReviewedCapFor({auto:true,source:'C:/LineageII/Maps/17_22.unr',reviewedCap:'custom.txt'}),null);
 assert.equal(defaultReviewedCapFor({auto:true,source:'C:/LineageII/Maps/18_22.unr'}),null);
});

test('BSP compiler errors expose the primary failure, even when preview markers are missing',()=>{
 const status={code:1,missing:['DIAGNOSTIC_ONLY.txt (not generated)','index.bsi1 (not generated)'],compileTail:'CSG failed: unclosed brush',processTail:'PowerShell exit 1',compileLog:'E:/bsp/compile.log'};
 assert.throws(()=>validateDiagnosticOutcome(status),e=>e.message.includes('BSP experimental compiler exit 1')&&e.message.includes('unclosed brush')&&e.message.includes('DIAGNOSTIC_ONLY.txt')&&e.message.includes('compile.log')&&!e.message.includes('ENOENT'));
 assert.throws(()=>validateDiagnosticOutcome({...status,code:0}),/returned success without required diagnostic package/);
 assert.throws(()=>validateDiagnosticOutcome({...status,code:1,compileTail:'contact collision precision loss'}),/Missing:/);
 assert.deepEqual(validateDiagnosticOutcome({code:1,missing:[],compileTail:'contact collision precision loss'}),{strictCompilePass:false,diagnosticOnly:true});
 assert.deepEqual(validateDiagnosticOutcome({code:0,missing:[]}),{strictCompilePass:true,diagnosticOnly:true});
 assert.throws(()=>validateDiagnosticOutcome({code:null,missing:[]}),/terminated/);
});

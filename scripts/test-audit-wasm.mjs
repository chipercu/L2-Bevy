import test from 'node:test';
import assert from 'node:assert/strict';
import {auditWasm} from './audit-wasm.mjs';
const header=Buffer.from([0,97,115,109,1,0,0,0]);
function custom(name){
 const bytes=Buffer.from(name);
 return Buffer.concat([Buffer.from([0,bytes.length+1,bytes.length]),bytes]);
}
test('accepts valid module without forbidden metadata',()=>{
 assert.equal(auditWasm(header).passed,true);
 assert.equal(auditWasm(Buffer.concat([header,custom('other')])).passed,true);
});
test('rejects name and producers metadata',()=>{
 const report=auditWasm(Buffer.concat([header,custom('name'),custom('producers')]));
 assert.equal(report.passed,false);
 assert.deepEqual(report.forbiddenSections,['name','producers']);
});
test('rejects malformed module',()=>{
 assert.throws(()=>auditWasm(Buffer.from([0,97,115])),/Invalid WASM/);
});

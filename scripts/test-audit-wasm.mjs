import test from 'node:test';
import assert from 'node:assert/strict';
import {spawnSync} from "node:child_process";
import path from "node:path";
function auditWasm(input){
 const result=spawnSync(path.resolve(".local/editor-tools/l2-build.exe"),["audit-wasm","-"],{input,windowsHide:true,encoding:"utf8"});
 if(!result.stdout)throw Error(result.stderr);
 const report=JSON.parse(result.stdout);
 assert.equal(result.status===0,report.passed);
 return report;
}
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

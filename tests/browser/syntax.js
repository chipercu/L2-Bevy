import {test,assert} from './harness.js';

// Chrome parses the entire module before resolving imports. Stop before evaluation.
async function parseOnly(source){
 const blob=new Blob(['import "__syntax_check__";\n',source.replace(/^#![^\n]*/, '')],{type:'text/javascript'});
 const url=URL.createObjectURL(blob);
 try{await import(url)}finally{URL.revokeObjectURL(url)}
}

test('Chrome parses BSP visibility runner and extractor UI',async()=>{
 await assert.rejects(parseOnly('const ='),SyntaxError);
 for(const file of ['tools/bsp-visibility-browser.mjs','tools/l2-world-extractor/web/app.js']){
   const response=await fetch('../../'+file);
   assert.equal(response.status,200);
   await assert.rejects(parseOnly(await response.text()),/__syntax_check__/);
 }
});

test('Chrome parses web and scripts modules',async()=>{
 const response=await fetch('./modules.json');
 assert.equal(response.status,200);
 const modules=await response.json();
 assert.ok(modules.some(([name])=>name==='web/bsp-scene.mjs'));
 for(const [name,source] of modules){
   try{await assert.rejects(parseOnly(source),/__syntax_check__/)}
   catch(e){throw Error(name+': '+e)}
 }
});

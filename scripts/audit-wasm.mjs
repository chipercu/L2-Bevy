import fs from 'node:fs/promises';
import path from 'node:path';
import {fileURLToPath} from 'node:url';

export function auditWasm(bytes){
 if(!WebAssembly.validate(bytes))throw Error('Invalid WASM module');
 const module=new WebAssembly.Module(bytes);
 const forbidden=['name','producers'];
 const present=forbidden.filter(name=>WebAssembly.Module.customSections(module,name).length>0);
 return {bytes:bytes.byteLength,forbiddenSections:present,exports:WebAssembly.Module.exports(module).map(({name,kind})=>({name,kind})),imports:WebAssembly.Module.imports(module).length,passed:present.length===0};
}
if(process.argv[1]&&path.resolve(process.argv[1])===fileURLToPath(import.meta.url)){
 if(process.argv.length!==3)throw Error('Usage: node scripts/audit-wasm.mjs module.wasm');
 const report=auditWasm(await fs.readFile(process.argv[2]));
 console.log(JSON.stringify(report,null,2));
 if(!report.passed)process.exitCode=1;
}

const tests=[];
export function test(name,run){tests.push({name,run})}
function check(ok,message){if(!ok)throw Error(message||'Assertion failed')}
function equal(a,b){
 if(Object.is(a,b))return true;
 if(!a||!b||typeof a!=='object'||typeof b!=='object'||Object.getPrototypeOf(a)!==Object.getPrototypeOf(b))return false;
 if(a instanceof Map){
  return a.size===b.size&&Array.from(a).every(([k,v])=>b.has(k)&&equal(v,b.get(k)));
 }
 if(ArrayBuffer.isView(a)){
  if(a.byteLength!==b.byteLength)return false;
  const right=new Uint8Array(b.buffer,b.byteOffset,b.byteLength);
  return new Uint8Array(a.buffer,a.byteOffset,a.byteLength).every((v,i)=>v===right[i]);
 }
 if(Array.isArray(a)&&a.length!==b.length)return false;
 if(!Array.isArray(a)&&![Object.prototype,null].includes(Object.getPrototypeOf(a)))throw Error('Unsupported comparison '+a.constructor.name);
 return Object.keys(a).length===Object.keys(b).length&&Object.keys(a).every(k=>Object.hasOwn(b,k)&&equal(a[k],b[k]));
}
function expected(e,pattern){
 if(!pattern)return;
 if(pattern instanceof RegExp?pattern.test(String(e)):e instanceof pattern)return;
 throw e;
}
export const assert=Object.assign(check,{
 ok:check,
 equal(a,b,msg){check(Object.is(a,b),msg||`Expected ${b}, got ${a}`)},
 notEqual(a,b){check(!Object.is(a,b),'Expected distinct values')},
 deepEqual(a,b){if(!equal(a,b))throw Error(`Expected ${JSON.stringify(b)}, got ${JSON.stringify(a)}`)},
 throws(fn,pattern){try{fn()}catch(e){return expected(e,pattern)}throw Error('Expected exception')},
 async rejects(value,pattern){try{await(typeof value==='function'?value():value)}catch(e){return expected(e,pattern)}throw Error('Expected rejection')},
 match(s,re){check(re.test(s),`${s} does not match ${re}`)},
 doesNotMatch(s,re){check(!re.test(s),`${s} matches ${re}`)}
});
export async function keys(){
 const pair=await crypto.subtle.generateKey('Ed25519',true,['sign','verify']);
 return {privateKey:pair.privateKey,publicKey:new Uint8Array(await crypto.subtle.exportKey('spki',pair.publicKey))};
}
export async function signRelease(value,key){
 const payload=JSON.stringify(value);
 const bytes=new Uint8Array(await crypto.subtle.sign('Ed25519',key,new TextEncoder().encode(payload)));
 return {schema:1,payload,signature:Array.from(bytes,n=>n.toString(16).padStart(2,'0')).join('')};
}
export async function run(){
 const failures=[];
 for(const {name,run} of tests){
  const cleanup=[];
  try{await run({after:fn=>cleanup.push(fn)})}
  catch(e){failures.push(name+' — '+e.stack)}
  finally{for(const fn of cleanup.reverse())await fn()}
 }
 return {count:tests.length,failures};
}

// Single-flight latest-wins browser transport. Caller verifies source identity.
export class BspWorkerClient{
 constructor({url=new URL('./worker.mjs',import.meta.url),timeout=30000,onResult=()=>{},onError=()=>{}}={}){
 this.url=url;this.timeout=timeout;this.onResult=onResult;this.onError=onError;this.revision=0;this.pending=null;this.active=null;this.worker=null;this.closed=false;
 }
 submit(request){
 if(this.closed)throw Error('closed');
 if(this.revision===Number.MAX_SAFE_INTEGER)throw Error('revision exhausted');
 const {geometry,overlay,operations,budget,repairBudget}=request;
 if(!(geometry instanceof Uint8Array)||geometry.byteLength>64*1024*1024||!(overlay instanceof Uint8Array)||overlay.byteLength>1000064||!(operations instanceof Uint8Array)||operations.byteLength>10000)throw Error('request size');
 this.pending={revision:++this.revision,geometry:geometry.slice(),overlay:overlay.slice(),operations:operations.slice(),budget,repairBudget};this.dispatch();return this.revision;
 }
 dispatch(){
 if(this.closed||this.active||!this.pending)return;
 const job=this.pending;this.pending=null;this.active=job.revision;
 try{
 if(!this.worker){
 const w=new Worker(this.url,{type:'module'});this.worker=w;
 w.onmessage=({data})=>{if(this.worker===w&&data.revision===this.active)this.finish(data);};
 w.onerror=()=>{if(this.worker===w)this.fail('worker error');};
 w.onmessageerror=()=>{if(this.worker===w)this.fail('worker message error');};
 }
 this.timer=setTimeout(()=>this.fail('worker timeout'),this.timeout);
 this.worker.postMessage(job,[job.geometry.buffer,job.overlay.buffer,job.operations.buffer]);
 }catch(error){this.fail(String(error));}
 }
 finish(data){
 clearTimeout(this.timer);this.active=null;
 try{if(data.revision===this.revision){if(data.error)this.onError(data.error);else this.onResult(data.revision,data.bytes);}}finally{this.dispatch();}
 }
 fail(error){
 this.worker?.terminate();this.worker=null;
 if(this.active!==null)this.finish({revision:this.active,error});
 }
 close(){this.closed=true;clearTimeout(this.timer);this.worker?.terminate();this.worker=null;this.pending=null;this.active=null;}
}

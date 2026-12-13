// Budget covers declared payload sizes, not total process memory.
export class AssetScheduler {
  constructor({concurrency=4, budget=64*1024*1024, maxQueued=1024, queueTimeoutMs=60000}={}) {
    this.concurrency=concurrency; this.budget=budget; this.maxQueued=maxQueued; this.queueTimeoutMs=queueTimeoutMs; this.queueTimeouts=0;
    this.queue=[]; this.active=0; this.bytes=0; this.closed=false;
  }
  run(bytes, task) {
    if (this.closed) return Promise.reject(Error('Scheduler closed'));
    if (!Number.isSafeInteger(bytes) || bytes<0) return Promise.reject(Error('Invalid payload size'));
    if (this.queue.length>=this.maxQueued) return Promise.reject(Error('Asset backlog full'));
    return new Promise((resolve,reject)=>{
      const job={bytes,task,resolve,reject,timer:null};
      job.timer=setTimeout(()=>{
        const index=this.queue.indexOf(job);
        if (index<0) return;
        this.queue.splice(index,1);
        this.queueTimeouts++;
        reject(Error('Asset queue timeout'));
        this.drain();
      },this.queueTimeoutMs);
      this.queue.push(job); this.drain();
    });
  }
  drain() {
    while (!this.closed && this.queue.length && this.active<this.concurrency) {
      const job=this.queue[0];
      // A single oversized resource may run alone to avoid deadlock.
      if (this.active && this.bytes+job.bytes>this.budget) break;
      this.queue.shift(); clearTimeout(job.timer); this.active++; this.bytes+=job.bytes;
      Promise.resolve().then(job.task).then(job.resolve,job.reject).finally(()=>{
        this.active--; this.bytes-=job.bytes; this.drain();
      });
    }
  }
  close() {
    this.closed=true;
    for (const job of this.queue.splice(0)) {clearTimeout(job.timer); job.reject(Error('Scheduler closed'));}
  }
  status() { return {queued:this.queue.length,active:this.active,activeBytes:this.bytes,budget:this.budget,queueTimeouts:this.queueTimeouts}; }
}

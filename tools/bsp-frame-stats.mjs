// Timings are intervals between Bevy updates, not GPU durations.
export const sampleCount = 240;
export function runOptions(extra) {
  const bench=extra.includes('--bench'), serve=extra.includes('--serve');
  const duration=extra.filter(x=>/^--minutes=([1-9]|[1-5][0-9]|60)$/.test(x));
  if (duration.length>1 || duration.length && !bench ||
      Number(bench)+Number(serve)+duration.length!==extra.length)
    throw Error('Expected [--bench [--minutes=1..60]] [--serve]');
  return {bench,serve,durationMs:duration.length?Number(duration[0].split('=')[1])*60000:0};
}
export function benchmarkFrames(frames) {
  const plan = [];
  for (const view of ['portal0','portal1247']) {
    const modes = ['open','single','split'].map(mode=>{
      const name = view+'-'+mode;
      const frame = frames.find(f=>f.name===name);
      if (!frame || frame.outside) throw Error('Missing benchmark view '+name);
      return frame;
    });
    plan.push(...modes,...[...modes].reverse());
  }
  return plan;
}

export function statistics(ticks,count=sampleCount) {
  if (!Array.isArray(ticks) || ticks.length!==count+1 || !ticks.every(Number.isFinite))
    throw Error('Incomplete timestamps');
  const ms=ticks.slice(1).map((x,i)=>x-ticks[i]);
  if (ms.some(x=>x<=0 || !Number.isFinite(x))) throw Error('Invalid interval');
  ms.sort((a,b)=>a-b);
  const percentile = p=>ms[Math.ceil(count*p/100)-1];
  const elapsedMs = ticks.at(-1)-ticks[0];
  return {count,elapsedMs,updatesPerSecond:1000*count/elapsedMs,
    p50:percentile(50),p95:percentile(95),p99:percentile(99),max:ms.at(-1),
    over33:ms.filter(x=>x>1000/30).length};
}

export function summarizeRun(frames,shots,telemetry) {
  const rows = [], first = new Map();
  for (const [i,{name}] of frames.entries()) {
    const data=telemetry.get(i);
    if (!data || !data.device?.backend || !Number.isSafeInteger(data.heapBytes) || data.heapBytes<=0)
      throw Error('Missing Bevy metadata '+i);
    if (data.interrupted) throw Error('Background or interrupted run '+i);
    const frame=shots.get(i);
    if (!frame || !frame.some((v,k)=>k%4!==3 && v)) throw Error('Missing pixels '+i);
    if (first.has(name) && !first.get(name).equals(frame)) throw Error('Unstable benchmark '+name);
    first.set(name,frame);
    rows.push({name,heapBytes:data.heapBytes,...statistics(data.ticks)});
  }
  return rows;
}

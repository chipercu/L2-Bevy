export function boundaryIssue(points,normal) {
  return boundaryConflicts(points,normal).next().value?.issue??null;
}

// The renderer still rejects the first issue. Diagnostics can inspect both
// turns of an overlapping run, or the individual non-adjacent edge pairs.
export function* boundaryConflicts(points,normal) {
  // Project onto the coordinate plane with the largest absolute normal component.
  const abs = normal.slice(0,3).map(Math.abs);
  const drop = abs.indexOf(Math.max(...abs));
  const p = points.map(v=>v.filter((_,i)=>i!==drop));
  const turn = ([x,y],[u,v],[s,t]) => (u-x)*(t-y)-(v-y)*(s-x);
  const between = (a,b,c) => c.every((x,i)=>Math.min(a[i],b[i])<=x && x<=Math.max(a[i],b[i]));
  let adjacent = false;
  for (let i=0;i<p.length;i++) {
    const a=p[i], b=p[(i+1)%p.length], c=p[(i+2)%p.length];
    if (a.every((x,j)=>x===b[j])) {
      adjacent = true;
      yield {issue:'collapsed',edges:[i]};
    } else if (!turn(a,b,c) && (between(a,b,c) || between(b,c,a))) {
      adjacent = true;
      yield {issue:'backtrack',edges:[i,(i+1)%p.length]};
    }
  }
  if (adjacent) return;
  for (let i=0;i<p.length;i++) {
    const a=p[i], b=p[(i+1)%p.length];
    for (let j=i+2;j<p.length;j++) {
      if (!i && j===p.length-1) continue;
      const c=p[j], d=p[(j+1)%p.length];
      const u=turn(a,b,c), v=turn(a,b,d), s=turn(c,d,a), t=turn(c,d,b);
      if (u*v<0 && s*t<0) yield {issue:'cross',edges:[i,j]};
      else if ((!u && between(a,b,c)) || (!v && between(a,b,d)) ||
          (!s && between(c,d,a)) || (!t && between(c,d,b))) yield {issue:'touch',edges:[i,j]};
    }
  }
}

const sub = (a,b) => a.map((x,i)=>x-b[i]);
const dot = (a,b) => a.reduce((sum,x,i)=>sum+x*b[i],0);
function area(a,b,c,n) {
  const [x,y,z] = sub(b,a), [u,v,w] = sub(c,a);
  return dot([y*w-z*v,z*u-x*w,x*v-y*u],n);
}

export const origin = [-81920,147456,0];
const swap = ([x,y,z]) => [x,z,y];
const local = p => swap(sub(p,origin)).map(x=>Math.fround(x/100));

export function auditFan(points,n) {
  let zero=0, reversed=0;
  for (let i=2;i<points.length;i++) {
    const signed = area(points[0],points[i-1],points[i],n);
    if (signed===0) zero++;
    if (signed<0) reversed++;
  }
  return {zero,reversed};
}

// Maximise the smallest signed double area over all interval splits.
// Swapping Y/Z reverses orientation. Test the actual f32 positions as well.
export function triangulate(points,normal) {
  const render = points.map(local), n = swap(normal);
  const count = points.length;
  if (count<3 || count>15) throw Error('Unexpected diagnostic loop size');
  const sourceIssue = boundaryIssue(points,normal), renderIssue = boundaryIssue(render,n);
  if (sourceIssue || renderIssue) return {sourceIssue,renderIssue};
  const best = Array.from({length:count},()=>Array(count).fill(0));
  const split = Array.from({length:count},()=>[]);
  for (let i=0;i<count-1;i++) best[i][i+1] = Infinity;
  for (let len=2;len<count;len++) {
    for (let a=0,b=len;b<count;a++,b++) {
      for (let k=a+1;k<b;k++) {
        const score = Math.min(best[a][k],best[k][b],
          area(points[a],points[k],points[b],normal),
          1e4*area(render[a],render[b],render[k],n));
        if (score>best[a][b]) {
          best[a][b] = score;
          split[a][b] = k;
        }
      }
    }
  }
  const indices = [];
  function emit(a,b) {
    if (a+1===b) return;
    const k = split[a][b];
    if (k===undefined) throw Error('No positive triangulation');
    indices.push(a,b,k);
    emit(a,k);
    emit(k,b);
  }
  emit(0,count-1);
  return {render,indices};
}

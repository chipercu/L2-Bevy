// All matching X edges, including coincident edges with distinct vertex IDs.
// A crossing triangle is not by itself evidence of an edge.
export function contactEdges(tris,[left,right,y,z]) {
  const spans = [];
  for (const [id,t] of tris.entries()) {
    for (let i=0;i<3;i++) {
      const a=t[i], b=t[(i+1)%3];
      if (a[1]!==y || a[2]!==z || b[1]!==y || b[2]!==z) continue;
      const lo = Math.max(left,Math.min(a[0],b[0]));
      const hi = Math.min(right,Math.max(a[0],b[0]));
      if (lo<hi) spans.push({id,lo,hi,forward:b[0]>a[0]});
    }
  }
  const xs = [...new Set([left,right,...spans.flatMap(s=>[s.lo,s.hi])])].sort((a,b)=>a-b);
  return xs.slice(1).map((hi,i)=>{
    const lo=xs[i], hits=spans.filter(s=>s.lo<=lo && s.hi>=hi);
    return {lo,hi,forward:hits.filter(s=>s.forward).length,count:hits.length};
  });
}

// Orthographic X/Y and X/Z views of the same local window, no depth culling.
export function sectionView(z,v,[left,right,y,h],width) {
  const center=[(left+right)/2,y,h];
  let svg='<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="800" style="background:#102032">';
  for (const [col,tris] of [z,v].entries()) {
    for (const axis of [1,2]) {
      const label=(col?'V198':'Z')+' X'+(axis===1?'Y':'Z')+'  '+width+' m';
      svg+='<svg x="'+col*600+'" y="'+(axis-1)*400+'" width="600" height="400" overflow="hidden">';
      svg+='<text x="15" y="25" fill="white">'+label+'</text>';
      for (const tri of tris) {
        if (center.some((x,k)=>tri.every(p=>p[k]>x+width/2)||tri.every(p=>p[k]<x-width/2))) continue;
        const points=tri.map(p=>[300+(p[0]-center[0])*560/width,200-(p[axis]-center[axis])*560/width]);
        svg+='<polygon points="'+points.join(' ')+'" fill="none" stroke="#51daca" stroke-width="0.8"/>';
      }
      const dx=(right-left)*280/width;
      svg+='<path d="M'+(300-dx)+' 200h'+2*dx+'" stroke="#f97" stroke-dasharray="4 4"/></svg>';
    }
  }
  return svg+'</svg>';
}

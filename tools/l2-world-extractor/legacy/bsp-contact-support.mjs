// Compare the native point with the *incident* source faces only. No snapping.
// Report the two observed distances in world f32, not a weld radius.
function classify(vertices, point) {
  const d2 = vertices.map(v => v.reduce((sum,x,i) => sum + (x-point[i])**2, 0));
  const min = Math.min(...d2);
  if (min === 0) return {kind: 'corner', index: d2.indexOf(0)};
  for (const [i,a] of vertices.entries()) {
    const b = vertices[(i+1)%vertices.length];
    const dir = b.map((x,j) => x-a[j]);
    const delta = point.map((x,j) => x-a[j]);
    const k = dir.findIndex(x => x !== 0);
    if (k < 0 || !(delta[k]/dir[k] > 0 && delta[k]/dir[k] < 1)) continue;
    if (dir.every((x,j) => x*delta[k] === dir[k]*delta[j])) {
      return {kind: 'edge', index: i};
    }
  }
  return {kind: 'other', nearest: d2.indexOf(min), distanceUE: Math.sqrt(min)};
}

export function contactSupport(polygons, positions, brushes, focus) {
  const byRef = new Map(brushes.map(b => [b.ref,b]));
  const incidence = new Map();
  for (const {ids,ref,face} of polygons) {
    for (const id of ids) {
      if (!incidence.has(id)) incidence.set(id,new Map());
      incidence.get(id).set(ref + '/' + face, {ref,face});
    }
  }
  const distances = [1/32,1/64].map(distanceUE => ({
    distanceUE, points: 0, earlier: 0, later: 0, mixed: 0,
  }));
  const details = [];
  for (const [id,faces] of incidence) {
    const rows = [...faces.values()].map(({ref,face}) => {
      const {polygons,sourceProperties:{location,prePivot},orderIndex} = byRef.get(ref);
      const world = polygons[face].vertices.map(v =>
        v.map((x,i) => x + (location[i]-prePivot[i])));
      const rounded = world.map(v => v.map(Math.fround));
      return {ref,face,orderIndex,source: classify(world,positions[id]),
        rounded: classify(rounded,positions[id])};
    });
    if (focus.includes(id)) details.push({id,rows});
    const anchors = rows.filter(r => r.rounded.kind !== 'other');
    for (const bucket of distances) {
      const signs = new Set();
      for (const r of rows) {
        if (r.rounded.distanceUE !== bucket.distanceUE) continue;
        for (const a of anchors) {
          if (a.ref !== r.ref) signs.add(Math.sign(a.orderIndex-r.orderIndex));
        }
      }
      if (signs.size === 0) continue;
      bucket.points++;
      if (signs.size > 1) bucket.mixed++;
      else if (signs.has(-1)) bucket.earlier++;
      else bucket.later++;
    }
  }
  return {distances,details};
}

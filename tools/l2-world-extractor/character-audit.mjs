// Bounded Fighter reader. The audit CLI emits summary data only.
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { scanPackage } from "./materials/package-tables.mjs";

function check(ok, message) {
  if (!ok) throw Error(message);
}

export class Reader {
  constructor(data, entry, names) {
    this.data = data;
    this.names = names;
    this.pos = entry.offset;
    this.end = entry.offset + entry.size;
    check(entry.offset >= 0 && this.end <= data.length, "export bounds");
  }
  take(n) {
    const start = this.pos;
    check(Number.isSafeInteger(n) && n >= 0 && start + n <= this.end, "export bounds at " + start);
    this.pos += n;
    return start;
  }
  byte() { return this.data[this.take(1)]; }
  word() { return this.data.readUInt16LE(this.take(2)); }
  int() { return this.data.readInt32LE(this.take(4)); }
  float() {
    const x = this.data.readFloatLE(this.take(4));
    check(Number.isFinite(x), "nonfinite float");
    return x;
  }
  compact() {
    const first = this.byte();
    let value = first & 63;
    if (first & 64) {
      for (let shift = 6; shift <= 27; shift += 7) {
        const b = this.byte();
        check(shift < 27 || b < 16, "compact overflow");
        value += (b & 127) * 2 ** shift;
        if (!(b & 128)) break;
      }
    }
    return first & 128 ? -value : value;
  }
  name() {
    const value = this.names[this.compact()];
    check(value, "invalid name");
    return value;
  }
  count(limit = 1000000) {
    const n = this.compact();
    check(n >= 0 && n <= limit, "invalid count");
    return n;
  }
  list(fn, limit = 8192) {
    return Array.from({ length: this.count(limit) }, (_, i) => fn(i));
  }
  skipArray(width) { this.take(this.count() * width); }
}

function skeleton(r, bind) {
  const bones = r.list(i => {
    const name = r.name();
    r.take(4);
    let pose;
    if (bind) {
      pose = Array.from({ length: 7 }, () => r.float());
      check(Math.abs(Math.hypot(...pose.slice(0, 4)) - 1) < 0.001, "bind rotation");
      r.take(20); // length, size and child count
    }
    const parent = r.int();
    check(i ? parent >= 0 && parent < i : parent === 0, "bone parent");
    return { name, parent, pose };
  }, 512);
  check(bones.length, "empty skeleton");
  return bones;
}

export function animation(r) {
  check(r.name() === "None" && r.int() === 1, "animation header");
  const bones = skeleton(r, false);
  const end = r.int();
  const motions = r.list(() => {
    const next = r.int();
    check(next > r.pos && next <= end, "motion extent");
    const size = next - r.pos;
    return { offset: r.take(size), size };
  });
  check(r.pos === end, "motion table end");
  const clips = r.list(() => {
    r.take(4);
    const name = r.name();
    r.list(() => r.name());
    const start = r.int(), frames = r.int();
    r.list(() => { r.float(); r.name(); r.compact(); r.take(4); });
    const rate = r.float();
    r.take(12);
    r.compact();
    r.take(9);
    r.skipArray(8);
    r.list(() => { r.take(4); r.skipArray(8); });
    r.take(8);
    r.skipArray(8);
    return { name, start, frames, rate };
  });
  check(r.pos === r.end && clips.length === motions.length, "sequence table mismatch");
  return { bones, clips, motions };
}

// Diagnostic interpolation in the stored local basis. No engine axis or root-motion assumptions.
export function sampleLocal({ rotations, positions, times }, frame, duration) {
  const t = frame % duration;
  const next = times.findIndex(time => time > t);
  const right = next < 0 ? 0 : next;
  const left = right ? right - 1 : times.length - 1;
  const fraction = (t - times[left]) / ((right ? times[right] : duration) - times[left]);
  const a = rotations[left], b = rotations[right];
  const sign = a.reduce((sum, value, i) => sum + value * b[i], 0) < 0 ? -1 : 1;
  const q = a.map((v, i) => v + fraction * (sign * b[i] - v));
  const norm = Math.hypot(...q);
  const position = positions.length === 1 ? positions[0] :
    positions[left].map((v, i) => v + fraction * (positions[right][i] - v));
  check(norm > 0 && Number.isFinite(norm) && position.every(Number.isFinite), "invalid pose");
  return { rotation: q.map(v => v / norm), position };
}

export function auditMotion(r, frames, boneCount, capture) {
  check(Number.isInteger(frames) && frames > 0 && frames <= 256, "unsupported frame count");
  const speed = [r.float(), r.float(), r.float()];
  check(speed.every(v => v === 0) && r.float() === frames && r.int() === 0 && r.int() === 0,
    "unsupported motion header");
  const indices = r.list(() => r.int(), boneCount);
  check(indices.length === boneCount && indices.every((value, i) => value === i), "bone index order");
  const vector = n => Array.from({ length: n }, () => r.float());
  let rotationKeys = 0, positionKeys = 0, sparse = 0, maxNormError = 0;
  const tracks = r.list(() => {
    check(r.int() === 0, "track flags");
    const rotations = r.list(() => vector(4), frames);
    const positions = r.list(() => vector(3), frames);
    const times = r.list(() => r.float(), frames);
    check(times.length && rotations.length === times.length &&
      (positions.length === 1 || positions.length === times.length), "key counts");
    check(times[0] === 0 && times.every((t, i) => t < frames && (!i || t > times[i - 1])), "key times");
    for (const q of rotations) maxNormError = Math.max(maxNormError, Math.abs(Math.hypot(...q) - 1));
    check(maxNormError <= 0.0001, "rotation norm");
    rotationKeys += rotations.length;
    positionKeys += positions.length;
    if (times.length > 1 && times.length < frames) sparse++;
    return { rotations, positions, times };
  }, boneCount);
  check(tracks.length === boneCount, "track count");
  check(r.int() === 0 && !r.count() && !r.count() && !r.count(), "nonempty root track");
  check(r.pos === r.end, "motion tail");
  capture?.(tracks);
  for (const track of tracks) {
    for (let frame = 0; frame <= frames; frame += 0.5) sampleLocal(track, frame, frames);
  }
  return { tracks: tracks.length, rotationKeys, positionKeys, sparse, maxNormError,
    sampledPoses: frames * 2 + 1 };
}

export function weights(r, maps, output) {
  let maxError = 0, blended = 0;
  const used = new Set();
  for (const map of maps) {
    check(map, "unreferenced vertex");
    const vertex = output && { attributes: [], joints: [], weights: [] };
    for (let i = 0; i < 8; i++) {
      const value = r.float();
      if (vertex) vertex.attributes.push(value);
    }
    const slots = [r.byte(), r.byte(), r.byte(), r.byte()];
    let sum = 0, active = 0;
    for (const slot of slots) {
      const w = r.float();
      if (vertex) {
        vertex.weights.push(w);
        vertex.joints.push(w ? map[slot] : 0);
      }
      check(w >= 0 && w <= 1, "weight range");
      if (w > 0) {
        check(slot !== 255 && slot < map.length, "invalid bone slot");
        used.add(map[slot]);
        active++;
      }
      sum += w;
    }
    check(Math.abs(sum - 1) <= 0.0001, "weight sum");
    if (vertex) {
      vertex.weights = vertex.weights.map(w => w / sum);
      output.push(vertex);
    }
    maxError = Math.max(maxError, Math.abs(sum - 1));
    if (active > 1) blended++;
  }
  return { vertices: maps.length, blended, maxError, used: [...used] };
}

function lod(r, boneCount, geometry) {
  r.skipArray(4);
  r.skipArray(16);
  const vertices = r.int();
  check(vertices > 0 && vertices <= 65536, "vertex count");
  const sections = r.list(() => {
    r.take(14);
    const first = r.word(), faces = r.word();
    const palette = r.list(() => {
      const bone = r.int();
      check(bone >= 0 && bone < boneCount, "palette bone");
      return bone;
    }, 255);
    return { first, faces, palette };
  }, 256);
  check(!r.count(), "rigid sections unsupported");
  const indices = r.list(() => r.word(), 1000000);
  const maps = new Array(vertices);
  let cursor = 0;
  for (const { first, faces, palette } of sections) {
    check(first * 3 === cursor && cursor + faces * 3 <= indices.length, "face range");
    for (let j = 0; j < faces * 3; j++) {
      const vertex = indices[cursor++];
      check(vertex < vertices && (!maps[vertex] || maps[vertex] === palette), "vertex palette");
      maps[vertex] = palette;
    }
  }
  check(cursor === indices.length, "unused indices");
  r.take(4);
  check(!r.count(), "rigid indices unsupported");
  r.take(16);
  check(!r.count(), "rigid stream unsupported");
  for (const width of [8, 10, 8, 12]) {
    const end = r.int();
    r.skipArray(width);
    check(end === r.pos, "lazy array end");
  }
  r.take(28); // LOD parameters and stream flag
  check(r.count() === vertices, "soft stream size");
  if (geometry) Object.assign(geometry, { indices, vertices: [] });
  return weights(r, maps, geometry?.vertices);
}

function meshHeader(r) {
  check(r.name() === "None", "mesh properties");
  r.take(41); // bounds
  check(r.int() === 5, "mesh version");
  r.take(4);
  r.skipArray(4);
  r.list(() => r.compact());
  const scale = [r.float(), r.float(), r.float()];
  const origin = [r.float(), r.float(), r.float()];
  const rotation = [r.int(), r.int(), r.int()];
  for (const width of [2, 8, 2, 10, 8]) r.skipArray(width);
  r.take(28);
  r.compact();
  r.take(60); // impostor and reduction parameters
  r.skipArray(12);
  const bones = skeleton(r, true);
  const ref = r.compact();
  return { bones, ref, transform: { scale, origin, rotation } };
}

export function mesh(r, geometry) {
  const { bones, ref, transform } = meshHeader(r);
  r.take(4);
  r.list(() => { r.skipArray(2); r.take(4); });
  r.skipArray(4);
  const aliases = r.list(() => r.name());
  const targets = r.list(() => r.name());
  check(aliases.length === targets.length && r.count() === aliases.length, "alias count");
  r.take(48 * aliases.length);
  const levels = r.list(i => lod(r, bones.length, i === 0 ? geometry : null), 16);
  check(levels.length, "missing LOD");
  return { bones, ref, transform, levels };
}

// Compare full ancestry, preserving duplicate names and reporting unresolved paths.
export function compareBones(meshBones, animBones) {
  function paths(bones) {
    const paths = [];
    for (const { name, parent } of bones) {
      paths.push((paths.length ? paths[parent] : "") + JSON.stringify(name));
    }
    return paths;
  }
  const targets = paths(animBones), sources = paths(meshBones);
  const moved = [], unresolved = [];
  sources.forEach((path, index) => {
    const target = targets.indexOf(path);
    const name = meshBones[index].name;
    if (target < 0 || targets.lastIndexOf(path) !== target || sources.indexOf(path) !== sources.lastIndexOf(path)) {
      unresolved.push({ index, name });
    } else if (target !== index) {
      moved.push({ index, name, target });
    }
  });
  return { moved, unresolved };
}

export function audit(file) {
  let pkg;
  const meta = scanPackage(readFileSync(file), file, {
    textureMetadata: false, onPackage: value => { pkg = value; }
  });
  check(meta.version === 132 && meta.license === 40 && !meta.issues.length, "unsupported package");
  function entry(name, type) {
    const matches = pkg.exports.filter(e => e.name === name && e.classPath === "Engine." + type);
    check(matches.length === 1, "missing or ambiguous " + name);
    return matches[0];
  }
  const reader = e => new Reader(pkg.data, e, pkg.names);
  return ["MFighter", "FFighter"].map(actor => {
    const anim = entry(actor + "_anim", "MeshAnimation");
    const { bones, clips, motions } = animation(reader(anim));
    const selected = ["wait", "walk", "run"].map(action => {
      const matches = clips.filter(c => c.name === action + "_Hand_" + actor);
      check(matches.length === 1 && matches[0].frames > 0 && matches[0].rate > 0, action);
      const clip = matches[0];
      const index = clips.indexOf(clip);
      return { ...clip, index, motion: auditMotion(reader(motions[index]), clip.frames, bones.length) };
    });
    let base;
    const parts = ["b", "g", "l", "u"].map(id => {
      const name = actor + "_m007_" + id;
      try {
        const part = mesh(reader(entry(name, "SkeletalMesh")));
        check(!part.ref || part.ref === anim.ref, "unexpected animation link");
        base ??= part.bones;
        check(part.bones.length === base.length && part.bones.every((b, i) =>
          b.name === base[i].name && b.parent === base[i].parent), "part hierarchy mismatch");
        const maxBindDelta = part.bones.reduce((max, b, i) =>
          Math.max(max, ...b.pose.map((x, j) => Math.abs(x - base[i].pose[j]))), 0);
        return { name, animationRef: part.ref, maxBindDelta, levels: part.levels };
      } catch (error) {
        throw Error(name + ": " + error.message, { cause: error });
      }
    });
    const repeated = bones.flatMap(({ name, parent }, index) =>
      bones.some((b, j) => j !== index && b.name === name) ? [{ name, index, parent }] : []);
    const comparison = compareBones(base, bones);
    const links = {};
    for (const e of pkg.exports) {
      if (e.classPath !== "Engine.SkeletalMesh") continue;
      const candidate = meshHeader(reader(e));
      if (candidate.bones.length !== base.length || !candidate.bones.every((b, i) =>
        b.name === base[i].name && b.parent === base[i].parent)) continue;
      links[candidate.ref] = (links[candidate.ref] ?? 0) + 1;
    }
    for (const part of parts) {
      part.levels = part.levels.map(({ used, ...stats }) => ({
        ...stats, unresolvedWeightedBones: used.filter(i => comparison.unresolved.some(b => b.index === i))
      }));
    }
    return { actor, meshBones: base.length, animationBones: bones.length, repeated,
      ...comparison, animationRef: anim.ref, sameHierarchyLinks: links, sequences: clips.length, selected, parts };
  });
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  if (!process.argv[2]) throw Error("Provide the local path to Fighter.ukx");
  console.log(JSON.stringify(audit(process.argv[2]), null, 2));
}

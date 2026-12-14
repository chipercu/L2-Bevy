/** Offline WebGPU probe. The input is the canonical BSPIDX01 collision mesh. */
export function decodeMesh(bytes) {
  const view = new DataView(bytes);
  if (view.byteLength < 16 || new TextDecoder().decode(new Uint8Array(bytes, 0, 8)) !== 'BSPIDX01') {
    throw Error('Invalid BSPIDX01 header');
  }
  const count = view.getUint32(8, true);
  const triangles = view.getUint32(12, true);
  if (!count || !triangles || count > 1000000 || triangles > 1000000 ||
      16 + 24 * count + 12 * triangles !== view.byteLength) {
    throw Error('Invalid BSPIDX01 dimensions');
  }
  const positions = new Float64Array(count * 3);
  const indices = new Uint32Array(triangles * 3);
  for (let i = 0; i < positions.length; i++) {
    positions[i] = view.getFloat64(16 + i * 8, true);
    if (!Number.isFinite(Math.fround(positions[i]))) throw Error('Position outside f32 range');
  }
  for (let i = 0; i < indices.length; i++) {
    indices[i] = view.getUint32(16 + count * 24 + i * 4, true);
    if (indices[i] >= count) throw Error('Invalid triangle index');
  }
  return {positions, indices};
}

function normal(positions, a, b, c) {
  const u = [0, 1, 2].map(k => positions[3*b+k] - positions[3*a+k]);
  const v = [0, 1, 2].map(k => positions[3*c+k] - positions[3*a+k]);
  return [u[1]*v[2] - u[2]*v[1], u[2]*v[0] - u[0]*v[2], u[0]*v[1] - u[1]*v[0]];
}

export function compare({positions, indices}, reconstructed) {
  if (positions.length !== reconstructed.length) throw Error('Position count mismatch');
  let collapsed = 0;
  let reversed = 0;
  let maxError = 0;
  for (let i = 0; i < positions.length; i += 3) {
    const error = Math.hypot(...[0, 1, 2].map(k => positions[i+k] - reconstructed[i+k]));
    if (!Number.isFinite(error)) throw Error('Nonfinite vertex reconstruction');
    maxError = Math.max(maxError, error);
  }
  for (let i = 0; i < indices.length; i += 3) {
    const triangle = indices.subarray(i, i + 3);
    const reference = normal(positions, ...triangle);
    const actual = normal(reconstructed, ...triangle);
    if (!reference.some(x => x !== 0)) throw Error('Degenerate canonical triangle');
    if (!actual.some(x => x !== 0)) collapsed++;
    else if (actual.reduce((dot, value, k) => dot + value * reference[k], 0) <= 0) reversed++;
  }
  return {collapsed, reversed, maxError};
}

// One pixel per canonical vertex. Flat integer varyings preserve the exact
// shader outputs independently of rasterization of tiny triangles.
const shader = `
fn difference(high: vec3f, low: vec3f, originHi: vec3f, originLo: vec3f) -> mat2x3f {
  let large = high - originHi;
  let b = large - high;
  let residual = (high - (large - b)) - (originHi + b);
  let small = residual + (low - originLo);
  let rounded = large + small;
  return mat2x3f(rounded, (large - rounded) + small);
}

@group(0) @binding(1) var highs: texture_2d<u32>;
@group(0) @binding(2) var lows: texture_2d<u32>;
@group(0) @binding(3) var<storage, read> indices: array<u32>;
@group(0) @binding(4) var<storage, read_write> normals: array<vec4f>;
fn point(index: u32) -> mat2x3f {
  let id = indices[index];
  let xy = vec2u(id % 1024u, id / 1024u);
  return mat2x3f(bitcast<vec3f>(textureLoad(highs, xy, 0).xyz),
                 bitcast<vec3f>(textureLoad(lows, xy, 0).xyz));
}
fn edge(a: mat2x3f, b: mat2x3f) -> vec3f {
  return difference(b[0], b[1], a[0], a[1])[0];
}
@compute @workgroup_size(64)
fn evaluate(@builtin(global_invocation_id) id: vec3u) {
  let i = id.x * 3u;
  if (i >= arrayLength(&indices)) { return; }
  let a = point(i);
  let b = point(i + 1u);
  let c = point(i + 2u);
  let ab = edge(a,b);
  let bc = edge(b,c);
  let ca = edge(c,a);
  let lengths = vec3f(dot(ab,ab), dot(bc,bc), dot(ca,ca));
  // Avoid subtracting nearly parallel long edges when a short edge exists.
  var n = cross(ca,ab);
  if (lengths.x >= max(lengths.y, lengths.z)) { n = cross(bc,ca); }
  else if (lengths.z >= lengths.y) { n = cross(ab,bc); }
  normals[id.x] = vec4f(n, 1);
}

struct Camera {
  hi: vec3f,
  project: f32,
  lo: vec3f,
  clip: mat4x4f,
  world: mat4x4f,
}
@group(0) @binding(0) var<uniform> camera: Camera;
struct Sample {
  @builtin(position) pixel: vec4f,
  @location(0) @interpolate(flat) hi: vec4u,
  @location(1) @interpolate(flat) lo: vec4u,
}
@vertex fn vertex(@builtin(vertex_index) id: u32,
                  @location(0) high: vec3f, @location(1) low: vec3f) -> Sample {
  let pixel = vec2f(f32(id % 1024u), f32(id / 1024u)) + 0.5;
  let ndc = pixel * vec2f(2.0/1024.0, -2.0/HEIGHT) + vec2f(-1, 1);
  let relative = difference(high, low, camera.hi, camera.lo);
  var out: Sample;
  out.pixel = vec4f(ndc, 0.5, 1);
  out.hi = vec4u(bitcast<vec3u>(relative[0]), id + 1u);
  out.lo = vec4u(bitcast<vec3u>(relative[1]), id + 1u);
  if (camera.project > 0) {
    let splitClip = camera.clip * vec4f(relative[0],1) + camera.clip * vec4f(relative[1],0);
    let direct = camera.world * vec4f(high,1);
    out.hi = vec4u(bitcast<vec3u>(splitClip.xyw), id + 1u);
    out.lo = vec4u(bitcast<vec3u>(direct.xyw), id + 1u);
  }
  return out;
}
struct Output {
  @location(0) hi: vec4u,
  @location(1) lo: vec4u,
}
@fragment fn fragment(in: Sample) -> Output {
  return Output(in.hi, in.lo);
}`;

function split(values, stride) {
  const result = new Float32Array(values.length / 3 * stride * 2);
  for (let i = 0; i < values.length; i++) {
    const index = Math.floor(i / 3) * stride * 2 + i % 3;
    result[index] = values[i];
    result[index + stride] = values[i] - result[index];
  }
  return result;
}

// Bevy 0.19 camera_start() from src/main.rs. PerspectiveProjection default
// with aspect 16/9, multiplied by Mat4::from_quat(transform.rotation.inverse()).
const start = [260,240,-220];
const clip = Float32Array.of(-1.1111001,-0.6506989,0,-0.50785506,
  -2.0235703e-8,2.132499,0,-0.46878934, -0.78077304,0.9259946,0,0.7227167, 0,0,0.1,0);

function projectReference(positions) {
  return positions.map((_, i) => {
    const k = [0,1,3][i%3];
    const base = i - i%3;
    return start.reduce((sum, origin, j) => sum + clip[j*4+k]*(positions[base+j]-origin), 0);
  });
}

export function projectedWinding(indices, reference, actual) {
  let outside = 0, edgeOn = 0, collapsed = 0, reversed = 0, tested = 0;
  let maxDefectWidthPx = 0;
  const area = ([[x,y],[u,v],[p,q]]) => (u-x)*(q-y) - (v-y)*(p-x);
  function ndc(data, id) {
    const i = 3*id, w = data[i+2];
    if (!(w > 0) || !Number.isFinite(w)) throw Error('Invalid projected depth');
    const xy = [data[i]/w, data[i+1]/w];
    if (!xy.every(Number.isFinite)) throw Error('Invalid projected position');
    return xy;
  }
  for (let i=0; i<indices.length; i+=3) {
    const ids = Array.from(indices.subarray(i,i+3));
    if (ids.some(id => reference[3*id+2] < clip[14] ||
      Math.max(Math.abs(reference[3*id]),Math.abs(reference[3*id+1])) > reference[3*id+2])) {
      outside++;
      continue;
    }
    const original = ids.map(id => ndc(reference,id));
    const a = area(original);
    if (!a) { edgeOn++; continue; }
    const b = area(ids.map(id => ndc(actual,id)));
    tested++;
    if (Math.sign(a) === Math.sign(b)) continue;
    if (!b) collapsed++;
    else reversed++;
    // Minimum altitude in the reference image at 1920 x 1080.
    const longest = Math.max(...original.map(([x,y],j) => {
      const [u,v] = original[(j+1)%3];
      return Math.hypot((u-x)*960,(v-y)*540);
    }));
    maxDefectWidthPx = Math.max(maxDefectWidthPx, Math.abs(a)*960*540/longest);
  }
  return {outside, edgeOn, tested, collapsed, reversed, maxDefectWidthPx};
}

async function readFrame(device, pipeline, vertices, targets, camera, group, readback, count, origin, project = false) {
  const uniforms = new Float32Array(40);
  uniforms.set(split(origin,4));
  if (project) {
    uniforms[3] = 1;
    uniforms.set(clip,8);
    uniforms.set(clip,24);
    uniforms.set([117.11595,-138.89923,0.1,403.54944],36);
  }
  device.queue.writeBuffer(camera, 0, uniforms);
  const encoder = device.createCommandEncoder();
  const pass = encoder.beginRenderPass({
    colorAttachments: targets.map(texture => ({
      view: texture.createView(), loadOp: 'clear', storeOp: 'store', clearValue: [0, 0, 0, 0],
    })),
  });
  pass.setPipeline(pipeline);
  pass.setBindGroup(0, group);
  pass.setVertexBuffer(0, vertices);
  pass.draw(count);
  pass.end();
  const layerBytes = readback.size / 2;
  for (const [layer, texture] of targets.entries()) {
    encoder.copyTextureToBuffer({texture}, {
      buffer: readback, offset: layer * layerBytes, bytesPerRow: texture.width * 16,
    }, [texture.width, texture.height]);
  }
  device.queue.submit([encoder.finish()]);
  await readback.mapAsync(GPUMapMode.READ);
  try {
    const bytes = readback.getMappedRange();
    const words = new Uint32Array(bytes);
    const values = new Float32Array(bytes);
    const pair = new Float64Array(3 * count);
    const single = new Float64Array(3 * count);
    const offset = layerBytes / 4;
    for (let i = 0; i < count; i++) {
      if (words[4*i+3] !== i+1 || words[offset+4*i+3] !== i+1) throw Error('Missing GPU sample ' + i);
      for (let k = 0; k < 3; k++) {
        const high = values[4*i+k];
        const low = values[offset+4*i+k];
        single[3*i+k] = project ? low : high + origin[k];
        pair[3*i+k] = project ? high : (high + low) + origin[k];
      }
    }
    return {pair, single};
  } finally {
    readback.unmap();
  }
}

export function checkNormals({positions, indices}, samples) {
  let collapsed = 0, reversed = 0, minCosine = 1;
  for (let i = 0; i < indices.length; i += 3) {
    const offset = 4 * (i / 3);
    const actual = samples.subarray(offset, offset + 3);
    if (samples[offset + 3] !== 1 || !actual.every(Number.isFinite)) {
      throw Error('Invalid GPU normal at triangle ' + i / 3);
    }
    const reference = normal(positions, ...indices.subarray(i, i + 3));
    const scale = Math.hypot(...reference) * Math.hypot(...actual);
    if (!scale) { collapsed++; continue; }
    const cosine = actual.reduce((dot, v, k) => dot + v * reference[k], 0) / scale;
    if (cosine <= 0) reversed++;
    minCosine = Math.min(minCosine, cosine);
  }
  return {collapsed, reversed, minCosine: collapsed * 3 === indices.length ? null : minCosine};
}

async function normalPass(device, module, targets, mesh) {
  const pipeline = await device.createComputePipelineAsync({
    layout: 'auto', compute: {module, entryPoint: 'evaluate'},
  });
  const indices = device.createBuffer({
    size: mesh.indices.byteLength, usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST,
  });
  device.queue.writeBuffer(indices, 0, mesh.indices);
  const count = mesh.indices.length / 3;
  const size = count * 16;
  const normals = device.createBuffer({
    size, usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_SRC | GPUBufferUsage.COPY_DST,
  });
  const readback = device.createBuffer({size, usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ});
  const group = device.createBindGroup({
    layout: pipeline.getBindGroupLayout(0),
    entries: [...targets.map(t => t.createView()), {buffer: indices}, {buffer: normals}]
      .map((resource, i) => ({binding: i + 1, resource})),
  });
  return async () => {
    const encoder = device.createCommandEncoder();
    encoder.clearBuffer(normals);
    const pass = encoder.beginComputePass();
    pass.setPipeline(pipeline);
    pass.setBindGroup(0, group);
    pass.dispatchWorkgroups(Math.ceil(count / 64));
    pass.end();
    encoder.copyBufferToBuffer(normals, 0, readback, 0, size);
    device.queue.submit([encoder.finish()]);
    await readback.mapAsync(GPUMapMode.READ);
    try {
      return checkNormals(mesh, new Float32Array(readback.getMappedRange()));
    } finally {
      readback.unmap();
    }
  };
}

export async function probe(bytes) {
  const mesh = decodeMesh(bytes);
  const count = mesh.positions.length / 3;
  const adapter = await navigator.gpu?.requestAdapter();
  if (!adapter) throw Error('WebGPU adapter unavailable');
  const device = await adapter.requestDevice();
  const height = Math.ceil(count / 1024);
  const format = 'rgba32uint';
  try {
    device.pushErrorScope('validation');
    const module = device.createShaderModule({code: shader.replace('HEIGHT', height + '.0')});
    const pipeline = await device.createRenderPipelineAsync({
      layout: 'auto',
      vertex: {module, entryPoint: 'vertex', buffers: [{
        arrayStride: 24,
        attributes: [0, 1].map(shaderLocation => ({shaderLocation, offset: 12*shaderLocation, format: 'float32x3'})),
      }]},
      fragment: {module, entryPoint: 'fragment', targets: [{format}, {format}]},
      primitive: {topology: 'point-list'},
    });
    const data = split(mesh.positions, 3);
    const vertices = device.createBuffer({size: data.byteLength, usage: GPUBufferUsage.VERTEX | GPUBufferUsage.COPY_DST});
    device.queue.writeBuffer(vertices, 0, data);
    const targets = [0, 1].map(() => device.createTexture({
      size: [1024, height], format,
      usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.COPY_SRC | GPUTextureUsage.TEXTURE_BINDING,
    }));
    const camera = device.createBuffer({size: 160, usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST});
    const group = device.createBindGroup({
      layout: pipeline.getBindGroupLayout(0), entries: [{binding: 0, resource: {buffer: camera}}],
    });
    const readback = device.createBuffer({
      size: 2 * 1024 * height * 16, usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ,
    });
    const evaluateNormals = await normalPass(device, module, targets, mesh);
    const frames = [];
    for (const origin of [[0,0,0], [32,32,32], [-64,16,64], [22.61,-28.91,23.96]]) {
      const {pair, single} = await readFrame(device, pipeline, vertices, targets, camera, group, readback, count, origin);
      frames.push({origin, pair: compare(mesh, pair), single: compare(mesh, single),
        gpuNormals: await evaluateNormals()});
    }
    const projected = await readFrame(device, pipeline, vertices, targets, camera, group, readback, count, start, true);
    const reference = projectReference(mesh.positions);
    const evaluate = data => projectedWinding(mesh.indices, reference, data);
    const projection = {origin: start, direct: evaluate(projected.single), split: evaluate(projected.pair),
      roundedOnce: evaluate(Float32Array.from(reference))};
    const error = await device.popErrorScope();
    if (error) throw Error(error.message);
    const {vendor, architecture, description} = adapter.info;
    return {vendor, architecture, description, count, triangles: mesh.indices.length / 3, frames, projection};
  } finally {
    device.destroy();
  }
}

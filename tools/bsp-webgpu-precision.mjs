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
struct Camera {
  hi: vec3f,
  lo: vec3f,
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
  let large = high - camera.hi;
  let b = large - high;
  let residual = (high - (large - b)) - (camera.hi + b);
  let small = residual + (low - camera.lo);
  let rounded = large + small;
  let remainder = (large - rounded) + small;
  var out: Sample;
  out.pixel = vec4f(ndc, 0.5, 1);
  out.hi = vec4u(bitcast<vec3u>(rounded), id + 1u);
  out.lo = vec4u(bitcast<vec3u>(remainder), id + 1u);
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

async function readFrame(device, pipeline, vertices, targets, camera, group, readback, count, origin) {
  device.queue.writeBuffer(camera, 0, split(origin, 4));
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
        single[3*i+k] = high + origin[k];
        pair[3*i+k] = (high + low) + origin[k];
      }
    }
    return {pair, single};
  } finally {
    readback.unmap();
  }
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
      size: [1024, height], format, usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.COPY_SRC,
    }));
    const camera = device.createBuffer({size: 32, usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST});
    const group = device.createBindGroup({
      layout: pipeline.getBindGroupLayout(0), entries: [{binding: 0, resource: {buffer: camera}}],
    });
    const readback = device.createBuffer({
      size: 2 * 1024 * height * 16, usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ,
    });
    const frames = [];
    for (const origin of [[0,0,0], [32,32,32], [-64,16,64], [22.61,-28.91,23.96]]) {
      const {pair, single} = await readFrame(device, pipeline, vertices, targets, camera, group, readback, count, origin);
      frames.push({origin, pair: compare(mesh, pair), single: compare(mesh, single)});
    }
    const error = await device.popErrorScope();
    if (error) throw Error(error.message);
    const {vendor, architecture, description} = adapter.info;
    return {vendor, architecture, description, count, triangles: mesh.indices.length / 3, frames};
  } finally {
    device.destroy();
  }
}

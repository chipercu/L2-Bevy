/**
 * Контракт height.bin v2: высоты + scale XY/Z + yaw + Inverted + bitmaps.
 * Локальная копия (ориентир: l2web/.../heightBin.mjs) — правим только здесь.
 *
 * Header (40 байт, LE):
 *   magic u32 = 'L2H1' (0x3148324C)
 *   version u16 = 2
 *   width u16, height u16
 *   flags u16 — bit0 visibility, bit1 edgeTurn, bit2 inverted
 *   originX/Y/Z f32 — TerrainInfo.Location (UE)
 *   scaleX/Y/Z f32 — TerrainScale
 *   yaw i32 — Rotator.Yaw (65536 = 360°)
 * Body: Uint16 samples[width*height]
 * Optional: packed visibility bits for (w-1)*(h-1) quads
 * Optional: packed edgeTurn bits
 *
 * Вершины: Location + (i - w/2)*Scale с учётом yaw (ATerrainInfo::CalcCoords).
 */

export const HEIGHT_BIN_MAGIC = 0x3148324c;
export const HEIGHT_BIN_VERSION = 2;
export const HEIGHT_BIN_HEADER = 40;
export const MAP_TILE_SIZE = 32768;
export const FLAG_VISIBILITY = 1;
export const FLAG_EDGE_TURN = 2;
export const FLAG_INVERTED = 4;

/**
 * @param {{
 *   width: number,
 *   height: number,
 *   originX: number,
 *   originY: number,
 *   originZ: number,
 *   scaleX?: number,
 *   scaleY?: number,
 *   scaleZ: number,
 *   yaw?: number,
 *   inverted?: boolean,
 *   samples: Uint16Array | number[],
 *   visibility?: Uint8Array | null,
 *   edgeTurn?: Uint8Array | null,
 * }} data
 */
export function encodeHeightBin(data) {
  const {
    width,
    height,
    originX,
    originY,
    originZ,
    scaleX = 128,
    scaleY = 128,
    scaleZ,
    yaw = 0,
    inverted = false,
    samples,
    visibility = null,
    edgeTurn = null,
  } = data;
  if (width < 2 || height < 2) throw new Error(`height.bin: сетка ${width}x${height}`);
  if (samples.length < width * height) throw new Error("height.bin: мало samples");
  const quads = (width - 1) * (height - 1);
  const bitBytes = Math.ceil(quads / 8);
  const writeVis = visibility && visibility.length >= bitBytes && !allBitsOne(visibility, quads);
  const writeTurn = edgeTurn && edgeTurn.length >= bitBytes && anyBit(edgeTurn, quads);
  let flags = 0;
  if (writeVis) flags |= FLAG_VISIBILITY;
  if (writeTurn) flags |= FLAG_EDGE_TURN;
  if (inverted) flags |= FLAG_INVERTED;
  let size = HEIGHT_BIN_HEADER + width * height * 2;
  if (writeVis) size += bitBytes;
  if (writeTurn) size += bitBytes;
  const buf = Buffer.alloc(size);
  buf.writeUInt32LE(HEIGHT_BIN_MAGIC, 0);
  buf.writeUInt16LE(HEIGHT_BIN_VERSION, 4);
  buf.writeUInt16LE(width, 6);
  buf.writeUInt16LE(height, 8);
  buf.writeUInt16LE(flags, 10);
  buf.writeFloatLE(originX, 12);
  buf.writeFloatLE(originY, 16);
  buf.writeFloatLE(originZ, 20);
  buf.writeFloatLE(scaleX, 24);
  buf.writeFloatLE(scaleY, 28);
  buf.writeFloatLE(scaleZ, 32);
  buf.writeInt32LE(yaw | 0, 36);
  let at = HEIGHT_BIN_HEADER;
  for (let i = 0; i < width * height; i += 1) {
    buf.writeUInt16LE(samples[i] & 0xffff, at);
    at += 2;
  }
  if (writeVis) {
    Buffer.from(visibility.buffer, visibility.byteOffset, bitBytes).copy(buf, at);
    at += bitBytes;
  }
  if (writeTurn) {
    Buffer.from(edgeTurn.buffer, edgeTurn.byteOffset, bitBytes).copy(buf, at);
  }
  return buf;
}

/**
 * @param {Buffer | ArrayBuffer | Uint8Array} input
 */
export function decodeHeightBin(input) {
  const buf = Buffer.isBuffer(input) ? input : Buffer.from(input);
  if (buf.length < HEIGHT_BIN_HEADER) throw new Error("height.bin: слишком короткий");
  const magic = buf.readUInt32LE(0);
  if (magic !== HEIGHT_BIN_MAGIC) throw new Error(`height.bin: magic 0x${magic.toString(16)}`);
  const version = buf.readUInt16LE(4);
  if (version !== HEIGHT_BIN_VERSION) throw new Error(`height.bin: version ${version} (нужен 2)`);
  const width = buf.readUInt16LE(6);
  const height = buf.readUInt16LE(8);
  const flags = buf.readUInt16LE(10);
  const count = width * height;
  const quads = (width - 1) * (height - 1);
  const bitBytes = Math.ceil(quads / 8);
  let at = HEIGHT_BIN_HEADER;
  if (buf.length < at + count * 2) throw new Error("height.bin: обрезан");
  const samples = new Uint16Array(count);
  for (let i = 0; i < count; i += 1) {
    samples[i] = buf.readUInt16LE(at);
    at += 2;
  }
  let visibility = null;
  if (flags & FLAG_VISIBILITY) {
    if (buf.length < at + bitBytes) throw new Error("height.bin: нет visibility");
    visibility = new Uint8Array(buf.subarray(at, at + bitBytes));
    at += bitBytes;
  }
  let edgeTurn = null;
  if (flags & FLAG_EDGE_TURN) {
    if (buf.length < at + bitBytes) throw new Error("height.bin: нет edgeTurn");
    edgeTurn = new Uint8Array(buf.subarray(at, at + bitBytes));
  }
  return {
    width,
    height,
    originX: buf.readFloatLE(12),
    originY: buf.readFloatLE(16),
    originZ: buf.readFloatLE(20),
    scaleX: buf.readFloatLE(24),
    scaleY: buf.readFloatLE(28),
    scaleZ: buf.readFloatLE(32),
    yaw: buf.readInt32LE(36),
    inverted: (flags & FLAG_INVERTED) !== 0,
    samples,
    visibility,
    edgeTurn,
  };
}

/** Высота sample → UE Z. */
export function sampleToBabylonY(sample, originZ, scaleZ) {
  return originZ + ((sample - 32768) * scaleZ) / 256;
}

/** @param {Uint8Array} bits @param {number} count */
function allBitsOne(bits, count) {
  for (let i = 0; i < count; i += 1) {
    if (((bits[i >> 3] >> (i & 7)) & 1) === 0) return false;
  }
  return true;
}

/** @param {Uint8Array} bits @param {number} count */
function anyBit(bits, count) {
  for (let i = 0; i < count; i += 1) {
    if (((bits[i >> 3] >> (i & 7)) & 1) !== 0) return true;
  }
  return false;
}

/**
 * Упаковать биты квадов (value(qx,qy) → bool) в Uint8Array.
 * @param {number} quadsX
 * @param {number} quadsY
 * @param {(qx: number, qy: number) => boolean} value
 */
export function packQuadBits(quadsX, quadsY, value) {
  const count = quadsX * quadsY;
  const out = new Uint8Array(Math.ceil(count / 8));
  for (let qy = 0; qy < quadsY; qy += 1) {
    for (let qx = 0; qx < quadsX; qx += 1) {
      if (!value(qx, qy)) continue;
      const i = qy * quadsX + qx;
      out[i >> 3] |= 1 << (i & 7);
    }
  }
  return out;
}

/**
 * Распаковать UE2 bitmap (array of DWORD, младший бит первый) в биты по квадам.
 * @param {Buffer} body — сырые DWORD после compact count
 * @param {number} dwordCount
 * @param {number} quads
 */
export function unpackUe2Bitmap(body, dwordCount, quads) {
  const out = new Uint8Array(Math.ceil(quads / 8));
  let bit = 0;
  for (let i = 0; i < dwordCount && bit < quads; i += 1) {
    const value = body.readUInt32LE(i * 4);
    for (let b = 0; b < 32 && bit < quads; b += 1) {
      if ((value >>> b) & 1) out[bit >> 3] |= 1 << (bit & 7);
      bit += 1;
    }
  }
  return out;
}

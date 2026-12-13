/**
 * Упаковка тайлов высоты в `height_world.bin` (L2W1), как HeightGrid::write_world.
 */
import {
  FLAG_VISIBILITY,
  FLAG_EDGE_TURN,
  FLAG_INVERTED,
  sampleToBabylonY,
} from "./height-bin.mjs";

export const WORLD_MAGIC = 0x3157324c; // L2W1
export const WORLD_VERSION = 2;
export const WORLD_HEADER = 12;
export const TILE_HEADER = 44;

/**
 * @param {Map<string, object> | Record<string, object>} byTile — decodeHeightBin field по имени тайла
 * @returns {Buffer}
 */
export function encodeHeightWorld(byTile) {
  const map = byTile instanceof Map ? byTile : new Map(Object.entries(byTile));
  const names = [...map.keys()].sort((a, b) => {
    const [ax, ay] = a.split("_").map(Number);
    const [bx, by] = b.split("_").map(Number);
    return ax - bx || ay - by;
  });
  let size = WORLD_HEADER;
  for (const name of names) {
    const field = map.get(name);
    const samples = field.width * field.height;
    const quads = (field.width - 1) * (field.height - 1);
    const bitBytes = Math.ceil(quads / 8);
    size += TILE_HEADER + samples * 4;
    if (field.visibility?.length) size += bitBytes;
    if (field.edgeTurn?.length) size += bitBytes;
  }
  const buf = Buffer.alloc(size);
  buf.writeUInt32LE(WORLD_MAGIC, 0);
  buf.writeUInt16LE(WORLD_VERSION, 4);
  buf.writeUInt32LE(names.length, 8);
  let at = WORLD_HEADER;
  for (const name of names) {
    const [tx, ty] = name.split("_").map(Number);
    const field = map.get(name);
    const quads = (field.width - 1) * (field.height - 1);
    const bitBytes = Math.ceil(quads / 8);
    const writeVis = !!(field.visibility && field.visibility.length);
    const writeTurn = !!(field.edgeTurn && field.edgeTurn.length);
    let flags = 0;
    if (writeVis) flags |= FLAG_VISIBILITY;
    if (writeTurn) flags |= FLAG_EDGE_TURN;
    if (field.inverted) flags |= FLAG_INVERTED;
    buf.writeInt32LE(tx, at);
    buf.writeInt32LE(ty, at + 4);
    buf.writeUInt16LE(field.width, at + 8);
    buf.writeUInt16LE(field.height, at + 10);
    buf.writeUInt16LE(flags, at + 12);
    buf.writeFloatLE(field.originX, at + 16);
    buf.writeFloatLE(field.originY, at + 20);
    buf.writeFloatLE(field.originZ, at + 24);
    buf.writeFloatLE(field.scaleX, at + 28);
    buf.writeFloatLE(field.scaleY, at + 32);
    buf.writeFloatLE(field.scaleZ, at + 36);
    buf.writeInt32LE(field.yaw | 0, at + 40);
    at += TILE_HEADER;
    const count = field.width * field.height;
    for (let i = 0; i < count; i += 1) {
      let z = sampleToBabylonY(field.samples[i], field.originZ, field.scaleZ);
      if (field.inverted) z = field.originZ - (z - field.originZ);
      buf.writeFloatLE(z, at);
      at += 4;
    }
    if (writeVis) {
      Buffer.from(field.visibility.buffer, field.visibility.byteOffset, bitBytes).copy(buf, at);
      at += bitBytes;
    }
    if (writeTurn) {
      Buffer.from(field.edgeTurn.buffer, field.edgeTurn.byteOffset, bitBytes).copy(buf, at);
      at += bitBytes;
    }
  }
  return buf;
}

/**
 * Разбор `height_world.bin` → Map<tileName, { width, height, originX, originY, originZ, scaleX, scaleY, scaleZ, yaw, inverted, z, visibility, edgeTurn }>.
 * @param {Buffer | Uint8Array} input
 * @returns {Map<string, object>}
 */
export function decodeHeightWorld(input) {
  const buf = Buffer.isBuffer(input) ? input : Buffer.from(input);
  if (buf.length < WORLD_HEADER) throw new Error("height_world: короткий файл");
  if (buf.readUInt32LE(0) !== WORLD_MAGIC) throw new Error("height_world: magic");
  if (buf.readUInt16LE(4) !== WORLD_VERSION) throw new Error("height_world: версия");
  const count = buf.readUInt32LE(8);
  /** @type {Map<string, object>} */
  const tiles = new Map();
  let at = WORLD_HEADER;
  for (let i = 0; i < count; i += 1) {
    if (buf.length < at + TILE_HEADER) throw new Error("height_world: обрезан header");
    const tx = buf.readInt32LE(at);
    const ty = buf.readInt32LE(at + 4);
    const width = buf.readUInt16LE(at + 8);
    const height = buf.readUInt16LE(at + 10);
    const flags = buf.readUInt16LE(at + 12);
    const originX = buf.readFloatLE(at + 16);
    const originY = buf.readFloatLE(at + 20);
    const originZ = buf.readFloatLE(at + 24);
    const scaleX = buf.readFloatLE(at + 28);
    const scaleY = buf.readFloatLE(at + 32);
    const scaleZ = buf.readFloatLE(at + 36);
    const yaw = buf.readInt32LE(at + 40);
    at += TILE_HEADER;
    const samples = width * height;
    if (!samples) throw new Error(`height_world: пустой тайл ${tx}_${ty}`);
    if (buf.length < at + samples * 4) throw new Error(`height_world: обрезан ${tx}_${ty}`);
    const z = new Float32Array(samples);
    for (let s = 0; s < samples; s += 1) {
      z[s] = buf.readFloatLE(at);
      at += 4;
    }
    const quads = Math.max(0, width - 1) * Math.max(0, height - 1);
    const bitBytes = Math.ceil(quads / 8);
    let visibility = null;
    if (flags & FLAG_VISIBILITY) {
      if (buf.length < at + bitBytes) throw new Error(`height_world: visibility ${tx}_${ty}`);
      visibility = Uint8Array.from(buf.subarray(at, at + bitBytes));
      at += bitBytes;
    }
    let edgeTurn = null;
    if (flags & FLAG_EDGE_TURN) {
      if (buf.length < at + bitBytes) throw new Error(`height_world: edgeTurn ${tx}_${ty}`);
      edgeTurn = Uint8Array.from(buf.subarray(at, at + bitBytes));
      at += bitBytes;
    }
    tiles.set(`${tx}_${ty}`, {
      width,
      height,
      originX,
      originY,
      originZ,
      scaleX,
      scaleY,
      scaleZ,
      yaw,
      inverted: !!(flags & FLAG_INVERTED),
      z,
      visibility,
      edgeTurn,
    });
  }
  return tiles;
}

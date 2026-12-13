/**
 * Высота и покрытие тайла из UNR + T_<tile>.utx.
 * Без записи на диск. Высота → L2H1 в памяти; ground → документ для ground_world.json.
 */
import fs from "node:fs";
import path from "node:path";
import { openPackage, readProperties } from "./unreal-package.mjs";
import {
  MAP_TILE_SIZE,
  encodeHeightBin,
  decodeHeightBin,
  packQuadBits,
  unpackUe2Bitmap,
  sampleToBabylonY,
} from "./height-bin.mjs";
import { buildGroundFromTerrain } from "./ground-from-unr.mjs";

function samplesFromPixels(pixels, width, height) {
  const samples = new Uint16Array(width * height);
  for (let i = 0; i < samples.length; i += 1) samples[i] = pixels.readUInt16LE(i * 2);
  return samples;
}

/** Height в T_<tile>.utx: Format=10 (G16), обычно 256×256. */
function readHeight(pkg, objectName) {
  const item = pkg.exports.find((entry) => pkg.names[entry.name] === objectName);
  if (!item) throw new Error(`Нет текстуры ${objectName}`);
  const serialStart = item.dataOffset;
  const serialEnd = serialStart + (item.size || 0);
  pkg.offset = serialStart;
  let format = 0;
  let width = 0;
  let height = 0;
  readProperties(pkg, (name, start, size) => {
    if (name === "Format") format = pkg.data[start];
    if (name === "USize" && size === 4) width = pkg.data.readInt32LE(start);
    if (name === "VSize" && size === 4) height = pkg.data.readInt32LE(start);
  });
  const afterProps = pkg.offset;
  const expected = width * height * 2;

  let classicError = null;
  try {
    pkg.offset = afterProps + 36;
    const stringCount = pkg.compact();
    if (stringCount < 0 || stringCount > 64) throw new Error(`Служебный блок высоты: ${stringCount}`);
    for (let i = 0; i < stringCount; i += 1) {
      pkg.readString();
      const extra = pkg.u8();
      for (let j = 0; j < extra; j += 1) pkg.readString();
    }
    pkg.readString();
    pkg.i32();
    const mips = pkg.compact();
    pkg.i32();
    const length = pkg.compact();
    const pixels = pkg.data.subarray(pkg.offset, pkg.offset + length);
    if (format === 10 && width > 0 && height > 0 && pixels.length >= expected) {
      return { width, height, samples: samplesFromPixels(pixels, width, height) };
    }
    classicError = `Высота ${width}x${height} format ${format} bytes ${pixels.length} mips ${mips}`;
  } catch (error) {
    classicError = error?.message || String(error);
  }

  if (format === 10 && width > 0 && height > 0 && expected > 0 && serialEnd - expected >= afterProps) {
    const pixels = pkg.data.subarray(serialEnd - expected, serialEnd);
    if (pixels.length >= expected) {
      const samples = samplesFromPixels(pixels, width, height);
      let nonzero = 0;
      for (let i = 0; i < samples.length; i += 1) {
        if (samples[i] !== 0) nonzero += 1;
      }
      if (nonzero > 0) return { width, height, samples };
    }
  }

  throw new Error(classicError || `Высота ${width}x${height} format ${format}: нет mip-данных`);
}

function readTerrainItem(pkg, item, exportIndex) {
  pkg.offset = item.dataOffset;
  pkg.compact();
  pkg.compact();
  pkg.offset += 8;
  pkg.i32();
  pkg.compact();
  const info = {
    layers: [],
    name: pkg.names[item.name],
    exportIndex,
    zoneNumber: 1 << 30,
    yaw: 0,
    inverted: false,
    TerrainMap: null,
    visibility: null,
    edgeTurn: null,
  };
  readProperties(pkg, (name, start, size) => {
    if ((name === "TerrainScale" || name === "Location") && size === 12) {
      info[name] = [0, 4, 8].map((shift) => pkg.data.readFloatLE(start + shift));
    } else if (name === "Rotation" && size === 12) {
      info.yaw = pkg.data.readInt32LE(start + 4);
    } else if (name === "Inverted" && size >= 1) {
      info.inverted = pkg.data[start] !== 0;
    } else if (name === "Region" && size >= 12) {
      info.zoneNumber = pkg.data[start + size - 2];
    } else if (name === "TerrainMap" && size >= 1) {
      const saved = pkg.offset;
      pkg.offset = start;
      try {
        info.TerrainMap = pkg.objectName(pkg.compact());
      } catch {
        /* ignore */
      }
      pkg.offset = saved;
    } else if (name === "Layers" && size > 16) {
      info.layers.push(pkg.data.subarray(start, start + size));
    } else if ((name === "QuadVisibilityBitmap" || name === "EdgeTurnBitmap") && size > 4) {
      const saved = pkg.offset;
      pkg.offset = start;
      try {
        const count = pkg.compact();
        const body = pkg.data.subarray(pkg.offset, start + size);
        const n = Math.min(count, Math.floor(body.length / 4));
        if (n > 0) {
          const packed = unpackUe2Bitmap(body, n, n * 32);
          if (name === "QuadVisibilityBitmap") info.visibility = packed;
          else info.edgeTurn = packed;
        }
      } catch {
        /* ignore */
      }
      pkg.offset = saved;
    }
  });
  return info;
}

function nominalCenter(tileName) {
  const parts = tileName.split("_").map(Number);
  if (parts.length !== 2 || parts.some((n) => !Number.isFinite(n))) return [0, 0];
  return [(parts[0] - 20) * MAP_TILE_SIZE + MAP_TILE_SIZE / 2, (parts[1] - 18) * MAP_TILE_SIZE + MAP_TILE_SIZE / 2];
}

function readTerrain(pkg, tileName = "") {
  const items = pkg.exports.filter((entry) => pkg.objectName(entry.classRef) === "Engine.TerrainInfo");
  if (!items.length) throw new Error("Нет TerrainInfo");
  const [nx, ny] = nominalCenter(tileName);
  const candidates = [];
  for (let i = 0; i < items.length; i += 1) {
    let info;
    try {
      info = readTerrainItem(pkg, items[i], i);
    } catch {
      continue;
    }
    if (!info.TerrainScale || !info.Location) continue;
    const dx = info.Location[0] - nx;
    const dy = info.Location[1] - ny;
    info._dist = Math.hypot(dx, dy);
    candidates.push(info);
  }
  if (!candidates.length) throw new Error("TerrainInfo без TerrainScale или Location");
  candidates.sort((a, b) => a.zoneNumber - b.zoneNumber || a._dist - b._dist || a.exportIndex - b.exportIndex);
  return candidates[0];
}

function findHeightTextureName(pkg, tileName) {
  if (pkg.exports.some((entry) => pkg.names[entry.name] === tileName)) return tileName;
  let fallback = null;
  for (const entry of pkg.exports) {
    const name = pkg.names[entry.name];
    if (!name || name === "Height") continue;
    const saved = pkg.offset;
    pkg.offset = entry.dataOffset;
    let format = 0;
    let width = 0;
    let height = 0;
    try {
      readProperties(pkg, (prop, start, size) => {
        if (prop === "Format") format = pkg.data[start];
        if (prop === "USize" && size === 4) width = pkg.data.readInt32LE(start);
        if (prop === "VSize" && size === 4) height = pkg.data.readInt32LE(start);
      });
    } catch {
      pkg.offset = saved;
      continue;
    }
    pkg.offset = saved;
    if (format === 10 && width === 256 && height === 256) {
      if (name.startsWith(`${tileName.split("_")[0]}_`)) return name;
      fallback ??= name;
    }
  }
  return fallback ?? tileName;
}

/**
 * @param {{ unrFile: string, client: string }} options
 * @returns {{
 *   ok: true,
 *   bin: Buffer,
 *   field: object,
 *   ground: object|null,
 *   groundWarnings: string[],
 *   width: number,
 *   height: number,
 *   zMin: number,
 *   zMax: number,
 * } | { ok: false, error: string }}
 */
export function extractTerrainFromUnr(options) {
  const { unrFile, client } = options;
  const tileName = path.basename(unrFile, path.extname(unrFile));
  const heightPath = path.join(client, "Textures", `T_${tileName}.utx`);
  if (!fs.existsSync(unrFile)) return { ok: false, error: `нет карты ${unrFile}` };
  if (!fs.existsSync(heightPath)) return { ok: false, error: `нет карты высот ${heightPath}` };

  let map;
  let terrain;
  let height;
  try {
    map = openPackage(unrFile);
    terrain = readTerrain(map, tileName);
  } catch (error) {
    return { ok: false, error: error.message };
  }
  if (!terrain.TerrainScale || !terrain.Location) {
    return { ok: false, error: "TerrainInfo без TerrainScale или Location" };
  }
  try {
    const heightPkg = openPackage(heightPath);
    let heightName = tileName;
    if (terrain.TerrainMap) {
      const short = terrain.TerrainMap.includes(".")
        ? terrain.TerrainMap.split(".").pop()
        : terrain.TerrainMap;
      if (heightPkg.exports.some((entry) => heightPkg.names[entry.name] === short)) {
        heightName = short;
      } else {
        heightName = findHeightTextureName(heightPkg, tileName);
      }
    } else {
      heightName = findHeightTextureName(heightPkg, tileName);
    }
    height = readHeight(heightPkg, heightName);
  } catch (error) {
    return { ok: false, error: error.message };
  }

  const [scaleX, scaleY, scaleZ] = terrain.TerrainScale;
  const [originX, originY, originZ] = terrain.Location;
  const bitStride = height.width;
  const visibility =
    terrain.visibility && terrain.visibility.length
      ? packQuadBits(height.width - 1, height.height - 1, (qx, qy) => {
          const i = qy * bitStride + qx;
          return (terrain.visibility[i >> 3] >> (i & 7)) & 1;
        })
      : null;
  const edgeTurn =
    terrain.edgeTurn && terrain.edgeTurn.length
      ? packQuadBits(height.width - 1, height.height - 1, (qx, qy) => {
          const i = qy * bitStride + qx;
          return (terrain.edgeTurn[i >> 3] >> (i & 7)) & 1;
        })
      : null;

  let zMin = Infinity;
  let zMax = -Infinity;
  for (const sample of height.samples) {
    const z = sampleToBabylonY(sample, originZ, scaleZ);
    zMin = Math.min(zMin, z);
    zMax = Math.max(zMax, z);
  }

  const bin = encodeHeightBin({
    width: height.width,
    height: height.height,
    originX,
    originY,
    originZ,
    scaleX,
    scaleY,
    scaleZ,
    yaw: terrain.yaw | 0,
    inverted: !!terrain.inverted,
    samples: height.samples,
    visibility,
    edgeTurn,
  });

  const groundWarnings = [];
  const ground = buildGroundFromTerrain({ map, terrain, tileName, warnings: groundWarnings });

  return {
    ok: true,
    bin,
    field: decodeHeightBin(bin),
    ground,
    groundWarnings,
    width: height.width,
    height: height.height,
    zMin,
    zMax,
  };
}

/** @deprecated используй extractTerrainFromUnr */
export function extractHeightFromUnr(options) {
  return extractTerrainFromUnr(options);
}

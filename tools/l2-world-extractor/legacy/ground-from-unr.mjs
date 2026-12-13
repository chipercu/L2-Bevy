/**
 * Слои покрытия TerrainInfo → документ ground (base + layers) для ground_world.json.
 * Диффузы/маски резолвятся в assets/ текущего проекта; отсутствующие — warn/skip.
 */
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { readExportObject } from "./unreal-props.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const PROJECT_ROOT = path.resolve(here, "../..");
const TEXTURE_ROOTS = [
  path.join(PROJECT_ROOT, "assets", "Textures"),
  path.join(PROJECT_ROOT, "assets", "SysTextures"),
];

function isTerrainDiffuseRef(name, tileName) {
  if (!name || !name.includes(".")) return false;
  if (name.startsWith("T_texture.")) return false;
  if (name.startsWith(`T_${tileName}.`)) return false;
  if (name.startsWith("TerrainInfo")) return false;
  const pkg = name.split(".")[0] || "";
  return pkg.startsWith("T_");
}

/** Id материала: `T_Gludio.gus103` → `t_gludio_gus103`. */
function materialId(diffuseRef) {
  const packageName = (diffuseRef.split(".")[0] || diffuseRef).toLowerCase();
  const name = (diffuseRef.split(".").pop() || diffuseRef).toLowerCase();
  return `${packageName}_${name}`.replace(/[^a-z0-9_]/gi, "_");
}

function layerUvMatrix(layer) {
  const m = layer?.TerrainMatrix;
  if (!m || typeof m !== "object") return null;
  const x = (p, key) => {
    const plane = m[p];
    if (!plane || typeof plane !== "object") return 0;
    const v = plane[key] ?? plane[key.toLowerCase()];
    return Number.isFinite(v) ? v : 0;
  };
  const row = (key) => [x("XPlane", key), x("YPlane", key), x("ZPlane", key), x("WPlane", key)];
  const u = row("X");
  const v = row("Y");
  const useful = [...u, ...v].some((n) => Math.abs(n) > 1e-8);
  return useful ? [u, v] : null;
}

function layerPeriod(layer) {
  const scale = layer?.Scale;
  const sx = Number(scale?.x ?? scale?.X);
  const sy = Number(scale?.y ?? scale?.Y);
  const uMul = Number(layer?.UScale);
  const vMul = Number(layer?.VScale);
  const u = sx > 1 ? sx / (uMul > 1e-6 ? uMul : 1) : 32;
  const v = sy > 1 ? sy / (vMul > 1e-6 ? vMul : 1) : 32;
  return { u, v };
}

/** @returns {object|null} */
export function parseLayerFromProps(layer, tileName) {
  if (!layer || typeof layer !== "object") return null;
  const diffuseRef = typeof layer.Texture === "string" ? layer.Texture : null;
  if (!diffuseRef || !isTerrainDiffuseRef(diffuseRef, tileName)) return null;
  const parts = diffuseRef.split(".").filter(Boolean);
  const diffuseName = parts[parts.length - 1];
  const diffusePackage = parts[0];
  const alphaRef = typeof layer.AlphaMap === "string" ? layer.AlphaMap : null;
  const alphaParts = alphaRef?.split(".").filter(Boolean) ?? [];
  const period = layerPeriod(layer);
  const axis = Number(layer.TextureMapAxis) || 0;
  const panU = Number(layer.UPan) || 0;
  const panV = Number(layer.VPan) || 0;
  const rot = Number(layer.TextureRotation) || 0;
  const layerRot = layer.LayerRotation || {};
  return {
    diffuseRef,
    diffuseName,
    diffusePackage,
    alphaName: alphaParts.length ? alphaParts[alphaParts.length - 1] : null,
    alphaPackage: alphaParts[0] ?? null,
    u: period.u,
    v: period.v,
    panU,
    panV,
    rot,
    axis: axis === 1 || axis === 2 ? axis : 0,
    layerYaw: Number(layerRot.yaw) || 0,
    uv: layerUvMatrix(layer),
  };
}

/** Сканирует blob слоя на object-ref вида Package.Name (в т.ч. когда tagged Texture=None). */
function layerNames(pkg, bytes) {
  const buf = Buffer.isBuffer(bytes) ? bytes : Buffer.from(bytes);
  const names = [];
  const readCompact = (start) => {
    let offset = start;
    let output = 0;
    let signed = false;
    for (let i = 0; i < 5; i += 1) {
      if (offset >= buf.length) return null;
      const byte = buf[offset];
      offset += 1;
      if (i === 0) {
        signed = (byte & 0x80) !== 0;
        output |= byte & 0x3f;
        if ((byte & 0x40) === 0) break;
      } else if (i === 4) output |= (byte & 0x1f) << 27;
      else {
        output |= (byte & 0x7f) << (6 + (i - 1) * 7);
        if ((byte & 0x80) === 0) break;
      }
    }
    const ref = signed ? (output === 0 ? -2147483648 : -output) : output;
    return { ref, next: offset };
  };
  for (let offset = 0; offset < buf.length; offset += 1) {
    const hit = readCompact(offset);
    if (!hit || hit.ref === 0) continue;
    let name;
    try {
      name = pkg.objectName(hit.ref);
    } catch {
      continue;
    }
    if (name && name.includes(".")) names.push(name);
  }
  return [...new Set(names)];
}

function readLayerUvScale(bytes) {
  if (!bytes || bytes.length < 64) return null;
  const tryPair = (ou, ov) => {
    if (bytes.length < ov + 4) return null;
    const u = bytes.readFloatLE(ou);
    const v = bytes.readFloatLE(ov);
    if (!(u > 1 && v > 1) || u > 512 || v > 512) return null;
    if (!Number.isFinite(u) || !Number.isFinite(v)) return null;
    if (Math.abs(u - v) > 1 && (u === 76 || v === 76)) return null;
    return { u, v };
  };
  return (
    tryPair(220, 224) ??
    tryPair(244, 264) ??
    tryPair(200, 204) ??
    tryPair(280, 284) ??
    tryPair(284, 288) ??
    tryPair(176, 180)
  );
}

function descFromRefs(diffuseRef, alphaRef, uv) {
  const parts = diffuseRef.split(".").filter(Boolean);
  const alphaParts = alphaRef?.split(".").filter(Boolean) ?? [];
  return {
    diffuseRef,
    diffuseName: parts[parts.length - 1],
    diffusePackage: parts[0],
    alphaName: alphaParts.length ? alphaParts[alphaParts.length - 1] : null,
    alphaPackage: alphaParts[0] ?? null,
    u: uv.u,
    v: uv.v,
    panU: 0,
    panV: 0,
    rot: 0,
    axis: 0,
    layerYaw: 0,
    uv: null,
  };
}

export function parseLayerDescriptor(pkg, bytes, tileName) {
  const names = layerNames(pkg, bytes);
  const diffuseRef = names.find((name) => isTerrainDiffuseRef(name, tileName));
  if (!diffuseRef) return null;
  const uv = readLayerUvScale(bytes) ?? { u: 32, v: 32 };
  const alphaRef = names.find(
    (name) => name.startsWith(`T_${tileName}.`) && !/\.Height(\.|$)/i.test(name),
  );
  return descFromRefs(diffuseRef, alphaRef, uv);
}

/** Все диффузы из blob’а (для fallback, когда tagged Texture=None). */
export function parseLayerDescriptors(pkg, bytes, tileName) {
  const names = layerNames(pkg, bytes);
  const uv = readLayerUvScale(bytes) ?? { u: 32, v: 32 };
  const alphaRef = names.find(
    (name) => name.startsWith(`T_${tileName}.`) && !/\.Height(\.|$)/i.test(name),
  );
  const out = [];
  const seen = new Set();
  for (const name of names) {
    if (!isTerrainDiffuseRef(name, tileName) || seen.has(name)) continue;
    seen.add(name);
    out.push(descFromRefs(name, alphaRef, uv));
  }
  return out;
}

function packageDirNames(packageName) {
  if (!packageName) return [];
  const lower = packageName.toLowerCase();
  return [...new Set([packageName, lower, packageName.replace(/^t_/i, "T_"), packageName.replace(/^T_/, "t_")])];
}

function toAssetsUrl(fullPath) {
  const norm = fullPath.split(path.sep).join("/");
  for (const marker of ["/assets/Textures/", "/assets/SysTextures/"]) {
    const idx = norm.toLowerCase().indexOf(marker.toLowerCase());
    if (idx >= 0) return norm.slice(idx);
  }
  return null;
}

function tilePackage(packageName) {
  const lower = (packageName || "").toLowerCase();
  const rest = lower.startsWith("t_") ? lower.slice(2) : null;
  if (!rest) return false;
  const parts = rest.split("_");
  return parts.length === 2 && parts.every((p) => p.length && /^\d+$/.test(p));
}

/** Как Rust texture_file — кандидаты путей под assets/. */
function candidateRels(packageName, textureName, kind) {
  const pkgs = packageDirNames(packageName);
  const names = [...new Set([textureName, textureName.toLowerCase(), textureName.toUpperCase()])];
  const rels = [];
  for (const pkg of pkgs) {
    for (const name of names) {
      if (kind === "mask" || tilePackage(pkg)) {
        rels.push(path.join(pkg, "height", `${name}.ktx2`));
        rels.push(path.join(pkg, "height", `${name}.png`));
        rels.push(path.join(pkg, `${name}.ktx2`));
        rels.push(path.join(pkg, `${name}.png`));
      }
      rels.push(path.join(pkg, pkg, `${name}.ktx2`));
      rels.push(path.join(pkg, pkg, `${name}.png`));
      rels.push(path.join(pkg, `${name}.ktx2`));
      rels.push(path.join(pkg, `${name}.png`));
      rels.push(path.join(pkg, "Texture", `${name}.ktx2`));
    }
  }
  return rels;
}

export function resolveTextureUrl(textureName, packageName, kind = "diffuse") {
  if (!textureName || !packageName) return null;
  for (const root of TEXTURE_ROOTS) {
    if (!fs.existsSync(root)) continue;
    for (const rel of candidateRels(packageName, textureName, kind)) {
      const full = path.join(root, rel);
      if (fs.existsSync(full)) {
        const url = toAssetsUrl(full);
        if (url) return url;
      }
    }
  }
  return null;
}

/**
 * @param {{ map: object, terrain: object, tileName: string, warnings?: string[] }} options
 */
export function buildGroundFromTerrain({ map, terrain, tileName, warnings = [] }) {
  const descs = [];
  const seenDiffuse = new Set();
  const pushDesc = (desc) => {
    if (!desc || seenDiffuse.has(desc.diffuseRef)) return;
    seenDiffuse.add(desc.diffuseRef);
    descs.push(desc);
  };

  const terrainExport = map.exports.find(
    (entry) =>
      map.objectName(entry.classRef) === "Engine.TerrainInfo" && map.names[entry.name] === terrain.name,
  );
  const propsLayers = terrainExport ? readExportObject(map, terrainExport).props?.Layers : null;
  const propList = Array.isArray(propsLayers) ? propsLayers.filter(Boolean) : [];
  for (const layer of propList) {
    pushDesc(parseLayerFromProps(layer, tileName));
  }

  // У части карт tagged Texture=None (size=1, ref=0), но в сыром Layers blob
  // object-ref на диффуз есть — без fallback пишем ложное «нет слоёв».
  if (!descs.length && Array.isArray(terrain.layers) && terrain.layers.length) {
    for (const bytes of terrain.layers) {
      for (const desc of parseLayerDescriptors(map, bytes, tileName)) pushDesc(desc);
    }
    if (descs.length) {
      warnings.push(`${tileName}: покрытие из raw Layers (props Texture=None)`);
    }
  } else if (!descs.length && !propList.length && Array.isArray(terrain.layers)) {
    for (const bytes of terrain.layers) {
      pushDesc(parseLayerDescriptor(map, bytes, tileName));
    }
  }

  if (!descs.length) {
    warnings.push(`${tileName}: нет слоёв покрытия`);
    return null;
  }

  const base = descs[0];
  const baseUrl = resolveTextureUrl(base.diffuseName, base.diffusePackage, "diffuse");
  if (!baseUrl) {
    warnings.push(`${tileName}: нет диффуза базы ${base.diffusePackage}.${base.diffuseName}`);
    return null;
  }

  const prepared = [];
  for (const layer of descs.slice(1)) {
    const url = resolveTextureUrl(layer.diffuseName, layer.diffusePackage, "diffuse");
    if (!url) {
      warnings.push(`${tileName}: пропуск слоя без текстуры ${layer.diffuseRef}`);
      continue;
    }
    const mask = layer.alphaName
      ? resolveTextureUrl(layer.alphaName, layer.alphaPackage ?? `T_${tileName}`, "mask")
      : null;
    if (layer.alphaName && !mask) {
      warnings.push(`${tileName}: нет AlphaMap ${layer.alphaPackage}.${layer.alphaName}`);
    }
    prepared.push({
      u: layer.u,
      v: layer.v,
      panU: layer.panU ?? 0,
      panV: layer.panV ?? 0,
      rot: layer.rot ?? 0,
      axis: layer.axis ?? 0,
      layerYaw: layer.layerYaw ?? 0,
      uv: layer.uv ?? null,
      material: materialId(layer.diffuseRef),
      alphaMap: layer.alphaName ? `${layer.alphaPackage}.${layer.alphaName}` : null,
      mask,
    });
  }

  const packLayer = (layer, index) => {
    const out = {
      u: layer.u,
      v: layer.v,
      material: layer.material,
      alphaMap: layer.alphaMap,
      mask: layer.mask,
      weight: Math.floor(index / 4),
      channel: index % 4,
    };
    if (layer.panU) out.panU = layer.panU;
    if (layer.panV) out.panV = layer.panV;
    if (layer.rot) out.rot = layer.rot;
    if (layer.axis) out.axis = layer.axis;
    if (layer.layerYaw) out.layerYaw = layer.layerYaw;
    if (layer.uv) out.uv = layer.uv;
    return out;
  };

  const masked = prepared.filter((layer) => layer.mask).map((layer, index) => packLayer(layer, index));
  const baseDoc = {
    u: base.u,
    v: base.v,
    material: materialId(base.diffuseRef),
  };
  if (base.panU) baseDoc.panU = base.panU;
  if (base.panV) baseDoc.panV = base.panV;
  if (base.rot) baseDoc.rot = base.rot;
  if (base.axis) baseDoc.axis = base.axis;
  if (base.layerYaw) baseDoc.layerYaw = base.layerYaw;
  if (base.uv) baseDoc.uv = base.uv;

  return { base: baseDoc, layers: masked };
}


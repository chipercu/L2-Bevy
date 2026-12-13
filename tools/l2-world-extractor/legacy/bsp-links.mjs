import { decodePolys } from "./bsp-polys.mjs";

// Version-specific candidate linkage, not a general UModel decoder.
export function resolveShortModel(pkg, modelRef) {
  if (pkg.version !== 123 || pkg.license !== 37) throw new Error("Unsupported BSP version");
  const model = pkg.exports[modelRef - 1];
  if (!Number.isInteger(modelRef) || modelRef <= 0 || !model || pkg.objectName(model.classRef).split(".").pop() !== "Model" || model.size !== 72)
    throw new Error("Expected short Model export");
  const start = model.dataOffset, end = start + model.size;
  if (!Number.isSafeInteger(start) || start < 0 || end > pkg.data.length) throw new Error("Invalid Model range");
  let p = start + 55;
  const byte = () => { if (p >= end) throw new Error("Truncated Model reference"); return pkg.data[p++]; };
  const first = byte();
  if (first & 128) throw new Error("Expected positive Polys reference");
  let ref = first & 63, more = first & 64;
  for (let i = 1; more; i++) {
    if (i > 4) throw new Error("Invalid compact reference");
    const b = byte();
    if (i === 4 && b > 15) throw new Error("Reference overflow");
    ref += (b & 127) * 2 ** (6 + 7 * (i - 1));
    more = i < 4 && (b & 128);
  }
  const polys = pkg.exports[ref - 1];
  if (!ref || !polys || pkg.objectName(polys.classRef).split(".").pop() !== "Polys") throw new Error("Model reference does not resolve to Polys");
  return { modelRef, polysRef: ref, polygons: decodePolys(pkg, polys) };
}

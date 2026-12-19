// Offline, read-only package table reader for material inventory. No tagged-property guesses.
import { createHash } from "node:crypto";
import { readTextureMetadata } from "./texture-metadata.mjs";

const MAGIC = 0x9e2a83c1;
const MAX_ENTRIES = 1_000_000;
const MAX_BYTES = 256 * 1024 * 1024;
const hash = data => createHash("sha256").update(data).digest("hex");
export const key = value => value.toLowerCase();
export const packageName = file => file.replace(/^.*[\\/]/, "").replace(/\.[^.]+$/, "");

export function scanPackage(source, file, { onPackage = null, textureMetadata = true, tableReader = null } = {}) {
  if (!Buffer.isBuffer(source) || source.length > MAX_BYTES) throw Error("package size limit");
  let data = source;
  let wrapper = "raw";
  if (source.length < 4 || source.readUInt32LE(0) !== MAGIC) {
    wrapper = source.subarray(0, 28).toString("utf16le");
    if (wrapper !== "Lineage2Ver111" && wrapper !== "Lineage2Ver121") {
      throw Error("unsupported package wrapper: " + JSON.stringify(wrapper));
    }
    const basename = file.replace(/^.*[\\/]/, "").toLowerCase();
    const xor = wrapper.endsWith("121")
      ? [...basename].reduce((sum, ch) => sum + ch.charCodeAt(0), 0) & 255 : 0xac;
    data = Buffer.alloc(source.length - 28);
    for (let i = 0; i < data.length; i++) data[i] = source[i + 28] ^ xor;
  }
  // Choose one table reader per operation. Existing exporters keep their metadata and diagnostics.
  if (tableReader) return tableReader(data);
  let pos = 0, end = data.length;
  const requireBytes = n => {
    if (!Number.isSafeInteger(n) || n < 0 || pos < 0 || pos + n > end) throw Error("table bounds at " + pos);
  };
  const u8 = () => { requireBytes(1); return data[pos++]; };
  const u32 = () => { requireBytes(4); const v = data.readUInt32LE(pos); pos += 4; return v; };
  const i32 = () => u32() | 0;
  const compact = () => {
    let b = u8(), magnitude = b & 63;
    const negative = !!(b & 128);
    if (b & 64) {
      for (let i = 0; i < 4; i++) {
        b = u8();
        if (i === 3 && (b & 224)) throw Error("invalid compact index");
        magnitude += (b & (i === 3 ? 31 : 127)) * 2 ** (6 + i * 7);
        if (!(b & 128) || i === 3) break;
      }
    }
    if (magnitude > (negative ? 2147483648 : 2147483647)) throw Error("compact index overflow");
    return negative ? -magnitude : magnitude;
  };
  if (u32() !== MAGIC) throw Error("invalid package magic");
  const versionWord = u32();
  const version = versionWord & 65535, license = versionWord >>> 16;
  if (version < 100 || version > 150) throw Error("unsupported package version " + version);
  const flags = u32();
  const tables = ["names", "exports", "imports"].map(name => ({ name, count: u32(), offset: u32() }));
  const headerEnd = pos;
  for (const t of tables) {
    if (t.count > MAX_ENTRIES || (t.count && (t.offset < headerEnd || t.offset >= data.length))) throw Error("invalid " + t.name + " table");
  }
  const active = tables.filter(t => t.count);
  if (new Set(active.map(t => t.offset)).size !== active.length) throw Error("overlapping table starts");
  function readTable(name, read) {
    const t = tables.find(t => t.name === name);
    if (!t.count) return [];
    pos = t.offset;
    end = Math.min(data.length, ...active.filter(x => x.offset > pos).map(x => x.offset));
    return Array.from({ length: t.count }, read);
  }
  const names = readTable("names", () => {
    const len = compact(), bytes = len < 0 ? -len * 2 : len;
    if (!len || bytes > 65536) throw Error("invalid name length");
    requireBytes(bytes);
    const terminator = len < 0 ? data.readUInt16LE(pos + bytes - 2) : data[pos + bytes - 1];
    if (terminator !== 0) throw Error("unterminated name");
    const name = data.toString(len < 0 ? "utf16le" : "latin1", pos, pos + bytes - (len < 0 ? 2 : 1));
    pos += bytes; u32(); return name;
  });
  const nameAt = index => {
    if (index < 0 || index >= names.length) throw Error("invalid name index " + index);
    return names[index];
  };
  const imports = readTable("imports", (_, i) => ({
    ref: -i - 1, classPackage: nameAt(compact()), className: nameAt(compact()),
    outer: i32(), name: nameAt(compact())
  }));
  const exports = readTable("exports", (_, i) => {
    const classRef = compact(), superRef = compact(), outer = i32(), name = nameAt(compact());
    const flags = u32(), size = compact(), offset = size > 0 ? compact() : 0;
    if (size < 0 || offset < 0 || (size && (offset < headerEnd || offset + size > data.length))) throw Error("invalid export extent");
    return { ref: i + 1, classRef, superRef, outer, name, flags, size, offset };
  });
  const object = ref => ref > 0 ? exports[ref - 1] : imports[-ref - 1];
  function pathOf(ref, seen = new Set()) {
    if (!ref) return null;
    if (seen.has(ref) || seen.size >= 64) throw Error("outer cycle/depth at " + ref);
    const entry = object(ref);
    if (!entry) throw Error("invalid object reference " + ref);
    seen.add(ref);
    const parent = pathOf(entry.outer, seen);
    return parent ? parent + "." + entry.name : ref > 0 ? packageName(file) + "." + entry.name : entry.name;
  }
  const issues = [];
  function safePath(ref, owner, field) {
    try { return pathOf(ref); }
    catch (error) { issues.push({ owner, field, ref, error: error.message }); return null; }
  }
  for (const e of imports) e.path = safePath(e.ref, e.ref, "path");
  for (const e of exports) {
    e.path = safePath(e.ref, e.ref, "path");
    e.classPath = e.classRef === 0 ? "Core.Class" : safePath(e.classRef, e.ref, "classRef");
    e.superPath = safePath(e.superRef, e.ref, "superRef");
    if (textureMetadata && e.classPath && key(e.classPath) === "engine.texture") {
      try { e.texture = readTextureMetadata(data, names, e, version, license); }
      catch (error) { e.texture = { error: error.message }; }
    }
  }
  if (onPackage) onPackage({ data, names, imports, exports });
  return { file, package: packageName(file), bytes: source.length, sha256: hash(source),
    wrapper, version, license, flags, nameCount: names.length, imports, exports, issues };
}

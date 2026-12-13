/**
 * Разбор Unreal Engine 2 пакетов (.unr / .utx / .usx) для L2.
 * Локальная копия (ориентир: l2web/tools/utils/unreal/package.mjs) — правим только здесь.
 */

import fs from "node:fs";
import path from "node:path";

/** Открывает и расшифровывает Unreal пакет. Возвращает объект pkg с методами чтения. */
export function openPackage(file) {
  const encrypted = fs.readFileSync(file);
  const header = encrypted.subarray(0, 28).toString("utf16le");
  const crypt = Number(header.slice(11));
  let xor = 0xac;
  if (crypt === 121) {
    const base = path.basename(file).toLowerCase();
    xor = [...base].reduce((sum, char) => sum + char.charCodeAt(0), 0) & 0xff;
  }
  const data = Buffer.alloc(encrypted.length - 28);
  for (let i = 0; i < data.length; i += 1) data[i] = encrypted[i + 28] ^ xor;
  const pkg = { data, offset: 0 };
  const u8 = () => data[pkg.offset++];
  const u16 = () => {
    const value = data.readUInt16LE(pkg.offset);
    pkg.offset += 2;
    return value;
  };
  const u32 = () => {
    const value = data.readUInt32LE(pkg.offset);
    pkg.offset += 4;
    return value >>> 0;
  };
  const i32 = () => {
    const value = data.readInt32LE(pkg.offset);
    pkg.offset += 4;
    return value;
  };
  function compact() {
    let output = 0;
    let signed = false;
    for (let i = 0; i < 5; i += 1) {
      const byte = u8();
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
    return signed ? (output === 0 ? -2147483648 : -output) : output;
  }
  function readString() {
    const length = compact();
    if (length === 0) return "";
    if (length > 0) {
      const text = data.toString("latin1", pkg.offset, pkg.offset + length - 1);
      pkg.offset += length;
      return text;
    }
    const bytes = -length * 2;
    const text = data.toString("utf16le", pkg.offset, pkg.offset + bytes - 2);
    pkg.offset += bytes;
    return text;
  }
  function propertySize(sizeCode) {
    switch (sizeCode) {
      case 0: return 1;
      case 1: return 2;
      case 2: return 4;
      case 3: return 12;
      case 4: return 16;
      case 5: return u8();
      case 6: return data.readUInt16LE((pkg.offset += 2) - 2);
      case 7: return i32();
      default: throw new Error(`size ${sizeCode}`);
    }
  }
  if (u32() !== 0x9e2a83c1) throw new Error(`Не пакет: ${file}`);
  pkg.version = u16();
  pkg.license = u16();
  u32();
  const nameCount = u32();
  const nameOffset = u32();
  const exportCount = u32();
  const exportOffset = u32();
  const importCount = u32();
  const importOffset = u32();
  pkg.offset = nameOffset;
  pkg.names = [];
  for (let i = 0; i < nameCount; i += 1) {
    pkg.names.push(readString());
    i32();
  }
  pkg.offset = importOffset;
  pkg.imports = [];
  for (let i = 0; i < importCount; i += 1) {
    pkg.imports.push({ classPackage: compact(), className: compact(), packageRef: i32(), name: compact() });
  }
  pkg.offset = exportOffset;
  pkg.exports = [];
  for (let i = 0; i < exportCount; i += 1) {
    pkg.exports.push({
      classRef: compact(),
      superRef: compact(),
      packageRef: i32(),
      name: compact(),
      flags: i32(),
      size: compact(),
      dataOffset: compact(),
    });
  }
  Object.assign(pkg, { u8, u16, u32, i32, compact, readString, propertySize });
  pkg.objectName = (ref, depth = 0) => {
    if (!ref || depth > 16) return "";
    const item = ref > 0 ? pkg.exports[ref - 1] : pkg.imports[-ref - 1];
    if (!item) return "";
    const name = pkg.names[item.name] ?? "";
    if (!item.packageRef) return name;
    const parent = pkg.objectName(item.packageRef, depth + 1);
    return parent ? `${parent}.${name}` : name;
  };
  pkg.resolve = (ref) => {
    if (!ref) return null;
    if (ref > 0) {
      const item = pkg.exports[ref - 1];
      return { ref, item, name: pkg.names[item.name], className: pkg.objectName(item.classRef) };
    }
    const item = pkg.imports[-ref - 1];
    return { ref, item, name: pkg.names[item.name], className: pkg.names[item.className] };
  };
  return pkg;
}

/** Читает блок свойств Unreal пакета, вызывая onValue(name, start, size, type) для каждого. */
export function readProperties(pkg, onValue) {
  for (;;) {
    const name = pkg.names[pkg.compact()];
    if (name === "None") return;
    const info = pkg.u8();
    const type = info & 15;
    let size = (info & 112) >> 4;
    const array = (info & 128) !== 0;
    if (type === 10) pkg.compact();
    size = pkg.propertySize(size);
    if (array && type !== 3) pkg.u8();
    const start = pkg.offset;
    onValue?.(name, start, size, type);
    pkg.offset = start + size;
  }
}

/** Читает свойства объекта по имени из пакета и возвращает { props, className }. */
export function readObjectProperties(pkg, objectName) {
  for (const exp of pkg.exports) {
    if (pkg.names[exp.name] !== objectName) continue;
    pkg.offset = exp.dataOffset;
    const props = {};
    readProperties(pkg, (propName, start, size, type) => {
      props[propName] = decodePackageProperty(pkg, start, size, type);
    });
    return { props, className: pkg.objectName(exp.classRef) };
  }
  return null;
}

/** Декодирует значение свойства Unreal пакета в зависимости от типа (UE2.x). */
export function decodePackageProperty(pkg, start, size, type) {
  switch (type) {
    case 0: return pkg.data[start];
    case 1: return pkg.data.readInt32LE(start);
    case 2: return pkg.data.readFloatLE(start);
    case 3: return pkg.data[start] !== 0;
    case 5:
    case 6: {
      if (size === 1) {
        const idx = pkg.data[start];
        return pkg.names[idx] ?? String(idx);
      }
      const idx = pkg.data.readInt32LE(start);
      return pkg.names[idx] ?? String(idx);
    }
    case 7: {
      let ref;
      if (size === 1) ref = pkg.data[start];
      else ref = pkg.data.readInt32LE(start);
      const resolved = pkg.resolve(ref);
      return resolved ? resolved.name : `Object(${ref})`;
    }
    default: {
      const text = pkg.data.toString("latin1", start, start + size).replace(/\0+$/, "");
      return text || `type${type}:${size}b`;
    }
  }
}

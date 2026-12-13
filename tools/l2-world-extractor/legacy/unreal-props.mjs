/**
 * Чтение tagged properties UE2 из openPackage.
 * Локальная копия (ориентир: l2web/tools/utils/unreal/props.mjs) — правим только здесь.
 */

function readColorBgra(data, start) {
  return {
    b: data[start],
    g: data[start + 1],
    r: data[start + 2],
    a: data[start + 3],
  };
}

export function shortClass(className) {
  if (!className) return "";
  return className.split(".").pop() || className;
}

export function pickProps(props, keys) {
  const out = {};
  if (!props) return out;
  for (const key of keys) {
    if (props[key] !== undefined) out[key] = props[key];
  }
  return out;
}

/**
 * Actor state-frame перед tagged props (StaticMeshActor / Emitter / Light / …).
 * AmbientSoundObject и подобные — без frame.
 */
export function skipActorFrame(pkg) {
  pkg.compact();
  pkg.compact();
  pkg.offset += 8;
  pkg.i32();
  pkg.compact();
}

/**
 * Классы карты, у которых перед свойствами идёт Actor state-frame.
 * SpriteEmitter / MeshEmitter / TrailEmitter — не Actor, кадра нет.
 */
export function needsActorFrame(className) {
  const c = shortClass(className);
  if (/AmbientSound/i.test(c)) return false;
  if (/Emitter$/i.test(c) && !/^Emitter$/i.test(c)) return false;
  return /Actor$|Brush$|^Emitter$|Mover$|Light$|Camera$|PlayerStart$|Volume$|ZoneInfo$|SkyZoneInfo$|TerrainInfo$|Info$|Sun$|Moon$/i.test(
    c,
  );
}

/** Dynamic-array из tagged-структур (ColorScale, SizeScale, SequenceItems, …), не object-ref. */
const TAGGED_DYNAMIC_ARRAYS = new Set([
  "ColorScale",
  "SizeScale",
  "WeatherRangeTime",
  "AmbientSoundRangeTime",
  "FadeOutFactor",
  "SizeScaleRepeats",
  "SequenceItems", // MaterialSequence
  "DecoLayers", // TerrainInfo.DecorationLayer
]);

function readDynamicArray(pkg, name, start, size) {
  const saved = pkg.offset;
  const arrEnd = start + size;
  pkg.offset = start;
  const count = pkg.u8();

  let value;
  if (TAGGED_DYNAMIC_ARRAYS.has(name) && count > 0) {
    const items = [];
    let ok = true;
    for (let i = 0; i < count && pkg.offset < arrEnd; i += 1) {
      const before = pkg.offset;
      try {
        items.push(collectProps(pkg, arrEnd));
      } catch {
        ok = false;
        break;
      }
      if (pkg.offset === before) {
        ok = false;
        break;
      }
    }
    if (ok && items.length === count) value = items;
  }

  if (value === undefined) {
    pkg.offset = start;
    pkg.u8();
    const refs = [];
    let okRefs = true;
    try {
      for (let i = 0; i < count && pkg.offset < arrEnd; i += 1) {
        const ref = pkg.compact();
        refs.push(pkg.objectName(ref) || `ref(${ref})`);
      }
      if (pkg.offset > arrEnd + 2) okRefs = false;
    } catch {
      okRefs = false;
    }
    value =
      okRefs && refs.length === count
        ? { count, refs }
        : {
            count,
            size,
            hex: pkg.data.subarray(start, start + Math.min(size, 32)).toString("hex"),
          };
  }

  pkg.offset = saved;
  return value;
}

/**
 * Собирает tagged properties до None / end.
 * @returns {Record<string, any>}
 */
export function collectProps(pkg, end) {
  const out = {};
  for (;;) {
    if (pkg.offset >= end) break;
    const nameIndex = pkg.compact();
    const name = pkg.names[nameIndex];
    if (name === "None") break;
    if (!name) break;

    const info = pkg.u8();
    const type = info & 15;
    let sizeCode = (info & 112) >> 4;
    const arrayFlag = (info & 128) !== 0;
    let structName = null;
    if (type === 10) structName = pkg.names[pkg.compact()];
    const size = pkg.propertySize(sizeCode);
    let arrayIndex = null;
    if (arrayFlag && type !== 3) arrayIndex = pkg.u8();
    const start = pkg.offset;

    let value;
    if (type === 3) {
      value = arrayFlag;
    } else if (type === 4 && size >= 4) {
      value = pkg.data.readFloatLE(start);
    } else if (type === 2 && size >= 4) {
      value = pkg.data.readInt32LE(start);
    } else if (type === 1 && size >= 1) {
      value = size === 1 ? pkg.data[start] : pkg.data.readInt32LE(start);
    } else if (type === 0 && size >= 1) {
      value = pkg.data[start];
    } else if (type === 5) {
      // ObjectProperty: INDEX (compact). size=1 часто = None (0); size≥2 — import/export ref.
      const saved = pkg.offset;
      pkg.offset = start;
      try {
        if (size <= 0) {
          value = null;
        } else {
          const ref = pkg.compact();
          value = ref ? pkg.objectName(ref) || null : null;
          // Если в заявленном size ещё байты — иногда ref обрезан sizeCode; дочитаем полный compact.
          if (!value && size >= 2 && pkg.offset < start + size) {
            pkg.offset = start;
            const again = pkg.compact();
            value = again ? pkg.objectName(again) || null : null;
          }
        }
      } catch {
        value = null;
      }
      pkg.offset = saved;
    } else if (type === 6) {
      const saved = pkg.offset;
      pkg.offset = start;
      try {
        value = pkg.names[pkg.compact()] ?? null;
      } catch {
        value = null;
      }
      pkg.offset = saved;
    } else if (type === 11 && size >= 12) {
      value = {
        x: pkg.data.readFloatLE(start),
        y: pkg.data.readFloatLE(start + 4),
        z: pkg.data.readFloatLE(start + 8),
      };
    } else if (type === 12 && size >= 12) {
      value = {
        pitch: pkg.data.readInt32LE(start),
        yaw: pkg.data.readInt32LE(start + 4),
        roll: pkg.data.readInt32LE(start + 8),
      };
    } else if (type === 13) {
      const saved = pkg.offset;
      pkg.offset = start;
      try {
        const length = pkg.compact();
        if (length > 0) value = pkg.data.toString("latin1", pkg.offset, pkg.offset + length - 1);
        else if (length < 0) {
          const bytes = -length * 2;
          value = pkg.data.toString("utf16le", pkg.offset, pkg.offset + bytes - 2);
        } else value = "";
      } catch {
        value = null;
      }
      pkg.offset = saved;
    } else if (type === 10) {
      if (structName === "Vector" && size >= 12) {
        value = {
          x: pkg.data.readFloatLE(start),
          y: pkg.data.readFloatLE(start + 4),
          z: pkg.data.readFloatLE(start + 8),
        };
      } else if (structName === "Rotator" && size >= 12) {
        value = {
          pitch: pkg.data.readInt32LE(start),
          yaw: pkg.data.readInt32LE(start + 4),
          roll: pkg.data.readInt32LE(start + 8),
        };
      } else if (structName === "Color" && size >= 4) {
        value = readColorBgra(pkg.data, start);
      } else if (structName === "Range") {
        const saved = pkg.offset;
        pkg.offset = start;
        try {
          const inner = collectProps(pkg, start + size);
          value = { min: inner.Min ?? 0, max: inner.Max ?? inner.Min ?? 0 };
        } catch {
          value = { structName, size };
        }
        pkg.offset = saved;
      } else if (structName === "RangeVector") {
        const saved = pkg.offset;
        pkg.offset = start;
        try {
          const inner = collectProps(pkg, start + size);
          value = { x: inner.X, y: inner.Y, z: inner.Z };
        } catch {
          value = { structName, size };
        }
        pkg.offset = saved;
      } else {
        const saved = pkg.offset;
        pkg.offset = start;
        try {
          value = collectProps(pkg, start + size);
        } catch {
          value = { structName, size };
        }
        pkg.offset = saved;
      }
    } else if (type === 9) {
      value = readDynamicArray(pkg, name, start, size);
    } else {
      value = {
        type,
        size,
        ...(structName ? { structName } : {}),
        hex: pkg.data.subarray(start, start + Math.min(size, 24)).toString("hex"),
      };
    }

    if (arrayIndex != null) {
      if (!Array.isArray(out[name])) out[name] = [];
      out[name][arrayIndex] = value;
    } else {
      out[name] = value;
    }

    pkg.offset = start + size;
  }
  return out;
}

/** Собирает строковые ObjectProperty-ссылки вида Package.Name из props. */
export function collectObjectRefs(props) {
  const refs = [];
  if (!props) return refs;
  for (const [key, value] of Object.entries(props)) {
    if (typeof value === "string" && value.includes(".") && value !== "None") {
      refs.push({ slot: key, ref: value });
    }
  }
  return refs;
}

/**
 * Читает один export: optional actor frame + tagged props.
 * @returns {{ name: string, className: string, shortClass: string, outer: string|null, size: number, props: object, error?: string }}
 */
export function readExportObject(pkg, exp) {
  const className = pkg.objectName(exp.classRef) || "(null)";
  const name = pkg.names[exp.name];
  const outer = pkg.objectName(exp.packageRef) || null;
  const end = exp.dataOffset + exp.size;
  pkg.offset = exp.dataOffset;

  let frameSkipped = false;
  if (needsActorFrame(className)) {
    try {
      skipActorFrame(pkg);
      frameSkipped = true;
    } catch {
      pkg.offset = exp.dataOffset;
    }
  }

  let props = {};
  let error;
  try {
    props = collectProps(pkg, end);
  } catch (e) {
    error = e.message;
  }

  return {
    name,
    className,
    shortClass: shortClass(className),
    outer,
    size: exp.size,
    flags: exp.flags >>> 0,
    frameSkipped,
    props,
    ...(error ? { error } : {}),
  };
}

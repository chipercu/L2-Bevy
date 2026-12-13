/**
 * Worker: один тайл → высота + ground (для пула экспорта).
 */
import { parentPort, workerData } from "node:worker_threads";
import { extractTerrainFromUnr } from "./height-from-unr.mjs";

const { unrFile, client, tile } = workerData;
const result = extractTerrainFromUnr({ unrFile, client });
if (!result.ok) {
  parentPort.postMessage({ tile, ok: false, error: result.error });
} else {
  parentPort.postMessage({
    tile,
    ok: true,
    field: result.field,
    ground: result.ground,
    groundWarnings: result.groundWarnings ?? [],
    width: result.width,
    height: result.height,
    zMin: result.zMin,
    zMax: result.zMax,
  });
}

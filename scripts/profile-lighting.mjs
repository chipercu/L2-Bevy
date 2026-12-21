import {readFile} from "node:fs/promises";
import {setTimeout as wait} from "node:timers/promises";
import {checkLampShadows} from "./check-lamp-shadows.mjs";
import {profileChrome} from "./profile-chrome.mjs";

const port = Number(process.argv[2] ?? 8030);
const seconds = Number(process.argv[3] ?? 4);
if (!Number.isInteger(seconds) || seconds < 1 || seconds > 120) {
  throw Error("node scripts/profile-lighting.mjs [port] [seconds]");
}

function instrument() {
  const stats = window.l2Frames = {count:0, times:null};
  addEventListener("l2-editor", ({detail:{channel, value}}) => {
    if (["metrics", "world-status", "environment"].includes(channel)) stats[channel] = value;
  });
  const request = GPUAdapter.prototype.requestDevice;
  GPUAdapter.prototype.requestDevice = async function(...args) {
    const device = await request.apply(this, args);
    window.l2LightingDevice = device;
    device.addEventListener("uncapturederror", event => stats.error = event.error.message);
    device.lost.then(info => stats.error = "Device lost " + info.reason);
    return device;
  };
  const acquire = GPUCanvasContext.prototype.getCurrentTexture;
  GPUCanvasContext.prototype.getCurrentTexture = function() {
    const texture = acquire.call(this);
    if (this.canvas.id === "scene-canvas") {
      stats.count++;
      stats.times?.push(performance.now());
    }
    return texture;
  };
}

await profileChrome("editor", port, "1920,1080", instrument, async ({evaluate, send}) => {
  const command = value => evaluate("l2EditorCommands.push(" + JSON.stringify(value) + ")");
  const hall = "20,-29.7,33.77,1,-0.02,0";
  const {product} = await send("Browser.getVersion");
  console.log(JSON.stringify({product, seconds}));
  for (let i = 0; i < 120; i++) {
    await wait(1000);
    if (await evaluate("window.l2Frames?.count > 30 && !!window.l2EditorCommands")) break;
    if (i === 119) throw Error("Сцена WebGPU не запустилась за 120 с");
  }
  await command("bsp-view:" + hall);
  await wait(13000);

  async function measure(point, pose = hall, lighting = "1,0,1") {
    const settings = "13,10000,300,1,0.75,1,650," + lighting;
    if (pose !== hall) await command("bsp-view:" + pose);
    await command("environment:" + settings);
    await wait(1500);
    const ready = stats => {
      if (stats.error) throw Error(stats.error);
      const world = stats["world-status"] ?? "";
      const loaded = /объектов (\d+)\/(\d+).*ошибок 0$/.exec(world);
      const pos = stats.metrics?.split("|")[5]?.split(",").map(Number);
      return loaded && Number(loaded[1]) > 0 && loaded[1] === loaded[2] &&
        stats.environment === settings && pos?.length === 3 &&
        pos.every((p,i) => Math.abs(p - Number(pose.split(",")[i])) < 0.1);
    };
    for (let i = 0; ; i++) {
      const stats = await evaluate("l2Frames");
      if (ready(stats)) break;
      if (i === 60) throw Error("Сцена не готова " + JSON.stringify(stats));
      await wait(500);
    }
    const world = await evaluate("l2Frames.times=[]; l2Frames['world-status']");
    await wait(seconds * 1000);
    const stats = await evaluate(`(() => {
      const canvas = document.querySelector("#scene-canvas");
      const sample = {...l2Frames, size:[canvas.width,canvas.height]};
      l2Frames.times = null;
      return sample;
    })()`);
    const t = stats.times;
    if (!ready(stats) || world !== stats["world-status"] || t.length < 3) {
      throw Error("Проверьте загрузку сцены и камеру в точке " + point);
    }
    const dt = t.slice(1).map((v,i) => v-t[i]).sort((a,b) => a-b);
    const percentile = p => +dt[Math.floor(dt.length * p)].toFixed(2);
    console.log(JSON.stringify({point, lighting, size:stats.size, world, intervals:dt.length,
      fps:+(1000 * dt.length / (t.at(-1)-t[0])).toFixed(2), p50ms:percentile(.5), p95ms:percentile(.95)}));
  }

  await measure("hall");
  await measure("hall-no-lamp-shadows", hall, "1,0,0");
  await measure("hall-no-lamps", hall, "0,0,0");
  await measure("hall-repeat");
  await measure("door", "10.6,-29.7,33.77,1,-0.02,0");
  await measure("side", "23,-29.7,33.77,0,-0.02,1");
  await measure("street", "5,-29.7,33.77,-1,-0.02,0");

  const shader = await readFile(new URL("../assets/shaders/world_light.wgsl", import.meta.url), "utf8");
  const fn = shader.match(/fn lamp_visibility\b[^]*?\n\}/)?.[0];
  if (!fn) throw Error("Missing lamp_visibility");
  const check = await evaluate("(" + checkLampShadows + ")(" + JSON.stringify(fn) + ")");
  console.log(JSON.stringify({lampVisibility:check}));
});

import {execFileSync} from "node:child_process";
import {setTimeout as wait} from "node:timers/promises";
import {profileChrome} from "./profile-chrome.mjs";

const [mode, portText, roundsText] = process.argv.slice(2);
const release = mode === "release";
const port = Number(portText ?? (release ? 8033 : 8030));
const rounds = Number(roundsText ?? 5);
if ((!release && mode !== "editor") || !Number.isInteger(port) || port < 1 || port > 65535 ||
    !Number.isInteger(rounds) || rounds < 1 || rounds > 150) {
  throw Error("node scripts/profile-client-memory.mjs editor|release [port] [rounds]");
}
// Keep counters only. A JS wrapper may outlive its GPU allocation and vice versa.
function instrument() {
  const stats = window.l2Profile = {textures:0, destroyed:0, freedBufferBytes:0, errors:0, submits:0};
  addEventListener("l2-editor", ({detail}) => {
    if (detail.channel === "world-status") stats.world = detail.value;
  });
  for (const method of ["instantiate", "instantiateStreaming"]) {
    const original = WebAssembly[method];
    WebAssembly[method] = async function(...args) {
      const result = await original(...args);
      const memory = (result.instance ?? result).exports.memory;
      if (memory) window.l2MemorySize = () => memory.buffer.byteLength;
      return result;
    };
  }
  function watch(proto, name, count) {
    const original = proto[name];
    proto[name] = function(...args) {
      const result = original.apply(this, args);
      count(this, result);
      return result;
    };
  }
  watch(GPUDevice.prototype, "createTexture", () => stats.textures++);
  watch(GPUTexture.prototype, "destroy", () => stats.destroyed++);
  watch(GPUBuffer.prototype, "destroy", buffer => stats.freedBufferBytes += buffer.size);
  watch(GPUQueue.prototype, "submit", () => stats.submits++);
  watch(GPUAdapter.prototype, "requestDevice", (_, task) => task.then(device => {
    device.addEventListener("uncapturederror", event => {
      stats.errors++;
      stats.lastError = event.error.message;
    });
    device.lost.then(info => stats.lost = info.reason);
  }));
}

await profileChrome(mode, port, "1280,800", instrument, async ({send, evaluate}) => {
  const mib = bytes => Math.round(bytes / 1048576);
  async function sample(point) {
    const {processInfo} = await send("SystemInfo.getProcessInfo", {}, null);
    const processes = processInfo.filter(p => /^(renderer|gpu)$/i.test(p.type) && Number.isSafeInteger(p.id));
    if (!processes.length) throw Error("Нет процессов Chrome");
    const ids = processes.map(p => p.id).join(",");
    const output = execFileSync("powershell.exe", ["-NoProfile", "-Command",
      "Get-Process -Id " + ids + " -ErrorAction SilentlyContinue | Select-Object Id,WorkingSet64,PrivateMemorySize64 | ConvertTo-Json -Compress",
    ], {windowsHide:true, encoding:"utf8"});
    const memory = {};
    for (const p of [JSON.parse(output)].flat()) {
      const type = processes.find(q => q.id === p.Id).type.toLowerCase();
      const entry = memory[type] ??= {workingMiB:0, privateMiB:0};
      entry.workingMiB += mib(p.WorkingSet64);
      entry.privateMiB += mib(p.PrivateMemorySize64);
    }
    const heap = await send("Runtime.getHeapUsage");
    const stats = await evaluate("({...l2Profile, wasm:l2MemorySize()})");
    const {wasm, freedBufferBytes, ...rest} = stats;
    console.log(JSON.stringify({point, ...memory, jsMiB:mib(heap.usedSize), wasmMiB:mib(wasm),
      freedBufferMiB:mib(freedBufferBytes), ...rest}));
    if (stats.errors || stats.lost) throw Error(stats.lastError || stats.lost);
    return stats;
  }

  async function start() {
    for (let i = 0; i < 120; i++) {
      await wait(1000);
      if (release) await evaluate(`{
        const install = document.querySelector('[data-transfer]:enabled:not([hidden])');
        if (install && !window.l2Started) { window.l2Started = true; install.click(); }
        document.querySelector('[data-play]:enabled:not([hidden])')?.click();
      }`);
      if (await evaluate("window.l2Profile?.submits > 30 && !!window.l2MemorySize")) return;
    }
    throw Error("Сцена WebGPU не запустилась за 120 с");
  }

  async function move(key) {
    // Release has no editor commands. Sweep sideways across the streaming radius.
    const input = {key, code:"Key" + key.toUpperCase(), windowsVirtualKeyCode:key.toUpperCase().charCodeAt(0)};
    await send("Input.dispatchKeyEvent", {type:"keyDown", ...input});
    await wait(4750);
    await send("Input.dispatchKeyEvent", {type:"keyUp", ...input});
    await wait(3500);
  }

  await start();
  await wait(5000);
  const initial = await sample("initial");
  if (release) {
    await evaluate("document.querySelector('canvas').focus()");
    await send("Input.dispatchMouseEvent", {type:"mouseWheel", x:600, y:450, deltaY:-6200, deltaX:0});
    await wait(500);
  }
  for (let i = 1; i <= rounds; i++) {
    for (const [key, pose] of [["a","0,-20,33,1,-0.2,0"], ["d","0,30,475,1,-0.2,0"]]) {
      if (release) await move(key);
      else {
        await evaluate("l2EditorCommands.push('bsp-view:" + pose + "')");
        await wait(5200);
      }
      await sample(i + (release ? key : key === "a" ? "-town" : "-south"));
    }
  }
  await send("HeapProfiler.collectGarbage");
  const final = await sample("afterGC");
  if (final.textures === initial.textures || final.submits === initial.submits) {
    throw Error("Проверьте движение камеры и загрузку окружения");
  }
});

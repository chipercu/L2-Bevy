// Windows, local previews only. No instrumentation is bundled with the client.
import {execFileSync, spawn} from "node:child_process";
import {access} from "node:fs/promises";
import path from "node:path";
import {setTimeout as wait} from "node:timers/promises";
import {fileURLToPath} from "node:url";

const [mode, portText, roundsText] = process.argv.slice(2);
const release = mode === "release";
const port = Number(portText ?? (release ? 8033 : 8030));
const rounds = Number(roundsText ?? 5);
if ((!release && mode !== "editor") || !Number.isInteger(port) || port < 1 || port > 65535 ||
    !Number.isInteger(rounds) || rounds < 1 || rounds > 150) {
  throw Error("node scripts/profile-client-memory.mjs editor|release [port] [rounds]");
}
const url = "http://127.0.0.1:" + port + "/";
const policy = await fetch(url + "release-trust.mjs", {redirect:"error", signal:AbortSignal.timeout(5000)});
if (!policy.ok || !(await policy.text()).includes("localMode='" + mode + "'")) {
  throw Error("Запустите локальный клиент в режиме " + mode);
}
const exe = path.join(process.env.ProgramFiles, "Google/Chrome/Application/chrome.exe");
await access(exe);
const profile = fileURLToPath(new URL("../target/memory-chrome-" + mode, import.meta.url));
const chrome = spawn(exe, [
  "--headless=new", "--remote-debugging-pipe", "--user-data-dir=" + profile,
  "--no-first-run", "--disable-background-networking", "--window-size=1280,800", "about:blank",
], {stdio:["ignore","ignore","ignore","pipe","pipe"], windowsHide:true});

// CDP pipe messages are NUL-delimited. Only one request at a time.
let session, sequence = 0, pending, partial = "";
chrome.stdio[4].setEncoding("utf8").on("data", chunk => {
  const messages = (partial + chunk).split("\0");
  partial = messages.pop();
  for (const raw of messages) {
    const message = JSON.parse(raw);
    if (pending && message.id === sequence) pending(message);
  }
});
chrome.once("exit", () => pending?.({error:{message:"Chrome завершён"}}));
async function send(method, params = {}, sessionId = session) {
  if (chrome.exitCode !== null) throw Error("Chrome завершён");
  let timeout;
  try {
    return await new Promise((resolve, reject) => {
      timeout = setTimeout(() => reject(Error("Таймаут " + method)), 30000);
      pending = msg => msg.error ? reject(Error(msg.error.message)) : resolve(msg.result);
      const request = {id:++sequence, method, params, sessionId:sessionId ?? undefined};
      chrome.stdio[3].write(JSON.stringify(request) + "\0");
    });
  } finally {
    pending = null;
    clearTimeout(timeout);
  }
}
async function evaluate(expression) {
  const {result, exceptionDetails} = await send("Runtime.evaluate", {expression, returnByValue:true});
  if (exceptionDetails) throw Error(result.description ?? exceptionDetails.text);
  return result.value;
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
  const {targetInfos} = await send("Target.getTargets");
  const {targetId} = targetInfos.find(t => t.type === "page" && t.url === "about:blank");
  session = (await send("Target.attachToTarget", {targetId, flatten:true})).sessionId;
  await send("Page.enable");
  await send("Page.addScriptToEvaluateOnNewDocument", {source:"(" + instrument + ")()"});
  await send("Page.navigate", {url});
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

try {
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
} finally {
  await send("Browser.close", {}, null).catch(() => chrome.kill());
}

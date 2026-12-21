// Windows, local previews only. No instrumentation is bundled with the client.
import {spawn} from "node:child_process";
import {access} from "node:fs/promises";
import path from "node:path";
import {fileURLToPath} from "node:url";

export async function profileChrome(mode, port, size, instrument, run) {
  if (!["editor","release"].includes(mode) || !Number.isInteger(port) || port < 1 || port > 65535) {
    throw Error("Неверный режим или порт");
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
    "--no-first-run", "--disable-background-networking", "--window-size=" + size, "about:blank",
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
    const {result, exceptionDetails} = await send("Runtime.evaluate", {expression, returnByValue:true, awaitPromise:true});
    if (exceptionDetails) throw Error(result.description ?? exceptionDetails.text);
    return result.value;
  }

  try {
    const {targetInfos} = await send("Target.getTargets");
    const {targetId} = targetInfos.find(t => t.type === "page" && t.url === "about:blank");
    session = (await send("Target.attachToTarget", {targetId, flatten:true})).sessionId;
    await send("Page.enable");
    await send("Page.addScriptToEvaluateOnNewDocument", {source:"(" + instrument + ")()"});
    await send("Page.navigate", {url});
    return await run({send,evaluate});
  } finally {
    await send("Browser.close", {}, null).catch(() => chrome.kill());
  }
}

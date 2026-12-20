import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { readFileSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";

// Drive the real packaged HTML against the application started by the GUI EXE.
const [browser, profile] = process.argv.slice(2);
const url = readFileSync(0, "utf8").trim();
const child = spawn(browser, [
  "--headless=new", "--remote-debugging-port=0", "--disable-background-networking",
  "--no-proxy-server", "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1",
  "--no-first-run", `--user-data-dir=${profile}`, url,
], { stdio: "ignore", windowsHide: true });
let socket;

async function until(check, label) {
  const end = Date.now() + 20000;
  while (Date.now() < end) {
    try {
      if (await check()) return;
    } catch (error) {
      if (child.exitCode !== null) throw error;
    }
    await delay(120);
  }
  throw new Error(label);
}

try {
  let page;
  await until(async () => {
    const port = (await readFile(join(profile, "DevToolsActivePort"), "utf8")).split("\n")[0];
    const response = await fetch(`http://127.0.0.1:${port}/json/list`, {signal: AbortSignal.timeout(1000)});
    page = (await response.json()).find(target => target.type === "page" && target.url.startsWith(url.split("#")[0]));
    return page;
  }, "Chromium did not load the packaged page");
  socket = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((resolve, reject) => {
    socket.addEventListener("open", resolve, {once: true});
    socket.addEventListener("error", reject, {once: true});
  });
  let sequence = 0;
  const pending = new Map();
  socket.addEventListener("message", event => {
    const reply = JSON.parse(event.data);
    if (pending.has(reply.id)) {
      pending.get(reply.id)(reply);
      pending.delete(reply.id);
    }
  });
  async function evaluate(expression) {
    const id = ++sequence;
    return await new Promise((resolve, reject) => {
      const timeout = setTimeout(() => {
        pending.delete(id);
        reject(new Error("Renderer did not respond"));
      }, 3000);
      pending.set(id, reply => {
        clearTimeout(timeout);
        if (reply.error || reply.result.exceptionDetails) reject(new Error("Renderer action failed"));
        else resolve(reply.result.result.value);
      });
      socket.send(JSON.stringify({id, method: "Runtime.evaluate", params: {expression, returnByValue: true}}));
    });
  }
  await until(() => evaluate('document.querySelector("#items .row-name")?.textContent.includes("Recorder")'),
    "The packaged list did not render");
  await evaluate(`(() => {
    const search = document.querySelector("#search");
    search.value = "字幕校对";
    search.dispatchEvent(new Event("input", {bubbles: true}));
  })()`);
  await until(() => evaluate('document.querySelector("#items .row-purpose")?.textContent.includes("字幕校对")'),
    "Purpose search did not render its evidence");
  await evaluate(`[...document.querySelectorAll("#items button")].find(button => button.textContent === "详情").click()`);
  await until(() => evaluate('document.querySelector("dialog[open]")?.textContent.includes("字幕校对")'),
    "The project detail did not display the indexed purpose");
  assert.equal(await evaluate('document.querySelectorAll("#items .row-name").length'), 1);
  await evaluate('document.querySelector("#item-dialog [data-close]").click()');
  await evaluate(`[...document.querySelectorAll("#inspector button")]
    .find(button => button.textContent === "空间与清理预览").click()`);
  await until(() => evaluate('document.querySelector("#storage-content").textContent.includes("实际可释放空间")'),
    "The cleanup preview did not render");
  assert.match(await evaluate('document.querySelector("#storage-content").textContent'), /未知/);
  console.log(JSON.stringify({catalogRendered: true, purposeSearch: true, detailOpened: true, cleanupRendered: true,
    browserNetwork: "external DNS blocked"}));
} finally {
  socket?.close();
  if (child.exitCode === null && child.pid) {
    const cleanup = spawn("taskkill.exe", ["/PID", String(child.pid), "/T", "/F"], {stdio: "ignore", windowsHide: true});
    await new Promise(resolve => cleanup.once("exit", resolve));
  }
}

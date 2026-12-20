import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFile, mkdir, readFile, writeFile } from "node:fs/promises";
import { createServer } from "node:net";
import { resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";

const session = resolve(process.argv[2]);
const mode = process.argv[3] ?? "all";
const python = resolve(".venv/Scripts/python.exe");
const native = "prototype/desktop/window_probe.py";
const engine = resolve("build/d06/target/debug/lpm-desktop-prototype.exe");
const env = {...process.env, PYTHONPATH: resolve("."), PYTHONUTF8: "1", PYTHONDONTWRITEBYTECODE: "1",
  NO_PROXY: "localhost,127.0.0.1", TEMP: resolve("build/d06/temp"), TMP: resolve("build/d06/temp")};
const profile = resolve(session, "profile");
const fixtureEnv = {...env, USERPROFILE: profile, APPDATA: resolve(profile, "AppData/Roaming"),
  LOCALAPPDATA: resolve(profile, "AppData/Local"), XDG_CONFIG_HOME: resolve(profile, "xdg-config"),
  XDG_DATA_HOME: resolve(profile, "xdg-data"), LOCAL_PROJECT_MANAGER_DATA: session};
if (mode === "d10") {
  Object.assign(env, {TMP: resolve(session, "temporary"), TEMP: resolve(session, "temporary"), LPM_D10_PROBE: "1"});
  Object.assign(fixtureEnv, {TMP: env.TMP, TEMP: env.TEMP});
  await mkdir(env.TMP, {recursive: true});
}
const report = {new: [], old: [], lifecycle: {}};

function inspect(action, ...pids) {
  return JSON.parse(execFileSync(python, [native, action, ...pids.map(String)], {env, encoding: "utf8", windowsHide: true}));
}

async function until(check, label, timeout = 14000) {
  const deadline = performance.now() + timeout;
  let last;
  while (performance.now() < deadline) {
    try {
      const outcome = await check();
      if (outcome) return outcome;
    } catch (error) { last = error; }
    await delay(70);
  }
  throw new Error(`${label}: ${last ?? "timed out"}`);
}

async function freePort() {
  const probe = createServer();
  await new Promise((done) => probe.listen(0, "127.0.0.1", done));
  const port = probe.address().port;
  await new Promise((done) => probe.close(done));
  return port;
}

async function cdp(port, old) {
  const target = await until(async () => (await (await fetch(`http://127.0.0.1:${port}/json/list`,
    {signal: AbortSignal.timeout(700)})).json()).find((item) => item.type === "page" &&
      (old ? /^http:\/\/(127\.0\.0\.1|localhost):\d+\//.test(item.url) : item.url.includes("tauri.localhost"))),
  old ? "existing browser app page" : "WebView page");
  const socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((done, fail) => {
    socket.addEventListener("open", done, {once: true});
    socket.addEventListener("error", fail, {once: true});
  });
  let id = 0;
  const pending = new Map();
  socket.addEventListener("message", ({data}) => {
    const reply = JSON.parse(data);
    pending.get(reply.id)?.(reply);
    pending.delete(reply.id);
  });
  socket.addEventListener("close", () => {
    for (const complete of pending.values()) complete({error: {message: "WebView closed"}});
    pending.clear();
  });
  const send = (method, params = {}) => new Promise((done, fail) => {
    if (socket.readyState !== WebSocket.OPEN) return fail(new Error("WebView closed"));
    pending.set(++id, (reply) => reply.error ? fail(new Error(reply.error.message)) : done(reply.result));
    socket.send(JSON.stringify({id, method, params}));
  });
  const evaluate = async (expression) => {
    const result = await send("Runtime.evaluate", {expression, returnByValue: true, awaitPromise: true});
    if (result.exceptionDetails) throw new Error(result.exceptionDetails.exception?.description ?? "evaluation failed");
    return result.result.value;
  };
  return {send, evaluate, close: () => socket.close()};
}

async function start(old = false, probe = false, debug = true) {
  const port = debug ? await freePort() : null;
  const startTime = performance.now();
  const command = old ? [python, "prototype/desktop/old_window.py", session, String(port),
    mode === "d10" ? "catalog.sqlite3" : "old-catalog.sqlite3"] : [engine, session];
  const child = spawn(command[0], command.slice(1), {env: {...env, LPM_D06_PROBE: probe ? "1" : "0",
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `${debug ? `--remote-debugging-port=${port} ` : ""}--disable-background-networking --no-proxy-server --host-resolver-rules="MAP * ~NOTFOUND, EXCLUDE tauri.localhost, EXCLUDE ipc.localhost"`},
    stdio: ["ignore", "ignore", "inherit"]});
  const window = {child, port, startTime};
  activeWindows.add(window);
  if (debug) window.page = await cdp(port, old);
  return window;
}

async function close(window, protectedPids = new Set()) {
  const pid = window.child.pid;
  const before = inspect("tree", pid).filter((row) => !protectedPids.has(row.pid));
  const listeners = inspect("listeners", pid);
  if (before.some((row) => row.image === "lpm-desktop-prototype.exe")) {
    assert.ok(listeners.every((address) => address === `127.0.0.1:${window.port}`), `Unexpected listener: ${listeners}`);
  }
  const requestedAt = Date.now();
  const start = performance.now();
  inspect("close", pid);
  await until(() => window.child.exitCode !== null || window.child.signalCode !== null, "desktop exit");
  const rootExitMs = Math.round(performance.now() - start);
  window.page?.close();
  const pids = before.map((row) => row.pid);
  await until(() => inspect("tree", ...pids).length === 0, "exit of owned process tree");
  const treeExitMs = Math.round(performance.now() - start);
  if (window.port) {
    await until(async () => {
      try { await fetch(`http://127.0.0.1:${window.port}/json/list`, {signal: AbortSignal.timeout(400)}); return false; }
      catch { return true; }
    }, "CDP listener removal");
  }
  assert.deepEqual(inspect("listeners", ...pids), []);
  activeWindows.delete(window);
  return {rootExitMs, treeExitMs, listenerConfirmedMs: Math.round(performance.now() - start), listenersBefore: listeners,
    ...(mode === "d10" ? {requestedAt, listenersAfter: []} : {}),
    owned: [...new Set(before.map((row) => row.image))], processes: before.length};
}

async function screenshot(page, name) {
  const screen = await page.send("Page.captureScreenshot", {format: "png"});
  await writeFile(resolve(session, name), Buffer.from(screen.data, "base64"));
}

async function newReady(window) {
  const {evaluate} = window.page;
  await until(() => evaluate('document.body?.dataset.ready === "true"'), "prototype search ready");
  const readyMs = Math.round(performance.now() - window.startTime);
  return {readyMs, window: inspect("window", window.child.pid),
    workingMiB: Math.round(inspect("tree", window.child.pid).reduce((n, item) => n + item.working, 0) / 1048576)};
}

async function trace() {
  const data = await readFile(resolve(session, "task-trace.jsonl"), "utf8").catch(() => "");
  return data.trim().split("\n").filter(Boolean).map((row) => JSON.parse(row));
}

function fixtureCommand(action) {
  return execFileSync(python, ["prototype/desktop/d10_fixture.py", action, session],
    {env, encoding: "utf8", windowsHide: true, timeout: 30000});
}

async function d10() {
  const fixture = JSON.parse(await readFile(resolve(session, "fixture.json"), "utf8"));
  const initial = JSON.parse(fixtureCommand("snapshot"));
  const quoted = (value) => JSON.stringify(value);
  const workKeys = new Set();
  let denied = false;
  try {
    denied = true;
    fixtureCommand("deny");
    const run = (command) => JSON.parse(execFileSync(python, ["-m", "local_project_manager", command,
      String(fixture.id), "--json"], {env: fixtureEnv, encoding: "utf8", windowsHide: true, timeout: 20000}));
    const cleanup = run("cleanup");
    assert.deepEqual(run("space"), cleanup);
    assert.equal(cleanup.reclaimable_bytes, null);
    assert.equal(cleanup.categories.personal, 8);
    assert.equal(cleanup.categories.shared, 12);
    assert.equal(cleanup.hardlinks_with_unseen_names, 1);
    assert.equal(cleanup.hardlinks[0].observed, 2);
    assert.equal(cleanup.hardlinks[0].link_count, 3);
    assert.equal(cleanup.coverage.find((row) => row.path.endsWith("未读范围")).status, "unreadable");
    assert.equal(cleanup.user_data.length, 1);
    assert.deepEqual(cleanup.git.map(({branch, staged, worktree, untracked}) => [branch, staged, worktree, untracked]).sort(),
      [["lab", 0, 0, 1], ["main", 0, 1, 0], ["main", 1, 0, 0]]);
    report.cleanup = {bytes: cleanup.bytes, locationOnly: cleanup.location_only_bytes, categories: cleanup.categories,
      unreadable: cleanup.coverage_count, hardlinks: cleanup.hardlinks[0].link_count, git: cleanup.git.length,
      personalFolder: true, reclaimable: null, cliAliasesEqual: true};

    async function desktop(legacy) {
      const window = await start(legacy, true);
      const page = window.page;
      if (legacy) {
        await until(() => page.evaluate('Boolean(document.querySelector("#items .row-name"))'), "普通窗口就绪");
      } else {
        await newReady(window);
      }
      return window;
    }

    const reports = [];
    async function task(window, legacy, action) {
      const since = (await trace()).length;
      const page = window.page;
      if (legacy && action === "space") {
        await page.evaluate(`[...document.querySelectorAll("#items .row-name")].find(row=>row.textContent===${quoted(fixture.name)}).click()`);
        await page.evaluate('[...document.querySelectorAll("#inspector button")].find(button=>button.textContent==="空间与清理预览").click()');
      } else if (legacy) {
        await page.evaluate('document.querySelector("#open-scan").click(); document.querySelector("#scan-all").click()');
      } else {
        if (action === "space") {
          await page.evaluate(`[...document.querySelectorAll("#items button.result-item")].find(button=>button.textContent.includes(${quoted(fixture.name)})).click()`);
          await until(() => page.evaluate('!document.querySelector("#space").disabled'), "独立窗口统计可用");
        }
        await page.evaluate(`document.querySelector("#${action}").click()`);
      }
      return () => trace().then((rows) => rows.slice(since));
    }

    const preview = await desktop(true);
    await preview.page.evaluate(`window.d10CleanupRequests = [];
      const realFetch = window.fetch;
      window.fetch = async (url, options) => {
        const response = await realFetch(url, options);
        if (url === "/api/maintenance") {
          window.d10CleanupRequests.push({action: JSON.parse(options.body).action, status: response.status});
        }
        return response;
      };`);
    const first = await task(preview, true, "space");
    await until(async () => (await first()).some((row) => row.phase === "checkpoint"), "清理弹窗读取中");
    const closeStart = Date.now();
    await preview.page.evaluate('document.querySelector("#storage-dialog [data-close]").click()');
    await until(() => preview.page.evaluate('window.d10CleanupRequests.some(row => row.action==="cleanup-cancel")'),
      "清理弹窗发送取消");
    report.dialogCancelRequests = await preview.page.evaluate("window.d10CleanupRequests");
    assert.ok(report.dialogCancelRequests.some((row) => row.action === "cleanup-cancel" && row.status === 200));
    const canceled = await until(async () => (await first()).find((row) => row.phase === "canceled"), "清理弹窗取消");
    report.dialogCancel = {checkpointStopMs: Math.max(0, Math.round(canceled.time_ns / 1e6 - closeStart)),
      checkpoints: canceled.checkpoints};
    const second = await task(preview, true, "space");
    await until(() => preview.page.evaluate('document.querySelector("#storage-content").textContent.includes("实际可释放空间")'),
      "新任务显示完整报告");
    assert.match(await preview.page.evaluate('document.querySelector("#storage-content").textContent'), /工作树修改 1/);
    assert.match(await preview.page.evaluate('[...document.querySelectorAll("#storage-content details")].find(detail=>detail.querySelector("summary").textContent.includes("可能的个人数据")).textContent'), /目录名提示/);
    assert.ok((await second()).some((row) => row.phase === "returned"));
    await screenshot(preview.page, "d10-cleanup.png");
    await preview.page.evaluate('document.querySelector("#storage-dialog").close()');
    await until(() => preview.page.evaluate('[...document.querySelectorAll("#inspector button")].some(button=>button.textContent==="启动 独立任务夹具")'),
      "独立工作入口可用");
    await preview.page.evaluate('[...document.querySelectorAll("#inspector button")].find(button=>button.textContent==="启动 独立任务夹具").click()');
    const worker = await until(async () => JSON.parse(await readFile(resolve(session, "standalone-working.json"), "utf8")),
      "独立工作入口实际运行");
    const nativePreview = await desktop(false);
    await task(nativePreview, false, "space");
    await until(() => nativePreview.page.evaluate('document.querySelector("#task-status").dataset.phase === "ready"'),
      "独立窗口显示清理结果");
    assert.match(await nativePreview.page.evaluate('document.querySelector("#task-results").textContent'), /未读范围/);
    await screenshot(nativePreview.page, "d10-native-cleanup.png");
    for (const [index, [legacy, action]] of [[true, "scan"], [true, "space"], [false, "scan"], [false, "space"]].entries()) {
      const window = index === 0 ? preview : index === 2 ? nativePreview : await desktop(legacy);
      const events = await task(window, legacy, action);
      const first = await until(async () => (await events()).find((row) => row.phase === "checkpoint"), "窗口任务读取中");
      if (index === 0) {
        const processes = new Map(inspect("tree", window.child.pid).map((row) => [row.pid, row]));
        for (let pid = worker.pid; processes.has(pid) && pid !== first.pid; pid = processes.get(pid).parent) {
          workKeys.add(pid);
        }
      }
      const {requestedAt, ...closeStats} = await close(window, workKeys);
      const finished = (await events()).filter((row) => row.pid === first.pid);
      assert.ok(finished.some((row) => row.phase === "canceled"), JSON.stringify(finished));
      assert.ok(finished.every((row) => !["ready", "returned"].includes(row.phase)));
      await delay(120);
      assert.deepEqual((await events()).filter((row) => row.pid === first.pid), finished);
      assert.equal(independent.exitCode, null);
      assert.ok(inspect("tree", worker.pid).some((row) => row.pid === worker.pid));
      reports.push({window: legacy ? "default" : "tauri", action, ...closeStats,
        checkpointStopMs: Math.max(0, Math.round(finished.at(-1).time_ns / 1e6 - requestedAt)),
        checkpoints: finished.at(-1).checkpoints});
    }
    report.closedDuringTask = reports;
    report.standaloneWorkAlive = true;
    report.independentAlive = true;
  } finally {
    await writeFile(resolve(session, "stop-standalone"), "");
    if (denied) fixtureCommand("allow");
  }
  const after = JSON.parse(fixtureCommand("snapshot"));
  assert.deepEqual(after, initial);
  report.unchanged = {files: Object.keys(after).length - 1, catalog: true};
}

const sql = resolve(session, "catalog.sqlite3");
const digest = async () => createHash("sha256").update(await readFile(sql)).digest("hex");
const initialCatalog = await digest();
const independent = spawn(python, ["-c", "import time; time.sleep(180)"], {env, windowsHide: true, stdio: "ignore"});
const activeWindows = new Set();

try {
  if (mode === "d10") await d10();
  if (mode === "normal") {
    const ordinary = await start(false, false, false);
    report.lifecycle.windowWithoutDebugger = await until(() => inspect("window", ordinary.child.pid), "ordinary native window");
    await delay(300);
    assert.deepEqual(inspect("listeners", ordinary.child.pid), []);
    report.lifecycle.closeWithoutDebugger = await close(ordinary);
  }
  if (mode === "all" || mode === "new") {
    const first = await start();
    report.new.push(await newReady(first));
    const {send, evaluate} = first.page;
    await send("Network.enable");
    await send("Network.emulateNetworkConditions", {offline: true, latency: 0, downloadThroughput: 0, uploadThroughput: 0});
    await evaluate('document.querySelector("#query").value = "压字幕"; document.querySelector("#search").click()');
    await until(() => evaluate('document.querySelector("#search-result").textContent.startsWith("1 个主项")'), "offline search by purpose");
    await evaluate('document.querySelector("#items button").click()');
    await until(() => evaluate('document.querySelector("#details").textContent.includes("保留旧台账备注")'), "legacy catalog detail");
    report.lifecycle.offlineSearch = await evaluate("!navigator.onLine");
    assert.equal(report.lifecycle.offlineSearch, true);
    await screenshot(first.page, "native-window.png");
    report.lifecycle.splitWindow = inspect("split", first.child.pid);
    await send("Emulation.setDeviceMetricsOverride", {width: 540, height: 640, deviceScaleFactor: 1.5, mobile: false});
    report.lifecycle.scaled = await evaluate(`({width: innerWidth, density: devicePixelRatio,
      overflow: document.documentElement.scrollWidth > innerWidth,
      canSearch: !document.querySelector("#search").disabled})`);
    assert.deepEqual(report.lifecycle.scaled, {width: 540, density: 1.5, overflow: false, canSearch: true});
    await screenshot(first.page, "split-150-percent.png");
    await evaluate('document.querySelector("#scan").click()');
    await until(() => evaluate('document.querySelector("#task-status").dataset.phase === "ready"'), "completed read-only scan");
    report.lifecycle.preview = await evaluate('document.querySelector("#task-results li").textContent');
    await evaluate('document.querySelector("#space").click()');
    await until(() => evaluate('document.querySelector("#task-status").dataset.phase === "ready"'), "completed space preview");
    report.lifecycle.space = await evaluate('document.querySelector("#task-results li").textContent');
    assert.match(report.lifecycle.space, /字节/);
    report.new[0].close = await close(first);

    const scanning = await start(false, true);
    report.new.push(await newReady(scanning));
    const scanUI = scanning.page.evaluate;
    const scanWorkers = inspect("tree", scanning.child.pid).filter((row) => row.image.toLowerCase() === "python.exe").map((row) => row.pid);
    await scanUI('document.querySelector("#scan").click()');
    const scanTraceFor = async (task) => (await trace()).filter((line) => scanWorkers.includes(line.pid) && line.task === task);
    await until(async () => (await scanTraceFor(1)).some((line) => line.phase === "checkpoint"), "scan began reading");
    const cancelStart = performance.now();
    await scanUI('document.querySelector("#cancel").click()');
    await until(() => scanUI('document.querySelector("#task-status").dataset.phase === "canceled"'), "scan canceled");
    report.lifecycle.cancelMs = Math.round(performance.now() - cancelStart);
    await scanUI('document.querySelector("#scan").click()');
    await until(async () => (await scanTraceFor(2)).some((line) => line.phase === "checkpoint"), "second scan active");
    const scanClose = await close(scanning);
    const scanTrace = await scanTraceFor(2);
    assert.equal(scanTrace.some((line) => line.phase === "ready"), false);
    report.lifecycle.closeDuringScan = {...scanClose, checkpoints: scanTrace.at(-1).checkpoints};
    report.new[1].close = scanClose;

    const space = await start(false, true);
    report.new.push(await newReady(space));
    await space.page.evaluate('document.querySelector("#items button").click()');
    await until(() => space.page.evaluate('!document.querySelector("#space").disabled'), "space preview available");
    await space.page.evaluate('document.querySelector("#space").click()');
    const workerIds = inspect("tree", space.child.pid).filter((row) => row.image.toLowerCase() === "python.exe").map((row) => row.pid);
    await until(async () => (await trace()).some((line) => workerIds.includes(line.pid) && line.phase === "checkpoint"), "space reading");
    const spaceClose = await close(space);
    const spaceTrace = (await trace()).filter((line) => workerIds.includes(line.pid));
    assert.equal(spaceTrace.some((line) => line.phase === "ready"), false);
    await delay(250);
    assert.deepEqual((await trace()).filter((line) => workerIds.includes(line.pid)), spaceTrace);
    report.lifecycle.closeDuringSpace = {...spaceClose, checkpoints: spaceTrace.at(-1).checkpoints};
    report.new[2].close = spaceClose;
    assert.ok(report.new.every(({close: sample}) => !sample.owned.some((name) => /^(msedge|chrome)\.exe$/i.test(name))));
    assert.equal(independent.exitCode, null);
    assert.equal(independent.signalCode, null);
    report.lifecycle.independentAlive = true;
    assert.equal(await digest(), initialCatalog);
    report.lifecycle.catalogIdentical = true;
  }
  if (mode === "all" || mode === "old") {
    await copyFile(sql, resolve(session, "old-catalog.sqlite3"));
    for (let repeat = 0; repeat < 3; repeat++) {
      const old = await start(true);
      try {
        await until(() => old.page.evaluate('Boolean(document.querySelector("#items tr"))'), "old window search ready");
      } catch (error) {
        report.oldFailure = await old.page.evaluate(`(async () => {
          let response;
          try {
            const check = await fetch("/api/state", {headers: {"X-LPM-Token": location.hash.slice(1)}});
            response = {status: check.status, items: (await check.json()).items?.length};
          } catch (failure) { response = String(failure); }
          return {title: document.title, origin: location.origin, excerpt: document.body?.innerText.slice(0, 400), response};
        })()`);
        await screenshot(old.page, "old-window-failed.png");
        throw error;
      }
      const readyMs = Math.round(performance.now() - old.startTime);
      const memory = inspect("tree", old.child.pid).reduce((sum, row) => sum + row.working, 0);
      if (repeat === 0) await screenshot(old.page, "old-window.png");
      report.old.push({readyMs, workingMiB: Math.round(memory / 1048576), close: await close(old)});
    }
  }
} finally {
  for (const window of activeWindows) {
    try { inspect("close", window.child.pid); } catch { window.child.kill(); }
    window.page?.close();
  }
  independent.kill();
  await writeFile(resolve(session, `report-${mode}.json`), JSON.stringify(report, null, 2));
  console.log(JSON.stringify(report, null, 2));
}

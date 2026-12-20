import assert from "node:assert/strict";
import {execFileSync, spawn} from "node:child_process";
import {access, readFile, writeFile} from "node:fs/promises";
import {createServer} from "node:net";
import {resolve} from "node:path";
import {setTimeout as delay} from "node:timers/promises";

const fixture = resolve(process.argv[2]);
const native = process.argv[3] === "native";
const expected = JSON.parse(await readFile(resolve(fixture, "fixture.json"), "utf8"));
const python = resolve(".venv/Scripts/python.exe");
const env = {...process.env, PYTHONPATH: resolve("."), PYTHONUTF8: "1", PYTHONDONTWRITEBYTECODE: "1",
  NO_PROXY: "127.0.0.1,localhost", LOCAL_PROJECT_MANAGER_DATA: fixture, TMP: fixture, TEMP: fixture};
const free = createServer().listen(0, "127.0.0.1");
await new Promise((done) => free.once("listening", done));
const port = free.address().port;
await new Promise((done) => free.close(done));

async function wait(check, title, timeout = 16000) {
  const end = performance.now() + timeout;
  let error;
  while (performance.now() < end) {
    try {
      const value = await check();
      if (value) return value;
    } catch (caught) { error = caught; }
    await delay(100);
  }
  throw new Error(`${title} ${error?.message ?? ""}`);
}

function command(program, args, extra = {}) {
  return execFileSync(program, args, {env: {...env, ...extra}, encoding: "utf8", windowsHide: true, timeout: 8000});
}

function window(action) {
  return JSON.parse(command(python, ["prototype/desktop/window_probe.py", action, String(shell.pid)]));
}

function explorer(path) {
  const script = `$shell = New-Object -ComObject Shell.Application
    @($shell.Windows() | ForEach-Object {
      if ($_.Document.Folder.Self.Path -eq $env:LPM_TEST_OPEN_PATH) { [int64]$_.HWND }
    }) | ConvertTo-Json -Compress`;
  return command("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command", script], {LPM_TEST_OPEN_PATH: path}).trim();
}

const fixtureQuery = "我之前用来分离人声和伴奏的软件";
const report = {};
const shell = native
  ? spawn(resolve("build/d06/target/debug/lpm-desktop-prototype.exe"), [fixture], {env: {...env,
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`}})
  : spawn(python, ["prototype/desktop/old_window.py", fixture, String(port), "catalog.sqlite3"], {env});
shell.stderr.on("data", (value) => process.stderr.write(value));
let websocket;
try {
  const target = await wait(async () => (await (await fetch(`http://127.0.0.1:${port}/json/list`,
    {signal: AbortSignal.timeout(700)})).json()).find((item) => item.type === "page" &&
      (native ? item.url.includes("tauri.localhost") : item.url.startsWith("http://127.0.0.1:"))), "真实窗口启动");
  websocket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((done, fail) => {
    websocket.addEventListener("open", done, {once: true});
    websocket.addEventListener("error", fail, {once: true});
  });
  let id = 0;
  const requests = new Map();
  websocket.addEventListener("message", ({data}) => {
    const reply = JSON.parse(data);
    requests.get(reply.id)?.(reply);
    requests.delete(reply.id);
  });
  const send = (method, params = {}) => new Promise((done, fail) => {
    requests.set(++id, (reply) => reply.error ? fail(new Error(reply.error.message)) : done(reply.result));
    websocket.send(JSON.stringify({id, method, params}));
  });
  const get = async (expression) => {
    const response = await send("Runtime.evaluate", {expression, returnByValue: true, awaitPromise: true});
    if (response.exceptionDetails) throw new Error(response.exceptionDetails.exception?.description ?? "JS failed");
    return response.result.value;
  };
  const click = async (scope, name) => {
    assert.equal(await get(`(() => {
      const button = [...document.querySelectorAll(${JSON.stringify(scope + " button")})]
        .find(button => button.textContent.trim() === ${JSON.stringify(name)} && !button.disabled);
      button?.click();
      return Boolean(button);
    })()`), true, `可用按钮 ${name}`);
  };
  const screenshot = async (filename) => writeFile(resolve(fixture, filename), Buffer.from(
    (await send("Page.captureScreenshot", {format: "png"})).data, "base64"));
  const matches = (text) => JSON.parse(command(python, ["-m", "local_project_manager", "list", text, "--library", "--json"]));
  report.windowVisible = Boolean((await wait(() => window("rect"), "Windows 可见窗口")).hwnd);

  if (native) {
    await wait(() => get('document.body.dataset.ready === "true"'), "Tauri 就绪");
    await send("Network.emulateNetworkConditions", {offline: true, latency: 0, downloadThroughput: 0, uploadThroughput: 0});
    await wait(() => get("navigator.onLine === false"), "WebView2 模拟离线");
    await get(`document.querySelector("#query").value=${JSON.stringify(fixtureQuery)}; document.querySelector("#search").click()`);
    await wait(() => get('document.querySelector("#items").textContent.includes("source separation")'), "离线用途查询");
    await get('document.querySelector("#items button.result-item").click()');
    await wait(() => get('document.querySelector("#details").textContent.includes("本机说明 · README.md")'), "Tauri 来源");
    report.offline = "WebView2 offline";
    report.id = matches(fixtureQuery).rows[0].id;
    await screenshot("d09-native.png");
  } else {
    const probe = await (await fetch(`http://127.0.0.1:${port}/json/new?https://example.com`, {method: "PUT"})).json();
    const probeSocket = new WebSocket(probe.webSocketDebuggerUrl);
    const loadError = await new Promise((done, fail) => {
      const timeout = setTimeout(() => fail(new Error("外部网络阻断检查超时")), 8000);
      probeSocket.addEventListener("open", () => probeSocket.send(JSON.stringify(
        {id: 1, method: "Page.navigate", params: {url: "https://example.com/"}})));
      probeSocket.addEventListener("message", ({data}) => {
        const reply = JSON.parse(data);
        if (reply.id !== 1) return;
        clearTimeout(timeout);
        done(reply.result?.errorText);
      });
    }).finally(async () => {
      probeSocket.close();
      await fetch(`http://127.0.0.1:${port}/json/close/${probe.id}`);
    });
    assert.equal(loadError, "net::ERR_NAME_NOT_RESOLVED");
    report.offline = loadError;

    await wait(() => get('document.querySelector("#items").textContent.includes("Orchid")'), "旧库加载");
    await get('document.querySelector("#index-purpose").click()');
    await wait(() => get('document.querySelector("#toast").textContent.includes("已更新 1 项用途说明")'), "用途索引完成");
    const search = async (query) => get(`(() => {
      const input=document.querySelector("#search"); input.value=${JSON.stringify(query)};
      input.dispatchEvent(new Event("input"));
    })()`);
    await search(fixtureQuery);
    await wait(() => get('document.querySelector("#items tr").textContent.includes("source separation")'), "命中说明片段");
    const [row] = matches(fixtureQuery).rows;
    assert.equal(row.id, expected.id);
    assert.equal(row.purpose_hits[0].kind, "local");
    const legacy = JSON.parse(command(python, ["-m", "local_project_manager", "list", fixtureQuery, "--grouped", "--json"]));
    assert.deepEqual(legacy.map((item) => item.id), [row.id]);
    report.search = {id: row.id, count: 1, source: row.purpose_hits[0].label, snippet: row.purpose_hits[0].text};
    await click("#items", "Orchid");
    await wait(() => get('document.querySelector("#inspector").textContent.includes("设为首选")'), "安装位置与入口");
    await click("#inspector", "查看说明");
    await wait(() => get('document.querySelector("#full-item").textContent.includes("本机说明 · README.md")'), "本机说明来源");
    assert.equal(await get('document.querySelector("#full-item details").open'), true);
    assert.match(await get('document.querySelector("#full-item details").textContent'), /source separation/);
    await screenshot("d09-purpose.png");
    await click("#full-item", "读取首选位置的说明");
    await wait(() => get('document.querySelector("#text-dialog").open'), "读取本机说明窗口");
    assert.match(await get('document.querySelector("#text-content").textContent'), /README\.md/);
    await get('document.querySelector("#text-dialog").close()');
    await get('document.querySelector("[aria-label=确认用途]").value="访谈恢复工作流"');
    await click("#full-item", "保存用途确认");
    await wait(() => get('document.querySelector("#full-item").textContent.includes("用户已确认用途")'), "用途确认");
    assert.equal(matches("访谈恢复工作流").rows[0].purpose_hits[0].kind, "confirmed");
    assert.equal(matches("素材").rows[0].purpose_hits[0].kind, "note");
    await click("#full-item", "撤回用途确认");
    await wait(() => get('document.querySelector("#full-item").textContent.includes("有本机用途说明")'), "撤回确认");
    assert.equal(matches("访谈恢复工作流").rowCount, 0);
    await click("#item-dialog", "返回列表");

    await click("#inspector", "设为首选");
    const newFolder = (await wait(() => {
      const place = matches(fixtureQuery).rows[0].path;
      return place !== row.path && place;
    }, "首选位置切换"));
    await wait(() => get(`document.querySelector("#inspector").textContent.includes(${JSON.stringify(newFolder)})`), "首选位置反馈");
    assert.equal(explorer(newFolder), "");
    await click("#inspector", "打开目录");
    await wait(() => explorer(newFolder), "Explorer 打开样本首选位置");
    for (const filename of ["default.json", "fixed.json", "legacy.json"]) {
      await assert.rejects(access(resolve(fixture, filename)), {code: "ENOENT"});
    }
    report.browsing = {openedPreferredFolder: true, launchedProgram: false, confirmationAndWithdrawal: true};
    await screenshot("d09-entries.png");

    assert.notEqual(newFolder, expected.fixed);
    for (const [name, filename, cwd] of [["启动 默认目录验证", "default.json", newFolder],
      ["启动 固定目录验证", "fixed.json", expected.fixed]]) {
      await click("#inspector", name);
      const result = await wait(async () => JSON.parse(await readFile(resolve(fixture, filename), "utf8")), name);
      assert.deepEqual(result, {cwd, args: expected.args});
    }
    command(python, ["-m", "local_project_manager", "run", String(expected.id), "--wait"]);
    const legacyRun = JSON.parse(await readFile(resolve(fixture, "legacy.json"), "utf8"));
    assert.deepEqual(legacyRun, {cwd: row.path, args: expected.args});
    await search("未注明用途");
    await wait(() => get('document.querySelector("#items").textContent.includes("未注明用途")'), "找到未知用途记录");
    await click("#items", "未注明用途");
    await wait(() => get('document.querySelector("#inspector [data-purpose-status]")?.textContent === "用途未知"'), "显示用途未知");
    report.entries = {sameId: true, defaultDirectory: true, explicitDirectory: true, legacyCli: true, args: expected.args};
    report.unknown = true;
  }
} finally {
  try { window("close"); } catch { shell.kill(); }
  websocket?.close();
  await writeFile(resolve(fixture, native ? "d09-native.json" : "d09-window.json"), JSON.stringify(report, null, 2));
  console.log(JSON.stringify(report, null, 2));
}

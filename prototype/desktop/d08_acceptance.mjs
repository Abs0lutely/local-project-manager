import assert from "node:assert/strict";
import {execFileSync, spawn} from "node:child_process";
import {readFile, writeFile} from "node:fs/promises";
import {createServer} from "node:net";
import {resolve} from "node:path";
import {setTimeout as delay} from "node:timers/promises";

const fixture = resolve(process.argv[2]);
const python = resolve(".venv/Scripts/python.exe");
const env = {...process.env, PYTHONPATH: resolve("."), PYTHONUTF8: "1", PYTHONDONTWRITEBYTECODE: "1",
  NO_PROXY: "127.0.0.1,localhost", LOCAL_PROJECT_MANAGER_DATA: fixture};
const native = process.argv[3] === "native";
const free = createServer().listen(0, "127.0.0.1");
await new Promise((done) => free.once("listening", done));
const port = free.address().port;
await new Promise((done) => free.close(done));
const shell = native
  ? spawn(resolve("build/d06/target/debug/lpm-desktop-prototype.exe"), [fixture], {env: {...env,
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`}})
  : spawn(python, ["prototype/desktop/old_window.py", fixture, String(port), "catalog.sqlite3"], {env});
shell.stderr.on("data", (value) => process.stderr.write(value));

async function wait(check, title, timeout = 25000) {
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

function cli(...args) {
  return JSON.parse(execFileSync(python, ["-m", "local_project_manager", "list", ...args, "--json"],
    {env, encoding: "utf8", windowsHide: true}));
}

function window(action) {
  return JSON.parse(execFileSync(python, ["prototype/desktop/window_probe.py", action, String(shell.pid)],
    {env, encoding: "utf8", windowsHide: true}));
}

const report = {};
let websocket;
try {
  const target = await wait(async () => (await (await fetch(`http://127.0.0.1:${port}/json/list`,
    {signal: AbortSignal.timeout(700)})).json()).find((item) => item.type === "page"
      && (native ? item.url.includes("tauri.localhost") : item.url.startsWith("http://127.0.0.1:"))), "启动真实窗口");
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
  const click = (selector) => get(`document.querySelector(${JSON.stringify(selector)}).click()`);
  const screenshot = async (filename) => writeFile(resolve(fixture, filename), Buffer.from(
    (await send("Page.captureScreenshot", {format: "png"})).data, "base64"));
  const complete = cli("--library");
  assert.deepEqual(complete.totals, {main: 70, children: 4, groupedRows: 74, records: 75});
  if (native) {
    await wait(() => get('document.body.dataset.ready === "true"'), "Tauri 项目库就绪");
    const search = cli("导出字幕校对", "--library");
    await get('document.querySelector("#query").value="导出字幕校对"; document.querySelector("#search").click()');
    await wait(() => get('document.querySelector("#search-result").textContent === "1 个主项 · 1 个子项目"'), "Tauri 子项搜索");
    const keys = await get('[...document.querySelectorAll("#items li")].map(row=>row.dataset.key)');
    assert.deepEqual(keys, search.rows.map((row) => row.key));
    await click("#items li:last-child button.result-item");
    await wait(() => get('document.querySelector("#detail-title").textContent === "Caption"'), "Tauri 详情");
    await screenshot("d08-tauri.png");
    report.native = {counts: search.counts, contextAndChild: keys.length, window: window("window")};
  } else {
    const rows = () => get('[...document.querySelectorAll("#items tr")].map(row=>row.dataset.id)');
    const browserQuery = (text) => get(`(() => {const input=document.querySelector("#search");
      input.value=${JSON.stringify(text)};input.dispatchEvent(new Event("input"));})()`);
    const equalRows = (expected) => wait(async () => JSON.stringify(await rows()) === JSON.stringify(expected.map((row) => row.key)),
      "真实窗口和 CLI 当前页内容一致");
    await equalRows(complete.rows);
    const firstKeys = await rows();
    await click("#next");
    await equalRows(cli("--library", "--page", "2").rows);
    assert.deepEqual([...firstKeys, ...await rows()], complete.mainKeys);
    await click("#previous");
    await equalRows(complete.rows);
    report.totals = complete.totals;
    const original = JSON.parse(await readFile(resolve(fixture, "original.json"), "utf8"));
    const editor = cli("Editor", "--library");
    const shelf = cli("R06", "--library");
    assert.equal(editor.rows.find((row) => row.name === "Editor").id, original.Editor);
    assert.equal(shelf.counts.main, 4);
    assert.ok(!cli("--grouped").some((row) => row.id === original["2to3"]));
    await browserQuery("R06");
    await equalRows(shelf.rows);
    await browserQuery("Editor");
    await equalRows(editor.rows);
    await click("#items .row-detail");
    await wait(() => get('document.querySelector("#full-item").textContent.includes("ffmpeg")'), "R13 的随附编号仍可追溯");
    assert.ok((await get('document.querySelector("#full-item").textContent')).includes(`#${original.ffmpeg} ffmpeg`));
    await click("#item-dialog [data-close]");
    report.cases = {r06: shelf.counts, r13: editor.counts, r13Original: original};

    const filtered = cli("导出字幕校对", "--kind", "project", "--location", fixture.slice(0, 2), "--library");
    await click('#categories [data-view="project"]');
    await click("#locations button");
    await browserQuery("导出字幕校对");
    await equalRows(filtered.rows);
    assert.deepEqual(filtered.rows.map((row) => row.context), [true, false]);
    assert.equal(filtered.counts.main, 1);
    assert.equal(await get('document.querySelector("#list-location").textContent'), fixture.slice(0, 3));
    assert.match(await get('document.querySelector("#list-count").textContent'), /1 个主项（全部 70） · 1 个子项目 · 2 行/);
    report.childHit = filtered.counts;

    report.split = window("split");
    await send("Emulation.setDeviceMetricsOverride", {width: 420, height: 690, deviceScaleFactor: 1.5, mobile: false});
    assert.ok(await get("document.documentElement.scrollWidth <= innerWidth"));
    const sticky = () => get('document.querySelector("#items td:first-child").getBoundingClientRect().left');
    const left = await sticky();
    await get('document.querySelector("#inventory-scroll").scrollLeft=470');
    const scroll = await get('document.querySelector("#inventory-scroll").scrollLeft');
    assert.ok(scroll > 0);
    assert.ok(Math.abs(left - await sticky()) < 2);
    await click("#items tr:last-child .row-detail");
    await wait(() => get('document.querySelector("#full-item").textContent.includes("原编号")'), "完整详情显示原编号");
    await screenshot("d08-details.png");
    await click("#item-dialog [data-close]");
    assert.equal(await get('document.querySelector("#inventory-scroll").scrollLeft'), scroll);
    assert.equal(await get('document.querySelector("#search").value'), "导出字幕校对");
    await screenshot("d08-narrow-library.png");
    await send("Emulation.clearDeviceMetricsOverride");

    await click('#views [data-view="all"]');
    await browserQuery("分页夹具");
    const first = cli("分页夹具", "--library");
    const second = cli("分页夹具", "--library", "--page", "2");
    await equalRows(first.rows);
    await click("#next");
    await equalRows(second.rows);
    report.libraryPages = [first.rows.length, second.rows.length];
    await browserQuery("");
    await equalRows(complete.rows);
    const pack = complete.rows.find((row) => row.name === "Suite");
    const count = await get('document.querySelector("#list-count").textContent');
    await get(`[...document.querySelectorAll("#items tr")].find(row=>row.dataset.id===${JSON.stringify(pack.key)}).querySelector("[aria-expanded]").click()`);
    await wait(() => get(`[...document.querySelectorAll("#items tr")].some(row=>row.dataset.id===${JSON.stringify(filtered.rows[1].key)})`), "展开套件");
    assert.equal((await get('document.querySelector("#list-count").textContent')).split(" · ")[0], count.split(" · ")[0]);
    const chosen = filtered.rows[1].key;
    await get(`[...document.querySelectorAll("#items tr")].find(row=>row.dataset.id===${JSON.stringify(chosen)}).querySelector(".row-name").click()`);
    await wait(() => get('[...document.querySelectorAll("#inspector button")].some(b=>b.textContent==="置顶子项目")'), "置顶入口");
    await get('[...document.querySelectorAll("#inspector button")].find(b=>b.textContent==="置顶子项目").click()');
    await wait(() => get('[...document.querySelectorAll("#inspector button")].some(b=>b.textContent==="取消置顶子项目")'), "置顶已写入");
    assert.equal(cli("--library").totals.main, 70);
    await screenshot("d08-library.png");

    await click("#open-scan");
    await click("#scan-all");
    await wait(() => get('document.querySelector("#review-dialog").open && document.querySelector("#review-page").textContent.includes("65 条匹配")'), "候选分页");
    await get('document.querySelector("#review-excluded").open=true');
    await get('document.querySelector("#exclusion-query").value="ExcludedFixture 104"; document.querySelector("#exclusion-form").requestSubmit()');
    await wait(() => get('document.querySelector("#review-excluded pre").textContent.includes("ExcludedFixture 104")'), "真实窗口检索完整排除线索");
    await get('document.querySelector("#review-excluded").open=false');
    await click("#reset-review");
    assert.match(await get('document.querySelector("#save-review").textContent'), /25，其他页 0/);
    await get('[...document.querySelectorAll("#candidates input:checked")].forEach((box,i)=>{if(i>0) box.click()})');
    const a = await get('document.querySelector("#candidates input:checked").closest("tr").cells[1].textContent');
    await click("#review-next");
    await click("#candidates input");
    const b = await get('document.querySelector("#candidates input:checked").closest("tr").cells[1].textContent');
    await get('const filter=document.querySelector("#review-query"); filter.value="Batch 64"; filter.dispatchEvent(new Event("input"))');
    assert.match(await get('document.querySelector("#save-review").textContent'), /2，其他页 2/);
    await click("#pause-review");
    await click("#discoveries");
    assert.match(await get('document.querySelector("#save-review").textContent'), /2，其他页 2/);
    await screenshot("d08-review-scope.png");
    await click("#save-review");
    await wait(() => get('document.querySelector("#review-summary").textContent.includes("63 条待审阅候选")'), "未选候选留在草稿");
    const registered = cli("Batch", "--grouped").map((item) => item.name).sort();
    assert.deepEqual(registered, [a, b].sort());
    report.batch = {selected: [a, b], registered, pending: 63};
    await click("#discard-review");
  }
} finally {
  try { window("close"); } catch { shell.kill(); }
  websocket?.close();
  await writeFile(resolve(fixture, native ? "d08-native.json" : "d08-window.json"), JSON.stringify(report, null, 2));
  console.log(JSON.stringify(report, null, 2));
}

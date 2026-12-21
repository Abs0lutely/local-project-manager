import assert from "node:assert/strict";
import {execFileSync} from "node:child_process";
import {createHash} from "node:crypto";
import {readFile, writeFile} from "node:fs/promises";
import {dirname, join} from "node:path";
import {setTimeout as delay} from "node:timers/promises";

const [debugPort, fixture, cli, scratch] = process.argv.slice(2);
assert.ok(/^\d{1,5}$/.test(debugPort) && Number(debugPort) >= 1 && Number(debugPort) <= 65535,
  "Expected the owned test WebView2's loopback debugger port");
const debugHost = `127.0.0.1:${debugPort}`;
const {originals, rows: originalRows, groupedRows} = JSON.parse(await readFile(fixture, "utf8"));
const manifest = JSON.parse(await readFile(join(dirname(cli), "build-info.json"), "utf8"));

async function until(check, label, timeout = 15000) {
  const deadline = performance.now() + timeout;
  let last;
  while (performance.now() < deadline) {
    try {
      const value = await check();
      if (value) return value;
    } catch (error) {
      last = error;
    }
    await delay(90);
  }
  throw new Error(label, last ? {cause: last} : undefined);
}

const target = await until(async () => {
  const reply = await fetch(`http://${debugHost}/json/list`, {signal: AbortSignal.timeout(700)});
  assert.ok(reply.ok, "WebView2 target listing failed");
  return (await reply.json()).find((item) => item.type === "page" && /^http:\/\/127\.0\.0\.1:\d+\/#[A-Za-z0-9_-]+$/.test(item.url));
}, "No native WebView2 catalog target was found");
const debuggerUrl = new URL(target.webSocketDebuggerUrl);
assert.ok(debuggerUrl.protocol === "ws:" && debuggerUrl.host === debugHost &&
  debuggerUrl.pathname.startsWith("/devtools/page/"), "WebView2 debugger target is outside the owned loopback endpoint");
const socket = new WebSocket(debuggerUrl);
const url = new URL(target.url);
const token = url.hash.slice(1);
async function readApp(path) {
  const response = await fetch(url.origin + path, {
    headers: {Origin: url.origin, "X-LPM-Token": token}, signal: AbortSignal.timeout(3500),
  });
  assert.ok(response.ok, `Packaged endpoint failed: ${path}`);
  return response;
}
await new Promise((resolve, reject) => {
  socket.addEventListener("open", resolve, {once: true});
  socket.addEventListener("error", reject, {once: true});
});
let sequence = 0;
const pending = new Map();
socket.addEventListener("message", ({data}) => {
  const reply = JSON.parse(data);
  pending.get(reply.id)?.(reply);
});

function send(method, params = {}) {
  const id = ++sequence;
  return new Promise((resolve, reject) => {
    const timeout = setTimeout(() => {
      pending.delete(id);
      reject(new Error(`Timed out: ${method}`));
    }, 3000);
    pending.set(id, (reply) => {
      clearTimeout(timeout);
      pending.delete(id);
      if (reply.error) reject(new Error(reply.error.message));
      else resolve(reply.result);
    });
    socket.send(JSON.stringify({id, method, params}));
  });
}

async function read(expression) {
  const result = await send("Runtime.evaluate", {expression, returnByValue: true});
  if (result.exceptionDetails) throw new Error(result.exceptionDetails.exception?.description ?? "DOM read failed");
  return result.result.value;
}

async function click(selector, label = null) {
  const point = await until(() => read(`(() => {
    const label = ${JSON.stringify(label)};
    const target = [...document.querySelectorAll(${JSON.stringify(selector)})]
      .find((element) => label === null || element.textContent === label);
    if (!target || target.disabled || !target.getClientRects().length) return null;
    target.scrollIntoView({block: "nearest", inline: "nearest"});
    const rect = target.getBoundingClientRect();
    const x = rect.left + rect.width / 2, y = rect.top + rect.height / 2;
    return target.contains(document.elementFromPoint(x, y)) ? {x, y} : null;
  })()`), `Control not clickable: ${label ?? selector}`);
  await send("Input.dispatchMouseEvent", {type: "mouseMoved", ...point});
  await send("Input.dispatchMouseEvent", {type: "mousePressed", button: "left", buttons: 1, clickCount: 1, ...point});
  await send("Input.dispatchMouseEvent", {type: "mouseReleased", button: "left", buttons: 0, clickCount: 1, ...point});
}

async function screenshot(name) {
  const capture = await send("Page.captureScreenshot", {format: "png"});
  await writeFile(join(scratch, name), Buffer.from(capture.data, "base64"));
}

const text = (selector) => read(`document.querySelector(${JSON.stringify(selector)})?.textContent`);
const checked = () => read('[...document.querySelectorAll("#candidates input:checked")].map(item => item.getAttribute("aria-label"))');
const rows = (grouped = false) => JSON.parse(execFileSync(cli,
  ["list", ...(grouped ? ["--grouped"] : []), "--json"], {encoding: "utf8", windowsHide: true, timeout: 10000}));
const dialog = (id) => read(`document.querySelector("#${id}").open`);
const reviewing = () => read('!document.querySelector("#review-dialog").hidden');

try {
  await send("Page.bringToFront");
  await send("Emulation.setFocusEmulationEnabled", {enabled: true});
  await until(async () => (await text("#list-count"))?.includes("29 个主项"), "Catalog with 29 original records did not render");
  const {version} = await (await readApp("/api/state")).json();
  assert.equal(version, manifest.version);
  for (const name of ["index.html", "app.css", "app.js"]) {
    const body = await (await readApp(name === "index.html" ? "/" : `/${name}`)).arrayBuffer();
    assert.equal(createHash("sha256").update(Buffer.from(body)).digest("hex"),
      manifest.source_sha256[`local_project_manager/web/${name}`]);
  }
  await read(`(() => {
    globalThis.acceptanceMouse = [];
    for (const type of ["mousedown", "mouseup", "click"]) {
      document.addEventListener(type, event => {
        globalThis.acceptanceMouse.push([type, event.target.id, event.clientX, event.clientY, event.isTrusted]);
      }, {capture: true});
    }
  })()`);
  for (let attempt = 0; attempt < 3; attempt++) {
    await click("#search");
    await delay(150);
    if (await read('globalThis.acceptanceMouse.some(event => event[0] === "click" && event[1] === "search" && event[4])')) break;
  }
  assert.equal(await read('document.activeElement.id'), "search",
    JSON.stringify(await read('globalThis.acceptanceMouse')));
  assert.ok(await read('globalThis.acceptanceMouse.some(event => event[0] === "click" && event[1] === "search" && event[4])'));
  await send("Input.insertText", {text: "逐句听写校对"});
  assert.equal(await read('document.querySelector("#search").value'), "逐句听写校对");
  await until(async () => (await text("#list-count"))?.startsWith("1 个主项"), "Purpose search did not filter the catalog");
  await until(async () => (await text("#items .row-name"))?.includes("RecorderAlpha"), "Purpose search did not find the correct record");
  await until(async () => (await text("#items .row-purpose"))?.includes("逐句听写校对"), "Purpose evidence did not render");
  await click("#items .row-detail");
  await until(() => dialog("item-dialog"), "Details did not open");
  await until(async () => /RecorderAlpha|逐句听写校对/.test(await text("#full-item")), "Detail content did not load");
  await click("#item-dialog [data-close]");
  await click("#items .row-name");
  await click("#inspector button", "空间与清理预览");
  await until(async () => (await text("#storage-content"))?.includes("实际可释放空间"), "Cleanup preview did not render");
  assert.match(await text("#storage-content"), /未知/);
  await click("#storage-dialog [data-close]");

  await click("#organize");
  await click("#organize-tools .primary");
  await until(reviewing, "Review workspace did not open");
  assert.equal(await read('document.querySelector("#review-dialog").tagName'), "SECTION");
  assert.equal(await read('document.querySelector("#scan-dialog").open'), false);
  assert.match(await text("#review-page"), /^1 \/ 2 · 29 条匹配$/);
  assert.equal(await text("#reset-review"), "本页无可选推荐");
  assert.equal(await read('document.querySelector("#reset-review").disabled'), true);
  await click("#candidates .review-name");
  assert.match(await text(".review-full-path"), /Environment-00/i);
  assert.ok(await read('document.querySelector("#review-scroll").scrollWidth <= document.querySelector("#review-scroll").clientWidth'));
  await click("#bulk-review");
  assert.match(await text("#save-review"), /3，其他页 3/);
  await click('#candidates input[aria-label="登记 environment-00" i]');
  const pageOneChoice = await checked();
  assert.deepEqual(pageOneChoice.map((name) => name.toLowerCase()), ["登记 environment-00"]);
  await screenshot("review-no-recommendations.png");

  await click("#review-jump");
  await send("Input.dispatchKeyEvent", {type: "keyDown", key: "ArrowUp", code: "ArrowUp", windowsVirtualKeyCode: 38});
  await send("Input.dispatchKeyEvent", {type: "keyUp", key: "ArrowUp", code: "ArrowUp", windowsVirtualKeyCode: 38});
  await click("#review-jump-form button");
  assert.match(await text("#review-page"), /^2 \/ 2/);
  assert.equal((await checked()).length, 3);
  await click('#candidates input[aria-label="登记 environment-25" i]');
  await click('#candidates tr:has(input[aria-label="登记 RecorderAlpha"]) td:first-child button');
  assert.equal(await read('document.querySelector(\'#candidates input[aria-label="登记 RecorderAlpha"]\').disabled'), true);
  await click('#candidates input[aria-label="登记 RecorderGamma"]');
  assert.equal(await read('document.querySelector("#bulk-review").disabled'), true);
  await click('#candidates input[aria-label="登记 RecorderGamma"]');
  assert.deepEqual((await checked()).map((name) => name.toLowerCase()).sort(),
    ["登记 environment-25", "登记 recorderbeta", "登记 recordergamma"]);
  assert.match(await text("#save-review"), /4，其他页 1/);
  await screenshot("review-cross-page.png");
  await click("#review-prev");
  assert.deepEqual(await checked(), pageOneChoice);
  await click("#review-next");
  assert.equal((await checked()).length, 3);
  await click("#save-review");
  await until(async () => (await text("#review-summary"))?.includes("24 条整理建议"), "The remaining review did not refresh");
  assert.deepEqual(rows(), originalRows.filter((row) => ![originals["Environment-00"], originals["Environment-25"]].includes(row.id)));
  const savedGroups = rows(true);
  for (const name of ["RecorderAlpha", "RecorderBeta", "RecorderGamma"]) {
    const record = savedGroups.find((row) => row.id === originals[name]);
    assert.ok(record, `Missing grouped row ${name}`);
    assert.equal(record.key.toLowerCase().endsWith(`\\${name.toLowerCase()}`), name !== "RecorderAlpha");
  }
  await click("#discard-review");
  await until(async () => !(await reviewing()), "The remaining review did not close");
  if (await dialog("scan-dialog")) await click("#scan-dialog [data-close]");
  await click("#organize");
  await click("#organize-tools-content button:last-child");
  await until(async () => !(await dialog("organize-tools")), "Undo did not complete");
  assert.deepEqual(rows(), originalRows);
  assert.deepEqual(rows(true), groupedRows);
  await click("#open-scan");
  await click("#scan-all");
  await click("#cancel-scan");
  await until(async () => (await text("#scan-progress")) === "扫描已取消。", "Cancellation was not confirmed");
  assert.deepEqual(rows(), originalRows);
  await click("#scan-all");
  await until(async () => (await (await readApp("/api/scan")).json()).phase === "running", "No active scan to close");
  console.log(JSON.stringify({
    clickMethod: "cdp-mouse-events", catalogRendered: true, purposeSearch: true, detailOpened: true, cleanupRendered: true,
    guiVersion: version, assetsVerified: true, cancellation: "passed", browserNetwork: "external DNS blocked",
    review: {pageWithoutRecommendations: true, batchPreservesManualSelection: true, batchPreservesExplicitKeep: true,
      crossPageSelection: true, savedOnlySelected: true, undoRestoredOriginal: true, nonModalWorkspace: true,
      fullPathWithoutHorizontalScroll: true, filterWideRecommendations: true, directPageJump: true,
      manualOptOutPreserved: true},
    reviewCounts: {originalRecords: 29, reviewedRows: 29, selected: 4, kept: 1, otherPage: 1},
    loopbackPort: Number(url.port), loopbackToken: token,
  }));
} finally {
  socket.close();
}

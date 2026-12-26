"use strict";

// S1e: completion dialog after the synthetic in-memory registration; no native scan.
const start = document.getElementById("start");
const stop = document.getElementById("stop");
const feedback = document.getElementById("feedback");
const details = document.getElementById("scan-details");
const drive = document.getElementById("scan-drive");
const found = document.getElementById("scan-found");
const phase = document.getElementById("scan-phase");
const ledgerStatus = document.getElementById("ledger-status");
const resultDialog = document.getElementById("completion-dialog");
const resultFound = document.getElementById("result-found");
const resultAdded = document.getElementById("result-added");
const resultTotal = document.getElementById("result-total");
const resultConfirm = document.getElementById("result-confirm");


// Example identifiers are fixed within this prototype, not real file identities.
const examples = Object.freeze([
  Object.freeze({ id: "example-01", name: "示例编辑器" }),
  Object.freeze({ id: "example-02", name: "示例绘图软件" }),
  Object.freeze({ id: "example-03", name: "示例开发项目" }),
  Object.freeze({ id: "example-04", name: "示例资料集合" }),
  Object.freeze({ id: "example-05", name: "示例整合包" })
]);
const exampleLedger = new Map();

function registerCompletedExamples() {
  const before = exampleLedger.size;
  for (const item of examples) exampleLedger.set(item.id, item);
  ledgerStatus.textContent = "内存示例台账：已登记 " + exampleLedger.size + " 个项目（关闭或刷新不保存）。";
  return exampleLedger.size - before;
}

function showCompletion(added) {
  resultFound.textContent = String(examples.length);
  resultAdded.textContent = String(added);
  resultTotal.textContent = String(exampleLedger.size);
  if (!resultDialog.open) {
    resultDialog.showModal();
    resultConfirm.focus();
  }
}

resultConfirm.addEventListener("click", () => resultDialog.close());
resultDialog.addEventListener("close", () => {
  if (!running && !resultDialog.open) start.focus();
});


const stages = [
  { drive: "C:（示例）", found: 0, phase: "查找文件夹" },
  { drive: "D:（示例）", found: 2, phase: "查找文件夹" },
  { drive: "D:（示例）", found: examples.length, phase: "整理和识别项目" }
];
let running = false;
let timer = null;
let generation = 0;

function showStage(stage) {
  drive.textContent = stage.drive;
  found.textContent = String(stage.found);
  phase.textContent = stage.phase;
}

function finish() {
  const returnFocus = document.activeElement === stop;
  running = false;
  start.disabled = false;
  stop.hidden = true;
  if (returnFocus) start.focus();
}

function next(index, run) {
  if (!running || run !== generation) return;
  if (index === stages.length) {
    showStage({ drive: "无（模拟已结束）", found: examples.length, phase: "模拟完成" });
    const added = registerCompletedExamples();
    feedback.textContent = "模拟盘点已结束，已自动登记示例项目。本轮新增 " + added + " 个；未读取本机文件，未写入真实台账。";
    finish();
    showCompletion(added);
    return;
  }
  showStage(stages[index]);
  timer = setTimeout(() => {
    if (!running || run !== generation) return;
    timer = null;
    next(index + 1, run);
  }, 800);
}

start.addEventListener("click", () => {
  if (running || resultDialog.open) return;
  running = true;
  const run = ++generation;
  start.disabled = true;
  stop.hidden = false;
  details.hidden = false;
  feedback.textContent = "正在模拟盘点。以下为示例数据，不是本机扫描结果。";
  next(0, run);
});

stop.addEventListener("click", () => {
  if (!running) return;
  ++generation;
  if (timer !== null) clearTimeout(timer);
  timer = null;
  drive.textContent = "无（模拟已停止）";
  phase.textContent = "模拟已停止";
  feedback.textContent = "已停止本次模拟盘点。本轮未登记项目；之前的示例台账不变。未读取本机文件。";
  finish();
});

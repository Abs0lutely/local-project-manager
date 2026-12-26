"use strict";

// S1c: illustrative feedback and stopping only; no device enumeration or catalog.
const start = document.getElementById("start");
const stop = document.getElementById("stop");
const feedback = document.getElementById("feedback");
const details = document.getElementById("scan-details");
const drive = document.getElementById("scan-drive");
const found = document.getElementById("scan-found");
const phase = document.getElementById("scan-phase");

const stages = [
  { drive: "C:（示例）", found: 0, phase: "查找文件夹" },
  { drive: "D:（示例）", found: 2, phase: "查找文件夹" },
  { drive: "D:（示例）", found: 5, phase: "整理和识别项目" }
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
    showStage({ drive: "无（模拟已结束）", found: 5, phase: "模拟完成" });
    feedback.textContent = "模拟盘点已结束。未读取本机文件，未登记任何项目。";
    finish();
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
  if (running) return;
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
  feedback.textContent = "已停止本次模拟盘点。未读取本机文件，未登记任何项目。";
  finish();
});

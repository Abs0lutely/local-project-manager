"use strict";

// S1b: illustrative feedback only; never enumerate devices, files or write a catalog.
const start = document.getElementById("start");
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

function showStage(stage) {
  drive.textContent = stage.drive;
  found.textContent = String(stage.found);
  phase.textContent = stage.phase;
}

function next(index) {
  if (index === stages.length) {
    showStage({ drive: "无（模拟已结束）", found: 5, phase: "模拟完成" });
    feedback.textContent = "模拟盘点已结束。未读取本机文件，未登记任何项目。";
    start.disabled = false;
    running = false;
    return;
  }
  showStage(stages[index]);
  setTimeout(() => next(index + 1), 800);
}

start.addEventListener("click", () => {
  if (running) return;
  running = true;
  start.disabled = true;
  details.hidden = false;
  feedback.textContent = "正在模拟盘点。以下为示例数据，不是本机扫描结果。";
  next(0);
});

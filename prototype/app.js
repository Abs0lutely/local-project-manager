"use strict";

// A single interaction in this slice; no scanner, database, IPC or persistence.
const start = document.getElementById("start");
const feedback = document.getElementById("feedback");
start.addEventListener("click", () => {
  feedback.textContent = "已收到模拟开始请求。本切片尚未扫描或登记任何项目。";
});

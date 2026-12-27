"use strict";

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
const home = document.getElementById("home");
const library = document.getElementById("library");
const libraryTitle = document.getElementById("library-title");
const libraryRows = document.getElementById("library-rows");
const forwardButton = document.getElementById("library-forward");
const forwardHint = document.getElementById("library-forward-hint");
const projectDetail = document.getElementById("project-detail");
const projectDetailTitle = document.getElementById("project-detail-title");
const projectDetailName = document.getElementById("project-detail-name");
const detailLaunch = document.getElementById("detail-launch");
const detailRunStart = document.getElementById("detail-run-start");
const detailRunFeedback = document.getElementById("detail-run-feedback");
const projectDetailValues = document.querySelectorAll("#project-detail-fields [data-field]");
const returnToLibrary = document.getElementById("return-library");
const correctCategory = document.getElementById("correct-category");
const undoCategory = document.getElementById("undo-category");
const undoCategoryHint = document.getElementById("undo-category-hint");
const toggleIgnored = document.getElementById("toggle-ignored");
const ignoredHint = document.getElementById("ignored-hint");
const categoryDialog = document.getElementById("category-dialog");
const categoryChoice = document.getElementById("category-choice");
const categoryPreview = document.getElementById("category-preview");
const categoryConfirm = document.getElementById("category-confirm");
const categoryFilter = document.getElementById("library-category");
const defaultCategory = document.getElementById("library-category-default");
const searchCategory = document.getElementById("library-category-search-all");
const driveFilter = document.getElementById("library-drive");
const nameSearch = document.getElementById("library-search");
const searchStatus = document.getElementById("library-search-status");
const resetFiltersButton = document.getElementById("library-reset-filters");
const toggleBatch = document.getElementById("toggle-batch");
const batchControls = document.getElementById("batch-controls");
const batchAll = document.getElementById("batch-all");
const batchCount = document.getElementById("batch-count");
const batchClear = document.getElementById("batch-clear");
const batchCorrect = document.getElementById("batch-correct");
const batchCategoryDialog = document.getElementById("batch-category-dialog");
const batchCategoryChoice = document.getElementById("batch-category-choice");
const batchCategoryPreview = document.getElementById("batch-category-preview");
const batchCategoryConfirm = document.getElementById("batch-category-confirm");
const libraryRowHelp = document.getElementById("library-row-help");
const openLibrary = document.getElementById("open-library");
const returnHome = document.getElementById("return-home");
const navHome = document.getElementById("nav-home");
const navLibrary = document.getElementById("nav-library");
const navRun = document.getElementById("nav-run");
const navRules = document.getElementById("nav-rules");
const rules = document.getElementById("rules");
const rulesTitle = document.getElementById("rules-title");
const rulesTable = document.getElementById("rules-table");
const rulesRows = document.getElementById("rules-rows");
const rulesEmpty = document.getElementById("rules-empty");
const navSettings = document.getElementById("nav-settings");
const settings = document.getElementById("settings");
const settingsTitle = document.getElementById("settings-title");
const appearanceChoice = document.getElementById("appearance-choice");
const runCenter = document.getElementById("run-center");
const runTitle = document.getElementById("run-title");
const runChoice = document.getElementById("run-choice");
const runDirectory = document.getElementById("run-directory");
const runStart = document.getElementById("run-start");
const runEmpty = document.getElementById("run-empty");
const runFeedback = document.getElementById("run-feedback");

// Example identifiers are fixed within this prototype, not real file identities.
const examples = Object.freeze([
  Object.freeze({ id: "example-01", name: "示例编辑器", category: "独立软件", version: "1.2.0", location: "示例位置 · 工具区", size: "24 MB" }),
  Object.freeze({ id: "example-02", name: "示例绘图软件", category: "独立软件", version: "2.4.1", location: "示例位置 · 创作区", size: "86 MB" }),
  Object.freeze({ id: "example-03", name: "示例开发项目", category: "开发项目", version: null, location: "示例位置 · 项目区", size: null }),
  Object.freeze({ id: "example-04", name: "示例资料集合", category: "资料与资源", version: null, location: "示例位置 · 资料区", size: "128 MB" }),
  Object.freeze({ id: "example-05", name: "示例整合包", category: "整合包", version: "3.0.0", location: "示例位置 · 整合区", size: null })
]);
const exampleLedger = new Map();
// Demo entry configuration is independent from project data and references existing example labels only.
const exampleLaunchEntries = Object.freeze([
  Object.freeze({ id: "example-01", directoryField: "location" }),
  Object.freeze({ id: "example-02", directoryField: "location" })
]);
let runExampleId = null;
// Drive labels are assigned to the synthetic IDs independently of the example locations.
const exampleDrives = new Map([
  ["example-01", "C"],
  ["example-02", "D"],
  ["example-03", "D"],
  ["example-04", "E"],
  ["example-05", "C"]
]);
const classifiedCategories = new Set(
  Array.from(categoryFilter.querySelectorAll("[data-category]"), option => option.value)
);
let selectedExampleId = null;
let forwardExampleId = null;
let detailExampleId = null;
const categoryOverrides = new Map();
const previousCategories = new Map();
const ignoredProjects = new Set();
let batchMode = false;
const batchSelected = new Set();

function originalCategory(item) {
  return classifiedCategories.has(item.category) ? item.category : "未分类";
}

function validCategory(category) {
  return classifiedCategories.has(category) || category === "未分类";
}

for (const category of [...classifiedCategories, "未分类"]) {
  const option = document.createElement("option");
  option.value = category;
  option.textContent = category;
  categoryChoice.append(option);
  batchCategoryChoice.append(option.cloneNode(true));
}

function projectFields(item) {
  return {
    category: categoryOverrides.get(item.id) ?? originalCategory(item),
    version: item.version ?? "未确认",
    location: item.location ?? "未确认",
    size: item.size ?? "待统计"
  };
}

function renderLibrary() {
  libraryRows.replaceChildren();
  const selectedCategory = categoryFilter.value;
  const selectedDrive = driveFilter.value;
  const query = nameSearch.value.trim().toLowerCase();
  let selectedRowVisible = false;
  for (const item of exampleLedger.values()) {
    if (ignoredProjects.has(item.id) !== (selectedCategory === "ignored")) continue;
    const locationMatches = typeof item.location === "string" && item.location.toLowerCase().includes(query);
    if (query && !item.name.toLowerCase().includes(query) && !locationMatches) continue;
    if (selectedDrive !== "all" && exampleDrives.get(item.id) !== selectedDrive) continue;

    const fields = projectFields(item);
    const matches = selectedCategory === "classified"
      ? fields.category !== "未分类"
      : selectedCategory === "all" || selectedCategory === "ignored" || selectedCategory === fields.category;
    if (!matches) continue;

    const row = libraryRows.insertRow();
    row.dataset.exampleId = item.id;
    const isSelected = item.id === selectedExampleId;
    if (isSelected) selectedRowVisible = true;

    const nameCell = row.insertCell();
    if (batchMode) {
      const checkbox = document.createElement("input");
      checkbox.type = "checkbox";
      checkbox.className = "batch-row-check";
      checkbox.setAttribute("aria-label", "批量选择" + item.name);
      checkbox.checked = batchSelected.has(item.id);
      nameCell.append(checkbox, item.name);
    } else {
      const selectButton = document.createElement("button");
      selectButton.type = "button";
      selectButton.className = "library-row-select";
      selectButton.setAttribute("aria-label", "选择" + item.name);
      selectButton.setAttribute("aria-pressed", String(isSelected));
      const icon = document.createElement("span");
      icon.className = "library-item-icon";
      icon.setAttribute("aria-hidden", "true");
      selectButton.append(icon, item.name);
      nameCell.append(selectButton);
    }
    for (const text of Object.values(fields)) {
      row.insertCell().textContent = text;
    }
  }
  if (!selectedRowVisible) selectedExampleId = null;

  if (!libraryRows.rows.length) {
    const empty = libraryRows.insertRow().insertCell();
    empty.colSpan = 5;
    empty.className = "library-empty";
    if (exampleLedger.size === 0) {
      empty.textContent = "还没有示例项目。";
    } else {
      empty.textContent = selectedDrive === "all" && !query ? "此分类暂无示例项目。" : "当前筛选条件下暂无示例项目。";
    }
  }
  syncBatchSelection();
  syncForwardButton();
}

function syncBatchSelection() {
  const rows = Array.from(libraryRows.querySelectorAll("tr[data-example-id]"));
  const visible = new Set(rows.map(row => row.dataset.exampleId));
  for (const id of batchSelected) {
    if (!visible.has(id)) batchSelected.delete(id);
  }
  for (const row of rows) {
    const checkbox = row.querySelector(".batch-row-check");
    if (checkbox) checkbox.checked = batchSelected.has(row.dataset.exampleId);
  }
  const count = batchSelected.size;
  batchAll.disabled = !batchMode || rows.length === 0;
  batchAll.checked = rows.length > 0 && count === rows.length;
  batchAll.indeterminate = count > 0 && count < rows.length;
  batchClear.disabled = !batchMode || count === 0;
  batchCorrect.disabled = !batchMode || count === 0;
  batchCount.textContent = "已选 " + count + " / " + rows.length + " 项";
}

function setBatchMode(enabled) {
  batchMode = enabled;
  batchSelected.clear();
  batchControls.hidden = !enabled;
  toggleBatch.textContent = enabled ? "退出批量选择" : "批量选择";
  libraryRowHelp.textContent = enabled ? "点击行或勾选框选择项目，不打开详情。" : "双击项目行，或聚焦项目名称后按 Enter 查看详情。";
  toggleBatch.setAttribute("aria-expanded", String(enabled));
  renderLibrary();
}

toggleBatch.addEventListener("click", () => {
  if (!library.hidden) setBatchMode(!batchMode);
});

batchAll.addEventListener("change", () => {
  if (!batchMode || library.hidden || batchAll.disabled) return;
  batchSelected.clear();
  if (batchAll.checked) {
    for (const row of libraryRows.querySelectorAll("tr[data-example-id]")) batchSelected.add(row.dataset.exampleId);
  }
  syncBatchSelection();
});

batchClear.addEventListener("click", () => {
  if (!batchMode || library.hidden || batchClear.disabled) return;
  batchSelected.clear();
  syncBatchSelection();
  batchAll.focus();
});

function batchCorrectionItems() {
  return Array.from(libraryRows.querySelectorAll("tr[data-example-id]"))
    .map(row => row.dataset.exampleId)
    .filter(id => batchSelected.has(id) && exampleLedger.has(id))
    .map(id => exampleLedger.get(id));
}

function updateBatchCategoryPreview() {
  const items = batchCorrectionItems();
  const next = batchCategoryChoice.value;
  const valid = validCategory(next);
  const changed = valid ? items.filter(item => projectFields(item).category !== next) : [];
  batchCategoryPreview.textContent = "已选 " + items.length + " 项；待更正 " +
    (valid ? changed.length : "—") + " 项；已是目标 " + (valid ? items.length - changed.length : "—") + " 项。";
  batchCategoryConfirm.disabled = !valid || changed.length === 0;
  return changed;
}

batchCorrect.addEventListener("click", () => {
  if (!batchMode || library.hidden || batchCorrect.disabled || batchCategoryDialog.open) return;
  batchCategoryChoice.value = "";
  updateBatchCategoryPreview();
  batchCategoryDialog.showModal();
  batchCategoryChoice.focus();
});

batchCategoryChoice.addEventListener("change", updateBatchCategoryPreview);
document.getElementById("batch-category-cancel").addEventListener("click", () => batchCategoryDialog.close());
document.getElementById("batch-category-close").addEventListener("click", () => batchCategoryDialog.close());
batchCategoryConfirm.addEventListener("click", () => {
  if (!batchMode || library.hidden || !batchCategoryDialog.open || !validCategory(batchCategoryChoice.value)) return;

  const next = batchCategoryChoice.value;
  const changed = updateBatchCategoryPreview();
  if (!changed.length) return;
  for (const item of changed) {
    previousCategories.set(item.id, projectFields(item).category);
    storeCategory(item, next);
  }
  batchSelected.clear();
  renderLibrary();
  batchCategoryDialog.close();
});
batchCategoryDialog.addEventListener("close", () => {
  if (!library.hidden && batchMode) {
    (batchCorrect.disabled ? (batchAll.disabled ? toggleBatch : batchAll) : batchCorrect).focus();
  }
});

function setBatchRow(row, checked) {
  if (checked) batchSelected.add(row.dataset.exampleId);
  else batchSelected.delete(row.dataset.exampleId);
  syncBatchSelection();
}

function syncForwardButton() {
  const target = exampleLedger.has(forwardExampleId)
    ? Array.from(libraryRows.rows).find(row => row.dataset.exampleId === forwardExampleId)
    : null;
  if (!target) forwardExampleId = null;

  forwardButton.disabled = batchMode || !target;
  forwardHint.textContent = batchMode && target ? "退出批量选择后可前进" : "暂无可前进的详情";
  forwardHint.hidden = Boolean(target) && !batchMode;
  if (target && !batchMode) {
    forwardButton.removeAttribute("aria-describedby");
  } else {
    forwardButton.setAttribute("aria-describedby", forwardHint.id);
  }
  return target;
}

function selectLibraryRow(row) {
  const button = row.querySelector(".library-row-select");
  button.focus({preventScroll: true});
  if (row.dataset.exampleId === selectedExampleId) return;

  const previous = libraryRows.querySelector('.library-row-select[aria-pressed="true"]');
  previous?.setAttribute("aria-pressed", "false");
  button.setAttribute("aria-pressed", "true");
  selectedExampleId = row.dataset.exampleId;
}

libraryRows.addEventListener("click", event => {
  const row = event.target.closest("tr[data-example-id]");
  if (!row || library.hidden) return;
  if (batchMode) {
    const checkbox = row.querySelector(".batch-row-check");
    // A double click is one selection gesture; never navigate or toggle twice.
    if (event.detail > 1) {
      event.preventDefault();
    } else if (event.target !== checkbox) {
      checkbox.focus({preventScroll: true});
      setBatchRow(row, !checkbox.checked);
    }
    return;
  }
  selectLibraryRow(row);
});

libraryRows.addEventListener("keydown", event => {
  if (batchMode || library.hidden || event.key !== "Enter" || event.isComposing) return;
  const button = event.target.closest(".library-row-select");
  const row = button?.closest("tr[data-example-id]");
  if (!row) return;
  // Enter opens detail directly, suppressing native button click and repeat activation.
  event.preventDefault();
  if (!event.repeat) showProjectDetail(row);
});

libraryRows.addEventListener("change", event => {
  if (!batchMode || library.hidden || !event.target.matches(".batch-row-check")) return;
  const row = event.target.closest("tr[data-example-id]");
  if (row) setBatchRow(row, event.target.checked);
});

function showProjectDetail(row) {
  if (batchMode) return;
  const item = exampleLedger.get(row.dataset.exampleId);
  if (!item) return;

  selectLibraryRow(row);
  detailExampleId = item.id;
  detailRunFeedback.textContent = "";
  renderDetail(item);
  library.hidden = true;
  projectDetail.hidden = false;
  syncNavigation();
  projectDetailTitle.focus();
}

function renderDetail(item) {
  projectDetailName.textContent = item.name;
  const configured = availableLaunchExamples().some(entry => entry.id === item.id);
  detailLaunch.hidden = !configured;
  detailRunStart.disabled = !configured;
  if (!configured) detailRunFeedback.textContent = "";
  const fields = projectFields(item);
  for (const value of projectDetailValues) {
    value.textContent = fields[value.dataset.field];
  }
  const previous = previousCategories.get(item.id);
  const available = validCategory(previous) && previous !== fields.category;
  undoCategory.disabled = !available;
  undoCategoryHint.textContent = available
    ? "可撤销最近一次更正：" + fields.category + " → " + previous
    : "暂无可撤销的更正";
  const ignored = ignoredProjects.has(item.id);
  toggleIgnored.textContent = ignored ? "恢复管理" : "忽略项目";
  ignoredHint.textContent = ignored
    ? "已忽略：仅在「已忽略」中显示，可随时恢复。"
    : "忽略只影响本次会话展示，不删除文件或项目数据。";
}

function storeCategory(item, next) {
  if (next === originalCategory(item)) {
    categoryOverrides.delete(item.id);
  } else {
    categoryOverrides.set(item.id, next);
  }
}

function applyCategory(item, next) {
  storeCategory(item, next);
  renderDetail(item);
  renderLibrary();
}

function updateCategoryPreview() {
  const item = exampleLedger.get(detailExampleId);
  const current = item ? projectFields(item).category : "";
  const next = categoryChoice.value;
  categoryPreview.textContent = current + " → " + next;
  categoryConfirm.disabled = !item || !validCategory(next) || next === current;
}

correctCategory.addEventListener("click", () => {
  const item = exampleLedger.get(detailExampleId);
  if (projectDetail.hidden || !item || categoryDialog.open) return;
  categoryChoice.value = projectFields(item).category;
  updateCategoryPreview();
  categoryDialog.showModal();
  categoryChoice.focus();
});

categoryChoice.addEventListener("change", updateCategoryPreview);
document.getElementById("category-cancel").addEventListener("click", () => categoryDialog.close());
document.getElementById("category-close").addEventListener("click", () => categoryDialog.close());
categoryConfirm.addEventListener("click", () => {
  const item = exampleLedger.get(detailExampleId);
  const next = categoryChoice.value;
  if (!categoryDialog.open || projectDetail.hidden || !item || !validCategory(next) || next === projectFields(item).category) return;

  previousCategories.set(item.id, projectFields(item).category);
  applyCategory(item, next);
  categoryDialog.close();
});
categoryDialog.addEventListener("close", () => {
  if (!projectDetail.hidden) correctCategory.focus();
});

undoCategory.addEventListener("click", () => {
  const item = exampleLedger.get(detailExampleId);
  if (projectDetail.hidden || categoryDialog.open || !item) return;
  const previous = previousCategories.get(item.id);
  if (!validCategory(previous) || previous === projectFields(item).category) return;

  previousCategories.delete(item.id);
  applyCategory(item, previous);
  correctCategory.focus();
});

toggleIgnored.addEventListener("click", () => {
  const item = exampleLedger.get(detailExampleId);
  if (projectDetail.hidden || categoryDialog.open || !item) return;

  if (ignoredProjects.has(item.id)) {
    ignoredProjects.delete(item.id);
  } else {
    ignoredProjects.add(item.id);
  }
  renderDetail(item);
  renderLibrary();
});

libraryRows.addEventListener("dblclick", event => {
  const row = event.target.closest("tr[data-example-id]");
  if (row && !library.hidden) showProjectDetail(row);
});

forwardButton.addEventListener("click", () => {
  if (library.hidden || batchMode) return;
  const target = syncForwardButton();
  if (target) showProjectDetail(target);
});

function returnFromDetail() {
  if (projectDetail.hidden || navigationBlocked()) return;
  projectDetail.hidden = true;
  detailExampleId = null;
  detailRunFeedback.textContent = "";
  library.hidden = false;
  forwardExampleId = selectedExampleId;
  syncForwardButton();
  const selected = libraryRows.querySelector('.library-row-select[aria-pressed="true"]');
  syncNavigation();
  (selected ?? libraryTitle).focus();
}

returnToLibrary.addEventListener("click", returnFromDetail);

function renderSearchStatus() {
  searchStatus.textContent = searchCategory.selected ? "名称或位置搜索已切换到「全部分类」。" : "";
}

categoryFilter.addEventListener("change", () => {
  renderSearchStatus();
  renderLibrary();
});
driveFilter.addEventListener("change", renderLibrary);
nameSearch.addEventListener("input", () => {
  if (nameSearch.value.trim()) {
    if (defaultCategory.selected) searchCategory.selected = true;
  } else if (searchCategory.selected) {
    defaultCategory.selected = true;
  }
  renderSearchStatus();
  renderLibrary();
});

resetFiltersButton.addEventListener("click", () => {
  defaultCategory.selected = true;
  driveFilter.value = "all";
  nameSearch.value = "";
  renderSearchStatus();
  renderLibrary();
});

function navigationBlocked() {
  return resultDialog.open || categoryDialog.open || batchCategoryDialog.open;
}

function syncNavigation() {
  const current = !home.hidden ? navHome : !runCenter.hidden ? navRun
    : !rules.hidden ? navRules : !settings.hidden ? navSettings : navLibrary;
  for (const button of [navHome, navLibrary, navRun, navRules, navSettings]) {
    if (button === current) button.setAttribute("aria-current", "page");
    else button.removeAttribute("aria-current");
  }
  navLibrary.disabled = running || resultDialog.open;
  navRun.disabled = running || resultDialog.open;
  navRules.disabled = navLibrary.disabled;
  navSettings.disabled = navLibrary.disabled;
}

function showLibrary() {
  if ((home.hidden && runCenter.hidden && rules.hidden && settings.hidden) || running || navigationBlocked()) return;
  renderLibrary();
  home.hidden = true;
  runCenter.hidden = true;
  rules.hidden = true;
  settings.hidden = true;
  library.hidden = false;
  syncNavigation();
  libraryTitle.focus();
}

openLibrary.addEventListener("click", showLibrary);

function showHome() {
  if ((library.hidden && runCenter.hidden && rules.hidden && settings.hidden) || navigationBlocked()) return;
  if (batchMode) setBatchMode(false);
  library.hidden = true;
  runCenter.hidden = true;
  rules.hidden = true;
  settings.hidden = true;
  home.hidden = false;
  syncNavigation();
  openLibrary.focus();
}

returnHome.addEventListener("click", showHome);
navHome.addEventListener("click", () => {
  if (!home.hidden || navigationBlocked()) return;
  if (!projectDetail.hidden) returnFromDetail();
  showHome();
});
navLibrary.addEventListener("click", () => {
  if (running || navigationBlocked()) return;
  if (!projectDetail.hidden) returnFromDetail();
  else showLibrary();
});
navRun.addEventListener("click", () => {
  if (!runCenter.hidden || running || navigationBlocked()) return;
  if (!projectDetail.hidden) returnFromDetail();
  showRunCenter();
});

function renderRulesOverview() {
  rulesRows.replaceChildren();
  for (const [id, category] of categoryOverrides) {
    const item = exampleLedger.get(id);
    if (!item) continue;

    const row = rulesRows.insertRow();
    row.dataset.exampleId = id;
    const project = document.createElement("th");
    project.scope = "row";
    project.textContent = item.name;
    if (ignoredProjects.has(id)) {
      const badge = document.createElement("span");
      badge.className = "rules-ignored";
      badge.textContent = "已忽略";
      project.append(badge);
    }
    row.append(project);
    row.insertCell().textContent = originalCategory(item);
    row.insertCell().textContent = category;
  }
  rulesTable.hidden = rulesRows.rows.length === 0;
  rulesEmpty.hidden = !rulesTable.hidden;
}

navRules.addEventListener("click", () => {
  if (!rules.hidden || running || navigationBlocked()) return;
  if (!projectDetail.hidden) returnFromDetail();
  if (batchMode) setBatchMode(false);
  home.hidden = true;
  library.hidden = true;
  runCenter.hidden = true;
  settings.hidden = true;
  rules.hidden = false;
  renderRulesOverview();
  syncNavigation();
  rulesTitle.focus();
});

navSettings.addEventListener("click", () => {
  if (!settings.hidden || running || navigationBlocked()) return;
  if (!projectDetail.hidden) returnFromDetail();
  if (batchMode) setBatchMode(false);
  home.hidden = true;
  library.hidden = true;
  runCenter.hidden = true;
  rules.hidden = true;
  settings.hidden = false;
  syncNavigation();
  settingsTitle.focus();
});

appearanceChoice.addEventListener("change", () => {
  if (settings.hidden || navigationBlocked()) return;
  document.documentElement.dataset.appearance = appearanceChoice.value;
});

function availableLaunchExamples() {
  return exampleLaunchEntries.flatMap(entry => {
    const item = exampleLedger.get(entry.id);
    const label = item?.[entry.directoryField];
    return item && !ignoredProjects.has(entry.id) && typeof label === "string" && label.trim()
      ? [{ id: entry.id, name: item.name, label }] : [];
  });
}

function renderRunSelection() {
  const entry = availableLaunchExamples().find(item => item.id === runExampleId);
  runDirectory.textContent = entry?.label ?? "—";
  runStart.disabled = !entry;
  runFeedback.textContent = "";
}

function renderRunCenter() {
  const entries = availableLaunchExamples();
  const selected = entries.find(entry => entry.id === runExampleId) ?? entries[0];
  runExampleId = selected?.id ?? null;
  runChoice.replaceChildren(...entries.map(entry => new Option(entry.name, entry.id)));
  if (!selected) runChoice.append(new Option("暂无可启动示例", ""));
  runChoice.disabled = !selected;
  runChoice.value = runExampleId ?? "";
  runEmpty.textContent = selected ? "" : exampleLedger.size === 0
    ? "还没有登记示例项目，请先完成模拟盘点。"
    : "没有可演示启动的项目：有启动配置的示例项目已忽略或不可用。";
  renderRunSelection();
}

function showRunCenter() {
  if (!runCenter.hidden || (home.hidden && library.hidden && rules.hidden && settings.hidden) || running || navigationBlocked()) return;
  if (batchMode) setBatchMode(false);
  home.hidden = true;
  library.hidden = true;
  rules.hidden = true;
  settings.hidden = true;
  runCenter.hidden = false;
  renderRunCenter();
  syncNavigation();
  runTitle.focus();
}

runChoice.addEventListener("change", () => {
  if (runCenter.hidden || navigationBlocked()) return;
  const entry = availableLaunchExamples().find(item => item.id === runChoice.value);
  runExampleId = entry?.id ?? null;
  renderRunSelection();
});

function launchDemoMessage(entry) {
  return "已演示启动「" + entry.name + "」。未启动任何真实程序。";
}

detailRunStart.addEventListener("click", () => {
  if (projectDetail.hidden || navigationBlocked() || detailRunStart.disabled) return;
  const entry = availableLaunchExamples().find(item => item.id === detailExampleId);
  if (!entry) return;
  detailRunFeedback.textContent = launchDemoMessage(entry);
});

runStart.addEventListener("click", () => {
  if (runCenter.hidden || navigationBlocked() || runStart.disabled) return;
  const entry = availableLaunchExamples().find(item => item.id === runExampleId);
  if (!entry) return;
  runFeedback.textContent = launchDemoMessage(entry);
});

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
    openLibrary.disabled = true;
    resultDialog.returnValue = "";
    resultDialog.showModal();
    syncNavigation();
    resultConfirm.focus();
  }
}

resultConfirm.addEventListener("click", () => resultDialog.close("open-library"));
resultDialog.addEventListener("close", () => {
  if (running || resultDialog.open) return;
  openLibrary.disabled = false;
  syncNavigation();
  if (resultDialog.returnValue === "open-library") {
    showLibrary();
    return;
  }
  start.focus();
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
  syncNavigation();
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
  syncNavigation();
  const run = ++generation;
  start.disabled = true;
  openLibrary.disabled = true;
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
  openLibrary.disabled = false;
});

appearanceChoice.value = "system";
syncNavigation();

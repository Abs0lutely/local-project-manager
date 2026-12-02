(function () {
  "use strict";

  const get = (id) => document.getElementById(id);
  const symbols = {git: "⑂", project: "〈〉", app: "▣", folder: "▱"};
  const labels = {all: "全部条目", favorite: "收藏", cleanup: "待清理"};
  const cleanup = labels.cleanup;
  const pageSize = 60;
  const token = location.hash.slice(1);
  const table = get("inventory-scroll");
  let data = {entries: [], roots: [], drives: [], kinds: {}, defaultDepth: 5};
  let view = "all";
  let locationFilter = "";
  let selected = null;
  let page = 0;
  let editing = null;
  let scanState = {phase: "idle"};
  let scanTimer;
  let toastTimer;

  async function api(path, body) {
    const headers = {"X-LPM-Token": token};
    const options = {headers};
    if (body !== undefined) {
      headers["Content-Type"] = "application/json";
      options.method = "POST";
      options.body = JSON.stringify(body);
    }
    const response = await fetch(`/api/${path}`, options);
    const result = await response.json();
    if (!response.ok) throw new Error(result.error);
    return result;
  }

  function element(tag, text, className) {
    const node = document.createElement(tag);
    if (text != null) node.textContent = text;
    if (className) node.className = className;
    return node;
  }

  function button(text, action, className = "button") {
    const node = element("button", text, className);
    node.type = "button";
    node.addEventListener("click", action);
    return node;
  }

  function notify(message, error = false) {
    const toast = get("toast");
    toast.textContent = message;
    toast.dataset.error = error;
    toast.hidden = false;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => { toast.hidden = true; }, 4100);
  }

  function showError(error, target) {
    if (target) get(target).textContent = error.message;
    else notify(error.message, true);
  }

  async function refresh(keep = selected) {
    data = await api("state");
    selected = keep;
    get("add-drives").hidden = !data.drives.length;
    render();
  }

  function changeView(next, drive = locationFilter) {
    view = next;
    locationFilter = drive;
    page = 0;
    table.scrollTo(0, 0);
    render();
  }

  function renderNavigation() {
    for (const node of get("views").querySelectorAll("button")) {
      node.setAttribute("aria-pressed", String(node.dataset.view === view && !locationFilter));
    }
    const drives = [...new Set(data.entries.map((entry) => entry.location).filter(Boolean))].sort();
    if (!drives.includes(locationFilter)) locationFilter = "";
    get("locations").parentElement.hidden = drives.length === 0;
    get("locations").replaceChildren(...drives.map((drive) => {
      const node = button(drive, () => changeView("all", drive === locationFilter ? "" : drive), "");
      const icon = element("span", "▰");
      icon.setAttribute("aria-hidden", "true");
      node.prepend(icon);
      node.setAttribute("aria-pressed", String(drive === locationFilter));
      return node;
    }));
    const counts = new Map();
    for (const entry of data.entries) counts.set(entry.kind, (counts.get(entry.kind) ?? 0) + 1);
    get("categories").replaceChildren(...Object.entries(data.kinds).map(([kind, label]) => {
      const node = button(null, () => changeView(view === kind ? "all" : kind), "metric");
      node.dataset.view = kind;
      node.setAttribute("aria-pressed", String(view === kind));
      const icon = element("span", symbols[kind], "metric-symbol");
      icon.setAttribute("aria-hidden", "true");
      const content = element("span");
      content.append(element("strong", counts.get(kind) ?? 0), element("small", label));
      node.append(icon, content);
      return node;
    }));
  }

  function kindBadge(kind) {
    const badge = element("span", data.kinds[kind], "pill");
    badge.dataset.kind = kind;
    return badge;
  }

  function tagList(tags) {
    const group = element("div", null, "tags");
    for (const tag of tags) group.append(element("span", tag, tag === cleanup ? "pill cleanup" : "pill"));
    return group;
  }

  function cell(row, content) {
    const node = row.insertCell();
    if (content instanceof Node) node.append(content);
    else node.textContent = content;
    return node;
  }

  function render() {
    renderNavigation();
    const words = get("search").value.toLocaleLowerCase().trim().split(/\s+/).filter(Boolean);
    const entries = data.entries.filter((entry) => {
      if (locationFilter && entry.location !== locationFilter) return false;
      if (view === "favorite" && !entry.favorite) return false;
      if (view === "cleanup" && !entry.tags.includes(cleanup)) return false;
      if (view in data.kinds && entry.kind !== view) return false;
      const search = [entry.name, entry.path, entry.notes, ...entry.tags].join(" ").toLocaleLowerCase();
      return words.every((word) => search.includes(word));
    });
    const pages = Math.max(1, Math.ceil(entries.length / pageSize));
    const selectionIndex = entries.findIndex((entry) => entry.id === selected);
    if (selectionIndex !== -1) page = Math.floor(selectionIndex / pageSize);
    else page = Math.min(page, pages - 1);
    const visible = entries.slice(page * pageSize, (page + 1) * pageSize);
    if (selectionIndex === -1) selected = visible[0]?.id ?? null;
    const title = labels[view] ?? data.kinds[view];
    get("list-title").textContent = title;
    get("list-count").textContent = `${entries.length} 项${entries.length === data.entries.length ? "" : ` · 全部 ${data.entries.length} 项`}`;
    get("list-location").textContent = locationFilter || "所有盘符";
    get("empty").hidden = entries.length > 0;
    get("empty-title").textContent = data.entries.length ? "没有符合筛选条件的条目" : "台账还没有条目";
    get("empty-scan").hidden = data.entries.length > 0;
    get("inventory-table").hidden = entries.length === 0;
    get("pagination").hidden = pages === 1;
    get("page").textContent = `${page + 1} / ${pages}`;
    get("previous").disabled = page === 0;
    get("next").disabled = page >= pages - 1;
    const rows = document.createDocumentFragment();
    for (const entry of visible) {
      const row = element("tr");
      row.dataset.id = entry.id;
      row.setAttribute("aria-selected", String(entry.id === selected));
      row.addEventListener("click", () => choose(entry));
      cell(row, button(`${entry.favorite ? "★ " : ""}${entry.name}`, () => choose(entry), "row-name"));
      cell(row, kindBadge(entry.kind));
      cell(row, entry.location || "—");
      cell(row, entry.path);
      cell(row, entry.tags.length ? tagList(entry.tags) : "—");
      cell(row, entry.source === "scan" ? "扫描" : "手动");
      rows.append(row);
    }
    get("items").replaceChildren(rows);
    renderInspector(visible.find((entry) => entry.id === selected));
    updateScrollButtons();
  }

  function choose(entry) {
    if (selected === entry.id) return;
    selected = entry.id;
    for (const row of get("items").rows) row.setAttribute("aria-selected", String(Number(row.dataset.id) === selected));
    renderInspector(entry);
  }

  async function entryAction(action, id, fields, success) {
    try {
      const result = await api("action", {action, id, fields});
      if (action === "status" || action === "describe") {
        get("text-title").textContent = action === "status" ? "Git 状态" : "本机用途说明";
        get("text-content").textContent = result;
        get("text-dialog").showModal();
      }
      if (action === "edit" || action === "remove") await refresh(action === "remove" ? null : id);
      if (success) notify(success);
    } catch (error) {
      showError(error);
    }
  }

  function confirm(title, text) {
    const dialog = get("confirm-dialog");
    get("confirm-title").textContent = title;
    get("confirm-text").textContent = text;
    dialog.returnValue = "cancel";
    dialog.showModal();
    return new Promise((resolve) => {
      dialog.addEventListener("close", () => resolve(dialog.returnValue === "confirm"), {once: true});
    });
  }

  function renderInspector(entry) {
    const inspector = get("inspector");
    inspector.replaceChildren();
    if (!entry) {
      const empty = element("div", null, "inspector-empty");
      empty.append(element("h2", "条目详情"), element("p", "选择一条记录查看路径和操作。"));
      inspector.append(empty);
      return;
    }
    const header = element("div", null, "inspector-header");
    const icon = element("span", symbols[entry.kind], "metric-symbol");
    icon.setAttribute("aria-hidden", "true");
    const name = element("div");
    const kind = element("div");
    kind.append(kindBadge(entry.kind));
    name.append(element("strong", entry.name), kind);
    header.append(icon, name);
    const details = element("dl");
    const detail = (label, value) => {
      const group = element("div");
      const definition = element("dd");
      definition.append(value);
      group.append(element("dt", label), definition);
      details.append(group);
    };
    detail("完整路径", element("div", entry.path, "path-value"));
    if (entry.tags.length) detail("标签", tagList(entry.tags));
    if (entry.notes) detail("备注", element("div", entry.notes, "notes-value"));
    if (entry.command.length) detail("启动命令", element("div", entry.command.join(" "), "path-value"));
    const availability = element("span", "正在检查…");
    detail("路径状态", availability);
    const actions = element("div", null, "inspector-actions");
    const availableButtons = [];
    const addAvailable = (label, action, className) => {
      const node = button(label, () => entryAction(action, entry.id), className);
      node.disabled = true;
      availableButtons.push(node);
      actions.append(node);
    };
    if (entry.kind === "app" || entry.command.length) addAvailable("启动", "launch", "button primary");
    addAvailable("打开目录", "open", "button");
    addAvailable("查看用途", "describe", "button");
    if (entry.kind === "git") addAvailable("Git 状态", "status", "button");
    actions.append(
      button("编辑", () => openEditor(entry)),
      button(entry.favorite ? "取消收藏" : "收藏",
        () => entryAction("edit", entry.id, {favorite: !entry.favorite})),
      button(entry.tags.includes(cleanup) ? "取消待清理" : "标记待清理", () => {
        const tags = entry.tags.includes(cleanup) ? entry.tags.filter((tag) => tag !== cleanup) : [...entry.tags, cleanup];
        return entryAction("edit", entry.id, {tags: tags.join(",")});
      }),
      button("移出台账", async () => {
        if (await confirm("移出台账", `从台账移除「${entry.name}」？磁盘上的文件会保留。`)) {
          await entryAction("remove", entry.id, undefined, "已移出台账。");
        }
      })
    );
    inspector.append(header, details, actions);
    api(`entry?id=${entry.id}`).then(({available}) => {
      availability.textContent = available ? "可用" : "暂不可用";
      for (const node of availableButtons) node.disabled = !available;
    }).catch(() => { availability.textContent = "无法检查路径"; });
  }

  function openEditor(entry = null) {
    editing = entry;
    get("edit-title").textContent = entry ? "编辑条目" : "手动登记";
    get("edit-error").textContent = "";
    get("input-kind-label").hidden = Boolean(entry);
    get("entry-kind-label").hidden = !entry;
    get("entry-name").required = Boolean(entry);
    get("input-kind").value = "folder";
    get("entry-kind").replaceChildren(...Object.entries(data.kinds)
      .filter(([kind]) => !entry || ((entry.kind === "app") === (kind === "app")))
      .map(([kind, label]) => new Option(label, kind)));
    if (entry) get("entry-kind").value = entry.kind;
    get("entry-path").value = entry?.path ?? "";
    get("entry-name").value = entry?.name ?? "";
    get("entry-tags").value = entry?.tags.join(", ") ?? "";
    get("entry-notes").value = entry?.notes ?? "";
    get("entry-program").value = entry?.command[0] ?? "";
    get("entry-args").value = entry?.command.slice(1).join("\n") ?? "";
    get("edit-dialog").showModal();
  }

  async function pick(target, file, errorTarget) {
    try {
      get(errorTarget).textContent = "";
      const path = await api("action", {action: "pick", file});
      if (path) get(target).value = path;
    } catch (error) {
      showError(error, errorTarget);
    }
  }

  get("editor").addEventListener("submit", async (event) => {
    event.preventDefault();
    const save = get("save-entry");
    const value = (name) => get(`entry-${name}`).value;
    get("edit-error").textContent = "";
    save.disabled = true;
    try {
      const fields = {path: value("path"), tags: value("tags"), notes: value("notes"), command: []};
      const program = value("program").trim();
      if (!program && value("args")) throw new Error("请先填写启动程序。");
      if (program) fields.command = [program, ...(value("args") ? value("args").split("\n") : [])];
      if (value("name").trim() || editing) fields.name = value("name");
      if (editing) fields.kind = value("kind");
      else if (get("input-kind").value === "app") fields.kind = "app";
      const result = await api("action", {action: editing ? "edit" : "add", id: editing?.id, fields});
      if (!editing) {
        view = "all";
        locationFilter = "";
        get("search").value = "";
      }
      get("edit-dialog").close();
      await refresh(result.id);
      notify("已保存条目。");
    } catch (error) {
      showError(error, "edit-error");
    } finally {
      save.disabled = false;
    }
  });

  function rootSelection() {
    return [...get("roots").querySelectorAll("input:checked")].map((input) => input.value);
  }

  function renderRoots() {
    const checked = new Set(rootSelection());
    const running = scanState.phase === "running";
    const rows = data.roots.map(([path, depth]) => {
      const row = element("label", null, "root-row");
      const input = element("input");
      input.type = "checkbox";
      input.value = path;
      input.checked = checked.has(path);
      row.append(input, element("span", path), element("small", `深度 ${depth}`));
      return row;
    });
    if (!rows.length) rows.push(element("p", "添加目录或盘符以开始扫描。"));
    get("roots").replaceChildren(...rows);
    for (const control of get("root-form").elements) control.disabled = running;
    get("add-drives").disabled = running;
    get("scan-all").disabled = running || !data.roots.length;
    get("cancel-scan").hidden = !running;
    updateRootButtons();
  }

  function updateRootButtons() {
    const disabled = scanState.phase === "running" || !rootSelection().length;
    for (const id of ["set-depth", "remove-roots", "scan-selected"]) get(id).disabled = disabled;
  }

  function openScan() {
    get("scan-error").textContent = "";
    if (scanState.phase === "review") {
      if (!get("review-dialog").open) renderReview();
      return;
    }
    renderRoots();
    if (!get("scan-dialog").open) get("scan-dialog").showModal();
  }

  async function changeRoots(action, paths) {
    if (!paths.length || (action !== "remove" && !get("depth").reportValidity())) return;
    get("scan-error").textContent = "";
    try {
      data.roots = await api("roots", {action, paths, depth: Number(get("depth").value)});
      renderRoots();
      if (action === "add") get("root-path").value = "";
    } catch (error) {
      showError(error, "scan-error");
      data.roots = (await api("state")).roots;
      renderRoots();
    }
  }

  function scanMessage(state) {
    if (state.phase === "running") return `已检查 ${state.directories} 个目录 · 识别 ${state.found} 项${state.path ? ` · ${state.path}` : ""}`;
    if (state.phase === "canceled") return "扫描已取消。";
    if (state.phase === "saved") return `已登记 ${state.added} 项。`;
    if (state.phase === "empty" || state.phase === "review") {
      return `已检查 ${state.directories} 个目录 · ${state.candidates.length} 项新候选 · ${state.inaccessible} 个不可读位置`;
    }
    return "";
  }

  function updateScan(state) {
    scanState = state;
    get("scan-progress").textContent = scanMessage(state);
    get("status").textContent = state.phase === "running" ? `正在扫描 · ${state.directories} 个目录` : scanMessage(state);
    get("scan-errors").hidden = !state.errors?.length;
    get("scan-errors").querySelector("pre").textContent = state.errors?.join("\n") ?? "";
    if (state.phase === "error") showError(new Error(state.error), get("scan-dialog").open ? "scan-error" : undefined);
    if (state.phase === "review" && !get("review-dialog").open) renderReview();
    if (state.phase !== "running") renderRoots();
  }

  async function pollScan() {
    clearTimeout(scanTimer);
    try {
      updateScan(await api("scan"));
      if (scanState.phase === "running") scanTimer = setTimeout(pollScan, 300);
    } catch (error) {
      showError(error, get("scan-dialog").open ? "scan-error" : undefined);
    }
  }

  async function startScan(paths) {
    get("scan-error").textContent = "";
    try {
      updateScan(await api("scan/start", {paths}));
      renderRoots();
      await pollScan();
    } catch (error) {
      showError(error, "scan-error");
    }
  }

  function renderReview() {
    const ordered = [...scanState.candidates].sort((a, b) => Number(a.uncertain) - Number(b.uncertain) || a.name.localeCompare(b.name));
    const rows = document.createDocumentFragment();
    for (const item of ordered) {
      const row = element("tr");
      row.dataset.uncertain = item.uncertain;
      const check = element("input");
      check.type = "checkbox";
      check.value = item.index;
      check.checked = !item.uncertain;
      check.setAttribute("aria-label", `登记 ${item.name}`);
      cell(row, check);
      cell(row, item.name);
      cell(row, kindBadge(item.kind));
      cell(row, item.evidence);
      cell(row, item.path);
      rows.append(row);
    }
    get("candidates").replaceChildren(rows);
    get("review-error").textContent = "";
    get("review-summary").textContent = `${scanMessage(scanState)}。用途待确认的候选默认未勾选。`;
    updateReviewCount();
    get("review-dialog").showModal();
  }

  function updateReviewCount() {
    const count = get("candidates").querySelectorAll("input:checked").length;
    get("save-review").textContent = `登记所选（${count}）`;
    get("save-review").disabled = !count;
  }

  async function finishReview(action) {
    get("review-error").textContent = "";
    get("save-review").disabled = true;
    try {
      const selected = [...get("candidates").querySelectorAll("input:checked")].map((input) => Number(input.value));
      updateScan(await api(`scan/${action}`, {selected}));
      get("review-dialog").close();
      if (action === "save") {
        if (get("scan-dialog").open) get("scan-dialog").close();
        await refresh();
        notify(scanMessage(scanState));
      }
    } catch (error) {
      showError(error, "review-error");
      updateReviewCount();
    }
  }

  function updateScrollButtons() {
    get("left").disabled = table.scrollLeft <= 0;
    get("right").disabled = table.scrollLeft + table.clientWidth >= table.scrollWidth - 1;
  }

  for (const node of document.querySelectorAll("[data-close]")) {
    node.addEventListener("click", () => node.closest("dialog").close());
  }
  get("views").addEventListener("click", (event) => {
    const node = event.target.closest("[data-view]");
    if (node) changeView(node.dataset.view, "");
  });
  get("search").addEventListener("input", () => { selected = null; page = 0; render(); });
  document.addEventListener("keydown", (event) => {
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "f" && !document.querySelector("dialog[open]")) {
      event.preventDefault();
      get("search").focus();
      get("search").select();
    }
  });
  get("left").addEventListener("click", () => table.scrollBy({left: -250, behavior: "smooth"}));
  get("right").addEventListener("click", () => table.scrollBy({left: 250, behavior: "smooth"}));
  table.addEventListener("scroll", updateScrollButtons, {passive: true});
  new ResizeObserver(updateScrollButtons).observe(table);
  for (const container of document.querySelectorAll(".table-scroll")) {
    container.addEventListener("wheel", (event) => {
      if (event.shiftKey && !event.deltaX && event.deltaY && container.clientWidth < container.scrollWidth) {
        const units = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? container.clientWidth : 1;
        container.scrollLeft += event.deltaY * units;
        event.preventDefault();
      }
    }, {passive: false});
  }
  for (const [id, delta] of [["previous", -1], ["next", 1]]) {
    get(id).addEventListener("click", () => { page += delta; selected = null; table.scrollTop = 0; render(); });
  }

  get("add-entry").addEventListener("click", () => openEditor());
  get("pick-entry").addEventListener("click", () => pick("entry-path",
    editing ? editing.kind === "app" : get("input-kind").value === "app", "edit-error"));
  for (const id of ["open-scan", "empty-scan"]) get(id).addEventListener("click", openScan);
  get("roots").addEventListener("change", updateRootButtons);
  get("root-form").addEventListener("submit", (event) => { event.preventDefault(); changeRoots("add", [get("root-path").value]); });
  get("pick-root").addEventListener("click", () => pick("root-path", false, "scan-error"));
  get("add-drives").addEventListener("click", () => changeRoots("add", data.drives));
  get("set-depth").addEventListener("click", () => changeRoots("depth", rootSelection()));
  get("remove-roots").addEventListener("click", () => changeRoots("remove", rootSelection()));
  get("scan-selected").addEventListener("click", () => startScan(rootSelection()));
  get("scan-all").addEventListener("click", () => startScan(null));
  get("cancel-scan").addEventListener("click", async () => {
    try {
      await api("scan/cancel", {});
      get("scan-progress").textContent = "正在取消…";
    } catch (error) {
      showError(error, "scan-error");
    }
  });
  get("candidates").addEventListener("change", updateReviewCount);
  get("reset-review").addEventListener("click", () => {
    for (const row of get("candidates").rows) row.querySelector("input").checked = row.dataset.uncertain === "false";
    updateReviewCount();
  });
  get("save-review").addEventListener("click", () => finishReview("save"));
  get("discard-review").addEventListener("click", () => finishReview("discard"));
  get("review-dialog").addEventListener("cancel", (event) => { event.preventDefault(); finishReview("discard"); });
  get("export").addEventListener("click", async () => {
    try {
      const {entries} = await api("state");
      const content = entries.map(({location, ...entry}) => entry);
      const url = URL.createObjectURL(new Blob([JSON.stringify(content, null, 2) + "\n"], {type: "application/json"}));
      const download = element("a");
      download.href = url;
      download.download = "local-project-manager.json";
      download.click();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
      notify(`已导出 ${entries.length} 项。`);
    } catch (error) {
      showError(error);
    }
  });
  get("quit").addEventListener("click", async () => {
    if (scanState.phase === "running" && !await confirm("退出盘点", "退出后会结束当前扫描。")) return;
    try {
      await api("quit", {});
      clearTimeout(scanTimer);
      get("status").textContent = "盘点已退出，可以关闭此窗口。";
      get("quit").disabled = true;
    } catch (error) {
      showError(error);
    }
  });

  refresh().then(() => {
    get("depth").value = data.defaultDepth;
    return pollScan();
  }).catch((error) => {
    get("status").textContent = error.message;
  });
})();

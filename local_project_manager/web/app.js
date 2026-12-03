(function () {
  "use strict";

  const get = (id) => document.getElementById(id);
  const symbols = {git: "⑂", project: "〈〉", app: "▣", folder: "▱", package: "▤", tool: "⌘", archive: "▥", resource: "◇"};
  const labels = {all: "全部条目", favorite: "收藏", cleanup: "待清理"};
  const cleanup = labels.cleanup;
  const pageSize = 60;
  const token = location.hash.slice(1);
  const table = get("inventory-scroll");
  let data = {entries: [], items: [], roots: [], drives: [], kinds: {}, defaultDepth: 5};
  const expanded = new Set();
  const ignored = new Set();
  let view = "all";
  let locationFilter = "";
  let selected = null;
  let page = 0;
  let editing = null;
  let editingWork = null;
  let scanState = {phase: "idle"};
  let scanTimer;
  let toastTimer;
  let maintenancePlan = null;
  let storageRequest = null;

  async function api(path, body, {keepalive = false} = {}) {
    const headers = {"X-LPM-Token": token};
    const options = {headers, keepalive};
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
    selected = typeof keep === "number" ? (data.items.find((item) => item.id === keep)?.key ?? null) : keep;
    get("add-drives").hidden = !data.drives.length;
    const profile = get("scan-profile");
    const currentProfile = profile.value || "all";
    profile.replaceChildren(...Object.entries(data.profiles).map(([code, title]) => new Option(title, code)));
    profile.value = currentProfile;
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
    const drives = [...new Set(data.items.flatMap(itemDrives).filter(Boolean))].sort();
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
    for (const entry of data.items) counts.set(entry.kind, (counts.get(entry.kind) ?? 0) + 1);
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

  function itemDrives(item) {
    return [item.location, ...item.locations.map(({path}) => path.match(/^[A-Za-z]:[\\/]/)?.[0] ?? "")];
  }

  function section(title, nodes) {
    const details = element("details", null, "item-section");
    details.append(element("summary", title), ...nodes);
    return details;
  }

  function render() {
    renderNavigation();
    const words = get("search").value.toLocaleLowerCase().trim().split(/\s+/).filter(Boolean);
    const children = new Map();
    const byKey = new Map(data.items.map((item) => [item.key, item]));
    for (const entry of data.items) {
      if (!children.has(entry.parent)) children.set(entry.parent, []);
      children.get(entry.parent).push(entry);
    }
    const visibleInTree = (entry) => {
      for (let parent = entry.parent; parent; parent = byKey.get(parent)?.parent) {
        if (!expanded.has(parent)) return false;
      }
      return true;
    };
    const matches = data.items.filter((entry) => {
      if (locationFilter && !itemDrives(entry).some((drive) => drive.toLowerCase() === locationFilter.toLowerCase())) return false;
      if (entry.parent && !entry.pinned && view === "all" && !words.length && !visibleInTree(entry)) return false;
      if (view === "favorite" && !entry.favorite) return false;
      if (view === "cleanup" && !entry.tags.includes(cleanup) && !entry.member_tags?.includes(cleanup)) return false;
      if (view in data.kinds && entry.kind !== view) return false;
      const search = [entry.name, entry.path, entry.notes, ...(entry.search_terms ?? []),
        ...(entry.purpose_terms ?? []), ...entry.locations.map((location) => location.path), ...entry.tags].join(" ").toLocaleLowerCase();
      return words.every((word) => search.includes(word) ||
        data.purposeTerms.some((family) => family.includes(word) && family.some((term) => search.includes(term))));
    });
    const entries = [];
    const matched = new Set(matches.map((entry) => entry.key));
    const append = (entry) => {
      entries.push(entry);
      for (const child of children.get(entry.key) ?? []) {
        if (matched.has(child.key)) append(child);
      }
    };
    for (const entry of matches) {
      if (!matched.has(entry.parent)) append(entry);
    }
    const pages = Math.max(1, Math.ceil(entries.length / pageSize));
    const selectionIndex = entries.findIndex((entry) => entry.key === selected);
    if (selectionIndex !== -1) page = Math.floor(selectionIndex / pageSize);
    else page = Math.min(page, pages - 1);
    const visible = entries.slice(page * pageSize, (page + 1) * pageSize);
    if (selectionIndex === -1) selected = visible[0]?.key ?? null;
    const title = labels[view] ?? data.kinds[view];
    get("list-title").textContent = title;
    get("list-count").textContent = `${entries.length} 项${entries.length === data.items.length ? "" : ` · 全部 ${data.items.length} 项`}`;
    get("list-location").textContent = locationFilter || "所有盘符";
    get("empty").hidden = entries.length > 0;
    get("empty-title").textContent = data.items.length ? "没有符合筛选条件的条目" : "台账还没有条目";
    get("empty-scan").hidden = data.items.length > 0;
    get("inventory-table").hidden = entries.length === 0;
    get("pagination").hidden = pages === 1;
    get("page").textContent = `${page + 1} / ${pages}`;
    get("previous").disabled = page === 0;
    get("next").disabled = page >= pages - 1;
    const rows = document.createDocumentFragment();
    for (const entry of visible) {
      const row = element("tr");
      row.dataset.id = entry.key;
      row.setAttribute("aria-selected", String(entry.key === selected));
      row.addEventListener("click", () => choose(entry));
      const name = element("div", null, "cluster");
      if (children.has(entry.key)) {
        const toggle = button(expanded.has(entry.key) ? "▾" : "▸", (event) => {
          event.stopPropagation();
          if (expanded.has(entry.key)) expanded.delete(entry.key);
          else expanded.add(entry.key);
          render();
        }, "icon-button");
        toggle.setAttribute("aria-label", "展开或折叠子项目");
        toggle.setAttribute("aria-expanded", String(expanded.has(entry.key)));
        name.append(toggle);
      }
      name.append(button(`${entry.favorite ? "★ " : ""}${entry.name}`, () => choose(entry), "row-name"));
      const parent = byKey.get(entry.parent);
      if (parent) name.append(element("small", parent.name, "group-parent"));
      cell(row, name);
      cell(row, kindBadge(entry.kind));
      cell(row, entry.location || "—");
      cell(row, entry.path);
      cell(row, entry.tags.length ? tagList(entry.tags) : "—");
      cell(row, entry.source === "scan" ? "扫描" : "手动");
      rows.append(row);
    }
    get("items").replaceChildren(rows);
    renderInspector(visible.find((entry) => entry.key === selected));
    updateScrollButtons();
  }

  function choose(entry) {
    if (selected === entry.key) return;
    selected = entry.key;
    for (const row of get("items").rows) row.setAttribute("aria-selected", String(row.dataset.id === selected));
    renderInspector(entry);
  }

  async function inventoryAction(action, fields = {}) {
    try {
      await api("inventory", {action, ...fields});
      if (action !== "launch") await refresh();
      return true;
    } catch (error) {
      showError(error);
      return false;
    }
  }

  function showGroupDetails(entry, inspector, heading) {
    if (!entry.reason) {
      const eligible = data.items.filter((item) => item.reason);
      if (eligible.length && entry.kind !== "git") {
        const select = element("select");
        select.setAttribute("aria-label", "选择归属分组");
        select.append(new Option("选择归属分组", ""), ...eligible.map((item) => new Option(item.name, item.key)));
        inspector.append(section("调整归属", [select, button("归入所选分组", () => {
          if (select.value) inventoryAction("attach", {key: select.value, id: entry.id});
        })]));
      }
    }
    api(`item?key=${encodeURIComponent(entry.key)}`).then((item) => {
      if (selected !== entry.key || !heading.isConnected) return;
      const paths = item.locations.map((location) => {
        const line = element("div", null, "item-line");
        const role = {preferred: "首选位置", backup: "备用位置", other: "其他位置"};
        line.append(element("small", role[location.role], "group-parent"));
        line.append(element("span", location.path, "path-value"));
        line.append(button("打开此位置", () => dailyAction("open-location", {key: item.key, path: location.path}, false)));
        if (item.locations.length > 1 && location.role !== "preferred") {
          const setRole = (role) => dailyAction("location", {key: item.key, path: location.path, role});
          line.append(button("设为首选", () => setRole("preferred")),
            button(location.role === "backup" ? "取消备用标记" : "标记为备用",
              () => setRole(location.role === "backup" ? "other" : "backup")));
        }
        if (location.key !== item.key) {
          line.append(button("拆分此位置", () => inventoryAction("unmerge", {key: location.key})));
        }
        return line;
      });
      const launches = item.launchers.map((link) => {
        const line = element("div", null, "item-line");
        const description = [link.target, link.arguments, link.cwd].filter(Boolean).join(" · ");
        const launch = button(link.label, () => inventoryAction("launch", {key: item.key, path: link.path}));
        launch.disabled = Boolean(link.needs_review);
        line.append(launch,
          element("small", description, "group-parent"));
        if (link.needs_review) line.append(element("small", "请先更新系统快捷方式，再复扫确认。", "muted"));
        return line;
      });
      if (launches.length) {
        const launchSection = section("启动入口", launches);
        launchSection.open = true;
        inspector.append(launchSection);
      }
      if (paths.length) inspector.append(section("安装位置", paths));
      if (item.parent) inspector.append(button(item.pinned ? "取消置顶子项目" : "置顶子项目",
        () => inventoryAction("pin", {key: item.key, value: !item.pinned})));
      const evidence = item.members.map((member) => element("div",
        [member.path, member.reason, member.active.length ? `当前 PATH · ${member.active.join(", ")}` : ""]
          .filter(Boolean).join(" · "), "item-line"));
      if (evidence.length) inspector.append(section("识别依据与随附文件", evidence));
      const links = item.records.filter((record) => record.id !== item.id).map((record) => {
        const line = element("div", null, "item-line");
        line.append(element("span", [record.favorite ? "★ " + record.name : record.name, record.path, record.notes,
          ...record.tags, ...record.command].filter(Boolean).join(" · ")),
          button("恢复为独立记录", () => inventoryAction("split", {id: record.id})));
        if (record.command.length) line.append(button("运行此记录的自定义命令", () => entryAction("launch", record.id)));
        return line;
      });
      if (links.length) inspector.append(section("已归组的旧记录", links));
      if (item.related?.length) {
        inspector.append(section("可能对应的在册软件", item.related.map((related) => button(related.name, () => {
          get("search").value = related.name;
          selected = related.key;
          changeView("all", "");
        }))));
      }
      if (item.purpose_sources.length) inspector.append(section("用途来源", item.purpose_sources.map((source) => {
        const line = element("div", null, "item-line");
        line.append(element("strong", source.label), element("small", source.path, "group-parent"),
          element("div", source.text, "notes-value"));
        return line;
      })));
      if (!["archive", "resource"].includes(item.kind)) {
        const work = item.work_actions.map((action) => {
          const row = element("div", null, "item-line");
          row.append(button(action.name, () => dailyAction("run-work", {key: item.key, id: action.id}, false)),
            element("small", [action.entry_id !== item.id ? action.entry_name : "", action.program,
              ...action.arguments, action.cwd].filter(Boolean).join(" · "), "group-parent"),
            button("编辑此入口", () => openWork(item, action)), button("移除入口", async () => {
              if (await confirm("移除工作入口", `移除「${action.name}」？`)) dailyAction("remove-work", {key: item.key, id: action.id});
            }));
          return row;
        });
        const workSection = section("工作入口", [...work, button("添加工作入口", () => openWork(item))]);
        workSection.open = Boolean(work.length);
        inspector.append(workSection);
      }
    }).catch(showError);
  }

  async function dailyAction(action, fields = {}, refreshItems = true) {
    try {
      const result = await api("daily", {action, ...fields});
      if (refreshItems) await refresh();
      return {ok: true, result};
    } catch (error) {
      showError(error, action === "save-work" ? "work-error" : undefined);
      return {ok: false};
    }
  }

  function openWork(item, action = {}) {
    editingWork = {key: item.key, id: action.id};
    get("work-title").textContent = action.id ? "编辑工作入口" : "添加工作入口";
    get("work-name").value = action.name ?? "";
    get("work-program").value = action.program ?? "";
    get("work-cwd").value = action.cwd ?? "";
    get("work-arguments").value = action.arguments?.join("\n") ?? "";
    get("work-error").textContent = "";
    get("work-dialog").showModal();
  }

  async function showGitDetails(id) {
    try {
      const info = await api(`git-details?id=${id}`);
      const commit = info.commit;
      const lines = [
        `分支 · ${info.branch}`,
        `跟踪分支 · ${info.upstream ?? "未设置"}`,
        info.ahead == null ? "" : `领先 ${info.ahead} · 落后 ${info.behind}`,
        `已跟踪变动 ${info.changes.tracked} · 未跟踪 ${info.changes.untracked} · 冲突 ${info.changes.conflicted}`,
        "",
        commit ? `最近提交 ${commit.sha.slice(0, 8)}\n${commit.date}\n${commit.subject}` : "暂无提交",
      ];
      get("text-title").textContent = "Git 项目详情";
      get("text-content").textContent = lines.join("\n");
      get("text-dialog").showModal();
    } catch (error) {
      showError(error);
    }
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

  const storageCategories = {files: "其他文件", models: "模型", archives: "归档", environment: "运行环境",
    nested: "其他已登记条目", shared: "共享或正在使用"};
  const pathStatuses = {counted: "已检查", ready: "可用", offline: "盘符离线", missing: "路径不存在", unreadable: "无法读取",
    outside: "指向目标目录外", "no-targets": "没有可核对的目标路径",
    link: "跳过链接", overlap: "已计入上层位置", directory: "仍可访问的目录", file: "文件"};
  const conflictLabels = {file: "目标是文件，预期目录", directory: "目标是目录，预期文件", missing: "目标路径不存在",
    unreadable: "无法读取目标", outside: "指向目标目录外", "no-targets": "没有可核对的目标路径"};
  const maintenanceTables = {entries: "条目", hidden: "移出记录", roots: "扫描位置", groups: "分组", decisions: "整理决定",
    work_actions: "工作入口", inventory_groups: "分组与随附文件", inventory_members: "分组归属", inventory_decisions: "整理决定",
    item_location_role: "位置用途", item_work_actions: "工作入口", scan_baselines: "复扫记录", item_purpose: "用途索引",
    commands: "自定义命令", launchers: "扫描识别的启动入口", inventory_undo: "旧整理撤销记录"};

  function formatBytes(bytes) {
    if (bytes < 1024) return `${bytes} B`;
    const units = ["KiB", "MiB", "GiB", "TiB"];
    const index = Math.min(units.length, Math.floor(Math.log(bytes) / Math.log(1024))) - 1;
    return `${(bytes / 1024 ** (index + 1)).toLocaleString(undefined, {maximumFractionDigits: 2})} ${units[index]}`;
  }

  function reportLine(title, detail) {
    const line = element("div", null, "maintenance-line");
    line.append(element("span", title, "path-value"), element("small", detail, "muted"));
    return line;
  }

  function cancelStorage(preview) {
    return api("maintenance", {action: "cleanup-cancel", preview}, {keepalive: true}).catch(() => {});
  }

  function closeStorage() {
    const preview = storageRequest?.preview;
    storageRequest = null;
    if (preview) cancelStorage(preview);
  }

  async function showStorage(item) {
    const dialog = get("storage-dialog");
    const content = get("storage-content");
    closeStorage();
    const request = {preview: crypto.randomUUID()};
    storageRequest = request;
    const active = () => request === storageRequest && dialog.open;
    get("storage-title").textContent = `空间与清理预览 · ${item.name}`;
    content.replaceChildren(element("p", "正在读取磁盘文件大小。关闭此窗口可取消。"));
    dialog.showModal();
    try {
      let state = await api("maintenance", {action: "cleanup-start", key: item.key, preview: request.preview});
      while (active() && state.phase === "running") {
        await new Promise((resolve) => setTimeout(resolve, 200));
        if (!active()) return;
        state = await api("maintenance", {action: "cleanup-status", preview: request.preview});
      }
      if (!active()) return;
      request.preview = null;
      if (state.phase === "error") throw new Error(state.error);
      if (state.phase !== "ready") {
        content.replaceChildren(element("p", "已取消空间统计。"));
        return;
      }
      const report = state.report;
      const summary = element("div", null, "maintenance-summary");
      summary.append(element("strong", formatBytes(report.bytes)),
        element("span", "文件逻辑大小 · 同一硬链接只计一次", "muted"));
      content.replaceChildren(summary, ...report.locations.map((row) => reportLine(row.path,
        `${formatBytes(row.bytes)} · ${pathStatuses[row.status]}`)));
      if (Object.keys(report.categories).length) {
        const categories = section("按文件归属统计", Object.entries(report.categories)
          .map(([kind, bytes]) => reportLine(storageCategories[kind], formatBytes(bytes))));
        categories.open = true;
        content.append(categories);
      }
      for (const [label, rows] of [["其他项目或共享依赖", report.protected], ["目录外的关联", report.external],
        ["可能的个人数据", report.user_data]]) {
        if (!rows.length) continue;
        const details = section(`${label} · ${rows.length} 项`, rows.map((row) => reportLine(row.path, row.reason)));
        details.open = true;
        content.append(details);
      }
      if (report.links || report.errors) content.append(element("p", `跳过链接 ${report.links} 项 · 读取失败 ${report.errors} 项`, "muted"));
      content.append(element("p", "预览用于核对文件归属。项目源码、生成文件、个人内容和共享依赖请分别处理。", "muted"));
      if (report.windows_installed) {
        content.append(button("打开 Windows 已安装的应用", async () => {
          try { await api("maintenance", {action: "installed-apps", key: item.key}); }
          catch (error) { showError(error); }
        }));
      }
    } catch (error) {
      if (request === storageRequest && dialog.open) content.replaceChildren(element("p", error.message, "form-error"));
    }
  }

  function resetMaintenance() {
    const mode = get("maintenance-mode").value;
    maintenancePlan = null;
    get("maintenance-result").replaceChildren();
    get("maintenance-error").textContent = "";
    get("maintenance-target-label").hidden = mode !== "relocate";
    get("maintenance-target").required = mode === "relocate";
    get("maintenance-path-label").textContent = mode === "relocate" ? "原目录" : "备份文件";
    get("maintenance-preview").textContent = {backup: "保存备份", restore: "预览恢复", relocate: "预览迁移"}[mode];
    get("maintenance-description").textContent = {
      backup: "备份包括移出记录、分组、扫描位置、整理决定和启动设置。请输入一个新文件名。",
      restore: "确认后将以备份替换当前台账，并自动保存恢复前的台账。",
      relocate: "文件移到新位置后，填写原目录和新目录。确认会更新台账引用，并保存迁移前的恢复点。",
    }[mode];
    get("maintenance-apply").hidden = true;
  }

  function renderMaintenancePreview(mode, result) {
    const content = get("maintenance-result");
    const counts = (state) => Object.entries(state).map(([name, count]) => `${maintenanceTables[name]} ${count}`).join(" · ");
    if (mode === "restore") {
      content.append(reportLine("当前台账", counts(result.current)), reportLine("备份中的台账", counts(result.incoming)));
    } else {
      content.append(reportLine("原位置状态", pathStatuses[result.old_status]), reportLine("将更新", counts(result.counts) || "没有匹配记录"));
      for (const text of result.warnings) content.append(element("p", text, "muted"));
      if (result.conflicts.length) {
        content.append(element("p", "请先处理以下路径冲突。", "form-error"), ...result.conflicts.map((row) =>
          reportLine(row.path, [maintenanceTables[row.table], (conflictLabels[row.reason] ?? "已有同一目标的记录")].filter(Boolean).join(" · "))));
      }
      if (result.changes.length) {
        const changes = section(`查看路径变化 · ${result.changes.length} 项`, result.changes.map((row) =>
          reportLine(`${row.before} → ${row.after}`, [maintenanceTables[row.table], pathStatuses[row.status]].filter(Boolean).join(" · "))));
        changes.open = true;
        content.append(changes);
      }
    }
    const canApply = mode === "restore" || (Object.keys(result.counts).length && !result.conflicts.length);
    get("maintenance-apply").hidden = !canApply;
    get("maintenance-apply").textContent = mode === "restore" ? "确认替换台账" : "确认更新路径";
  }

  function maintenanceBusy(busy) {
    for (const field of get("maintenance-form").querySelectorAll("input, select, button")) field.disabled = busy;
    get("maintenance-form").setAttribute("aria-busy", String(busy));
  }

  async function submitMaintenance(event) {
    event.preventDefault();
    resetMaintenance();
    const mode = get("maintenance-mode").value;
    const path = get("maintenance-path").value.trim();
    const fields = mode === "relocate" ? {old: path, new: get("maintenance-target").value.trim()} : {file: path};
    maintenanceBusy(true);
    try {
      const result = await api("maintenance", {action: mode === "backup" ? mode : `${mode}-preview`, ...fields});
      if (mode === "backup") get("maintenance-result").append(reportLine("备份已保存", result.path));
      else {
        maintenancePlan = {action: mode, token: result.token, ...fields};
        renderMaintenancePreview(mode, result);
      }
    } catch (error) {
      showError(error, "maintenance-error");
    } finally {
      maintenanceBusy(false);
    }
  }

  async function applyMaintenance() {
    if (!maintenancePlan) return;
    maintenanceBusy(true);
    get("maintenance-error").textContent = "";
    try {
      const itemId = data.items.find((item) => item.key === selected)?.id ?? null;
      const result = await api("maintenance", maintenancePlan);
      const keep = maintenancePlan.action === "relocate" ? itemId : null;
      resetMaintenance();
      get("maintenance-result").append(reportLine("操作完成 · 恢复点", result.recovery));
      await refresh(keep);
    } catch (error) {
      showError(error, "maintenance-error");
    } finally {
      maintenanceBusy(false);
    }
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
    if ((!entry.reason && entry.kind === "app") || entry.command.length) addAvailable("启动", "launch", "button primary");
    if (entry.reason) {
      const open = button("打开目录", () => dailyAction("open-location", {key: entry.key}, false));
      open.disabled = true;
      availableButtons.push(open);
      actions.append(open);
    } else {
      addAvailable("打开目录", "open", "button");
    }
    if (!["archive", "resource"].includes(entry.kind)) addAvailable("查看用途", "describe", "button");
    if (entry.kind === "git") {
      const git = button("Git 详情", () => showGitDetails(entry.id));
      git.disabled = true;
      availableButtons.push(git);
      actions.append(git);
      addAvailable("Git 状态", "status", "button");
    }
    actions.append(
      button("编辑", () => openEditor(data.entries.find((item) => item.id === entry.id))),
      button("空间与清理预览", () => showStorage(entry)),
      button((entry.primary_favorite ?? entry.favorite) ? "取消收藏主记录" : "收藏主记录",
        () => entryAction("edit", entry.id, {favorite: !(entry.primary_favorite ?? entry.favorite)})),
      button(entry.tags.includes(cleanup) ? "取消待清理" : "标记待清理", () => {
        const tags = entry.tags.includes(cleanup) ? entry.tags.filter((tag) => tag !== cleanup) : [...entry.tags, cleanup];
        return entryAction("edit", entry.id, {tags: tags.join(",")});
      }),
      button("移出台账", async () => {
        if (await confirm("移出台账", `从台账移除「${entry.name}」？磁盘上的文件会保留。`)) {
          if (entry.reason) {
            if (await inventoryAction("hide", {key: entry.key})) notify("已移出台账。");
          } else {
            await entryAction("remove", entry.id, undefined, "已移出台账。");
          }
        }
      })
    );
    inspector.append(header, details, actions);
    if (entry.reason) detail("识别依据", element("span", entry.reason));
    showGroupDetails(entry, inspector, header);
    api(`entry?id=${entry.id}&key=${encodeURIComponent(entry.key)}`).then(({available}) => {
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
      .filter(([kind]) => !["package", "tool", "archive", "resource"].includes(kind) && (!entry || ((entry.kind === "app") === (kind === "app"))))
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
    get("scan-profile").disabled = running;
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
    if (state.phase === "saved") return `${state.organize ? "已整理" : "已登记"} ${state.added} 项。`;
    if (state.phase === "empty" || state.phase === "review") {
      return `已检查 ${state.directories} 个目录 · ${state.candidates.length} 项${state.organize ? "整理建议" : "新候选"} · ${state.inaccessible} 个不可读位置`;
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

  async function startScan(paths, organize = false) {
    get("scan-error").textContent = "";
    try {
      updateScan(await api("scan/start", {paths, organize, profile: get("scan-profile").value}));
      renderRoots();
      await pollScan();
    } catch (error) {
      showError(error, "scan-error");
    }
  }

  function renderReview() {
    ignored.clear();
    get("review-title").textContent = scanState.organize ? "预览旧台账整理" : "确认扫描结果";
    const ordered = [...scanState.candidates].sort((a, b) => Number(a.uncertain) - Number(b.uncertain) || a.name.localeCompare(b.name));
    const names = new Map([...data.items, ...ordered].map((item) => [item.key, item.name]));
    const rows = document.createDocumentFragment();
    for (const item of ordered) {
      const row = element("tr");
      row.dataset.uncertain = item.uncertain;
      const check = element("input");
      check.type = "checkbox";
      check.value = item.index;
      check.checked = !item.uncertain;
      check.setAttribute("aria-label", `登记 ${item.name}`);
      const actions = element("div", null, "item-line");
      actions.append(check);
      if (!item.update) {
        const label = scanState.organize ? "保留独立" : "忽略";
        const ignore = button(label, () => {
          if (ignored.delete(item.index)) {
            ignore.textContent = label;
            check.disabled = false;
          } else {
            ignored.add(item.index);
            ignore.textContent = "取消" + label;
            check.checked = false;
            check.disabled = true;
          }
          updateReviewCount();
        });
        actions.append(ignore);
      }
      cell(row, actions);
      const name = element("div", item.name);
      if (names.has(item.parent)) name.append(element("div", names.get(item.parent), "group-parent"));
      cell(row, name);
      cell(row, kindBadge(item.kind));
      const evidence = element("div", null, "review-evidence");
      const label = {group: "归组", merge: "合并位置", hide: "移出台账"};
      evidence.append(element("span", [item.update ? "更新入口与依据" : label[item.action], item.evidence]
        .filter(Boolean).join(" · ")));
      const contained = [...item.members, ...item.launchers].map((member) =>
        element("div", [member.name || member.label, member.path, member.reason].filter(Boolean).join(" · "), "item-line"));
      if (contained.length) evidence.append(section(`${contained.length} 个成员或入口`, contained));
      if (item.canonical) evidence.append(element("div", "合并到 " + item.canonical, "group-parent"));
      cell(row, evidence);
      cell(row, item.path);
      rows.append(row);
    }
    get("candidates").replaceChildren(rows);
    get("review-error").textContent = "";
    get("review-summary").textContent = scanState.organize ? scanMessage(scanState) :
      `${scanMessage(scanState)}。待确认项默认未勾选。`;
    get("review-excluded").hidden = !scanState.excludedCount;
    get("review-excluded").querySelector("summary").textContent = `查看排除依据（${scanState.excludedCount}）`;
    get("review-excluded").querySelector("pre").textContent =
      scanState.excluded.map((item) => [item.path, item.reason, ...item.active].join(" · ")).join("\n");
    const changes = get("scan-changes");
    const status = {first: "首次扫描", new: "新发现", updated: "程序或入口变更", moved: "可能移动",
      missing: "路径失效", offline: "盘符离线", unreadable: "无法读取"};
    changes.hidden = !scanState.changes.length;
    changes.open = Boolean(scanState.changes.length);
    changes.querySelector("div").replaceChildren(...scanState.changes.map((item) =>
      element("div", [status[item.kind], item.before, item.path].filter(Boolean).join(" · "), "item-line")));
    updateReviewCount();
    get("review-dialog").showModal();
  }

  function updateReviewCount() {
    const count = get("candidates").querySelectorAll("input:checked").length;
    const label = scanState.organize ? "确认整理" : count || ignored.size ? "登记所选" : "记录本次扫描";
    get("save-review").textContent = `${label}${count ? `（${count}）` : ""}${ignored.size ? ` · ${scanState.organize ? "保留" : "忽略"} ${ignored.size}` : ""}`;
    get("save-review").disabled = !count && !ignored.size && !scanState.canRecord;
  }

  async function finishReview(action) {
    get("review-error").textContent = "";
    get("save-review").disabled = true;
    try {
      const selected = [...get("candidates").querySelectorAll("input:checked")].map((input) => Number(input.value));
      updateScan(await api(`scan/${action}`, {selected, preview: scanState.preview, ignored: [...ignored]}));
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

  function openOrganizer(title, nodes) {
    get("organize-tools-title").textContent = title;
    get("organize-tools-content").replaceChildren(...nodes);
    if (!get("organize-tools").open) get("organize-tools").showModal();
  }

  async function showRemoved() {
    try {
      const entries = await api("removed");
      const rows = entries.map((entry) => {
        const row = element("div", null, "item-line");
        row.append(element("span", `${entry.name} · ${entry.path}`),
          button("恢复", async () => {
            if (await inventoryAction("restore", {id: entry.id})) showRemoved();
          }));
        return row;
      });
      openOrganizer("恢复移出记录", rows.length ? rows : [element("p", "暂无移出的记录。")]);
    } catch (error) {
      showError(error);
    }
  }

  function openExplain() {
    const form = element("form", null, "item-line");
    const input = element("input");
    input.required = true;
    input.placeholder = "输入要检查的绝对路径";
    const result = element("div", null, "path-value");
    const submit = element("button", "检查路径", "button primary");
    form.append(input, submit, result);
    form.addEventListener("submit", async (event) => {
      event.preventDefault();
      try {
        const explanation = await api(`explain?path=${encodeURIComponent(input.value)}`);
        result.replaceChildren(element("p", explanation.reason));
        if (explanation.ignored) result.append(button("取消忽略", async () => {
          if (await inventoryAction("unignore", {key: explanation.path})) form.requestSubmit();
        }));
      } catch (error) {
        result.textContent = error.message;
      }
    });
    openOrganizer("检查未发现的路径", [form]);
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
  get("storage-dialog").addEventListener("close", () => {
    if (!get("storage-dialog").open) closeStorage();
  });
  window.addEventListener("pagehide", closeStorage);
  get("maintain").addEventListener("click", () => {
    resetMaintenance();
    get("maintenance-dialog").showModal();
  });
  get("maintenance-dialog").addEventListener("cancel", (event) => {
    if (get("maintenance-form").getAttribute("aria-busy") === "true") event.preventDefault();
  });
  get("maintenance-form").addEventListener("submit", submitMaintenance);
  get("maintenance-apply").addEventListener("click", applyMaintenance);
  get("maintenance-mode").addEventListener("change", () => {
    get("maintenance-path").value = "";
    get("maintenance-target").value = "";
    resetMaintenance();
  });
  for (const id of ["maintenance-path", "maintenance-target"]) get(id).addEventListener("input", resetMaintenance);
  for (const control of document.querySelectorAll("[data-maintenance-pick]")) {
    control.addEventListener("click", async () => {
      const mode = get("maintenance-mode").value;
      maintenanceBusy(true);
      try {
        const value = await api("action", {action: "pick", file: mode !== "relocate", save: mode === "backup"});
        if (value) {
          get(control.dataset.maintenancePick).value = value;
          resetMaintenance();
        }
      } catch (error) {
        showError(error, "maintenance-error");
      } finally {
        maintenanceBusy(false);
      }
    });
  }
  get("index-purpose").addEventListener("click", async () => {
    const control = get("index-purpose");
    control.disabled = true;
    get("status").textContent = "正在读取本机用途说明…";
    try {
      const {ok, result} = await dailyAction("index");
      get("status").textContent = ok ? "" : "用途索引更新失败。";
      if (ok) notify("已更新 " + result.indexed + " 项用途说明。");
    } finally {
      control.disabled = false;
    }
  });
  get("work-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    const form = event.currentTarget;
    const submit = form.querySelector("button[type=submit]");
    const argumentsText = get("work-arguments").value;
    const values = {
      id: editingWork.id, name: get("work-name").value, program: get("work-program").value,
      cwd: get("work-cwd").value, arguments: argumentsText ? argumentsText.split("\n") : [],
    };
    submit.disabled = true;
    try {
      if ((await dailyAction("save-work", {key: editingWork.key, work: values})).ok) {
        get("work-dialog").close();
      }
    } finally {
      submit.disabled = false;
    }
  });
  get("pick-entry").addEventListener("click", () => pick("entry-path",
    editing ? editing.kind === "app" : get("input-kind").value === "app", "edit-error"));
  for (const id of ["open-scan", "empty-scan"]) get(id).addEventListener("click", openScan);
  get("organize").addEventListener("click", () => openOrganizer("整理旧台账", [
    element("p", "根据已保存的扫描位置找出旧记录的归属，确认后写入台账。"),
    button("生成整理预览", () => {
      get("organize-tools").close();
      openScan();
      startScan(rootSelection().length ? rootSelection() : null, true);
    }, "button primary"),
    button("撤销最近一次整理", async () => {
      if (await inventoryAction("undo")) {
        get("organize-tools").close();
        notify("已撤销最近一次整理。");
      }
    }),
  ]));
  get("removed").addEventListener("click", showRemoved);
  get("explain").addEventListener("click", openExplain);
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
    for (const row of get("candidates").rows) {
      const checkbox = row.querySelector("input");
      checkbox.checked = !checkbox.disabled && row.dataset.uncertain === "false";
    }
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

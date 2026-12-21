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
  const reviewSelection = new Set();
  const reviewManualExclusions = new Set();
  let reviewEntries = [];
  let reviewMatches = [];
  let reviewVisibleRows = [];
  let reviewNames = new Map();
  let reviewActive = null;
  let reviewSearchTimer;
  let reviewFilterPending = false;
  let reviewSaving = false;
  let reviewPage = 0;
  let reviewToken = null;
  let pausedReview = null;
  let exclusionPage = 1;
  let exclusionRequest = 0;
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
  let renderSerial = 0;
  let searchTimer;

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
    await render();
  }

  function changeView(next, drive = locationFilter) {
    if (!get("review-dialog").hidden) pauseReview();
    view = next;
    locationFilter = drive;
    page = 0;
    table.scrollTo(0, 0);
    render();
  }

  function renderNavigation(library) {
    for (const node of get("views").querySelectorAll("[data-view]")) {
      node.setAttribute("aria-pressed", String(get("review-dialog").hidden && node.dataset.view === view && !locationFilter));
    }
    const drives = library.drives;
    get("locations").parentElement.hidden = drives.length === 0;
    get("locations").replaceChildren(...drives.map((drive) => {
      const node = button(drive, () => changeView(view, drive === locationFilter ? "" : drive), "");
      const icon = element("span", "▰");
      icon.setAttribute("aria-hidden", "true");
      node.prepend(icon);
      node.setAttribute("aria-pressed", String(drive === locationFilter));
      return node;
    }));
    get("categories").replaceChildren(...Object.entries(data.kinds).map(([kind, label]) => {
      const node = button(null, () => changeView(view === kind ? "all" : kind), "metric");
      node.dataset.view = kind;
      node.setAttribute("aria-pressed", String(view === kind));
      const icon = element("span", symbols[kind], "metric-symbol");
      icon.setAttribute("aria-hidden", "true");
      const content = element("span");
      content.append(element("strong", library.byKind[kind] ?? 0), element("small", label));
      node.title = `${label}主项数`;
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

  function section(title, nodes) {
    const details = element("details", null, "item-section");
    details.append(element("summary", title), ...nodes);
    return details;
  }

  async function render() {
    const serial = ++renderSerial;
    let library;
    try {
      library = await api("library", {query: get("search").value, kind: view in data.kinds ? view : null,
        location: locationFilter, favorites: view === "favorite", cleanup: view === "cleanup",
        expanded: [...expanded], page: page + 1, page_size: pageSize});
    } catch (error) {
      if (serial === renderSerial) get("status").textContent = error.message;
      return;
    }
    if (serial !== renderSerial) return;
    renderNavigation(library);
    const {pages, rows: visible, counts, totals, rowCount} = library;
    page = library.page - 1;
    if (!visible.some((entry) => entry.key === selected)) selected = visible[0]?.key ?? null;
    const title = labels[view] ?? data.kinds[view];
    get("list-title").textContent = title;
    get("list-count").textContent = `${counts.main} 个主项（全部 ${totals.main}） · ${counts.children} 个子项目 · ${rowCount} 行`;
    get("list-record-count").textContent = `${counts.groupedRows} 条分组视图记录 · ${counts.records} 个原编号`;
    get("list-location").textContent = locationFilter || "所有盘符";
    get("empty").hidden = rowCount > 0;
    get("empty-title").textContent = totals.groupedRows ? "没有符合筛选条件的条目" : "台账还没有条目";
    get("empty-scan").hidden = totals.groupedRows > 0;
    get("inventory-table").hidden = rowCount === 0;
    get("pagination").hidden = pages === 1;
    get("page").textContent = `${page + 1} / ${pages}`;
    get("previous").disabled = page === 0;
    get("next").disabled = page >= pages - 1;
    const rows = document.createDocumentFragment();
    for (const entry of visible) {
      const row = element("tr");
      row.dataset.id = entry.key;
      row.dataset.context = entry.context;
      row.dataset.mainKey = entry.mainKey;
      row.setAttribute("aria-selected", String(entry.key === selected));
      row.addEventListener("click", () => choose(entry));
      const name = element("div", null, "row-identity");
      const title = element("div", null, "cluster");
      if (entry.childCount) {
        const toggle = button(expanded.has(entry.key) ? "▾" : "▸", (event) => {
          event.stopPropagation();
          if (expanded.has(entry.key)) expanded.delete(entry.key);
          else expanded.add(entry.key);
          render();
        }, "icon-button");
        toggle.setAttribute("aria-label", "展开或折叠子项目");
        toggle.setAttribute("aria-expanded", String(expanded.has(entry.key)));
        title.append(toggle);
      }
      title.append(button(`${entry.favorite ? "★ " : ""}${entry.name}`, () => choose(entry), "row-name"));
      name.append(title);
      const context = [`#${entry.id}`, entry.pinned ? "置顶" : "", entry.parentName || (entry.context ? "所属主项" : "")];
      name.append(element("small", context.filter(Boolean).join(" · "), "group-parent"));
      const hit = entry.purpose_hits?.[0];
      if (hit || entry.purpose) {
        const preview = element("small", hit ? `${hit.label} · ${hit.text}` : entry.purpose, "row-purpose");
        if (hit) preview.title = [hit.label, hit.path, hit.text].filter(Boolean).join("\n");
        name.append(preview);
      }
      name.append(button("详情", (event) => {
        event.stopPropagation();
        choose(entry);
        openDetails(entry);
      }, "row-detail"));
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

  const purposeStatus = {confirmed: "用户已确认用途", local: "有本机用途说明", unknown: "用途未知"};

  function purposeSource(source) {
    const category = source.kind === "local" ? `本机说明 · ${source.label}` : source.label;
    const origin = source.path || (source.entry_id ? `原记录 #${source.entry_id}` : "");
    const line = element("div", null, "item-line");
    line.append(element("strong", category), element("small", origin, "path-value"),
      element("div", source.text, "notes-value"));
    return line;
  }

  async function openDetails(entry) {
    const dialog = get("item-dialog");
    const target = get("full-item");
    get("full-item-title").textContent = entry.name;
    target.replaceChildren(element("p", "正在加载详情…"));
    if (!dialog.open) dialog.showModal();
    try {
      const item = await api(`item?key=${encodeURIComponent(entry.key)}`);
      if (!dialog.open) return;
      const identity = [`原编号 #${item.id}`, ...item.ancestors.map((parent) => parent.name)].join(" · ");
      target.replaceChildren(element("p", identity), element("p", item.path, "path-value"));
      if (item.reason) target.append(element("p", item.reason));
      if (entry.purpose_hits?.length) {
        const matches = section("本次匹配", entry.purpose_hits.map(purposeSource));
        matches.open = true;
        target.append(matches);
      }
      const sources = [element("p", purposeStatus[item.purpose_status]),
        ...item.purpose_evidence.map(purposeSource)];
      const personal = item.purpose_evidence.find((source) => source.kind === "confirmed" && source.entry_id === item.id);
      const editor = element("textarea", null, "purpose-editor");
      editor.setAttribute("aria-label", "确认用途");
      editor.maxLength = 720;
      editor.rows = 3;
      editor.value = personal?.text ?? "";
      editor.placeholder = "填写自己确认的用途";
      const savePurpose = async (value) => {
        const {ok} = await dailyAction("confirm-purpose", {key: item.key, text: value});
        if (ok && dialog.open) await openDetails({...entry, purpose_hits: []});
      };
      sources.push(editor, button("保存用途确认", () => savePurpose(editor.value)));
      if (personal) sources.push(button("撤回用途确认", () => savePurpose("")));
      if (!["archive", "resource"].includes(item.kind)) {
        sources.push(button("读取首选位置的说明", async () => {
          const {ok, result} = await dailyAction("describe-location", {key: item.key}, false);
          if (ok) showText("本机用途说明", result);
        }));
      }
      const purpose = section("用途与来源", sources);
      purpose.open = true;
      target.append(purpose);
      for (const [title, rows, format] of [
        ["子项目", item.children, (row) => `#${row.id} ${row.name} · ${row.path}`],
        ["入口", item.launchers, (row) => [row.label, row.path, row.target, row.arguments, row.cwd, row.review]
          .filter(Boolean).join(" · ")],
        ["原始记录", item.records, (row) => `#${row.id} ${row.name} · ${row.path}`],
      ]) {
        if (rows.length) {
          const detail = section(title, rows.map((row) => element("p", format(row), "path-value")));
          detail.open = true;
          target.append(detail);
        }
      }
    } catch (error) {
      if (dialog.open) target.replaceChildren(element("p", error.message));
    }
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

  function showGroupDetails(entry, inspector, heading, legacyLaunch) {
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
      if (legacyLaunch) {
        legacyLaunch.disabled = !item.legacy_launch_available || Boolean(item.legacy_launch_issue);
        legacyLaunch.title = item.legacy_launch_issue;
      }
      inspector.querySelector("[data-purpose-status]").textContent = purposeStatus[item.purpose_status];
      if (item.entry_review) {
        const review = [element("p", item.entry_review)];
        if (item.can_verify_entry) {
          review.push(button("我已核对入口位置", () => inventoryAction("verify-entry", {id: item.id})));
        }
        const details = section("入口复核", review);
        details.open = true;
        inspector.append(details);
      }
      if (item.reason) {
        const parent = element("select");
        parent.setAttribute("aria-label", "选择父项");
        parent.append(new Option("选择父项", ""), ...data.items.filter((group) => group.reason && group.key !== item.key)
          .map((group) => new Option(group.name, group.key)));
        const kind = element("select");
        kind.setAttribute("aria-label", "修正项目类型");
        kind.append(...Object.entries(data.kinds).map(([key, name]) => new Option(name, key)));
        kind.value = item.kind;
        inspector.append(section("调整归属与类型", [
          parent, button("归入所选父项", () => {
            if (parent.value) inventoryAction("reparent", {key: item.key, value: parent.value});
          }),
          button("作为独立项目", () => inventoryAction("independent", {key: item.key})),
          kind, button("保存类型修正", () => inventoryAction("classify", {key: item.key, value: kind.value})),
        ]));
      }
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
      const launches = item.launchers.map((link, index) => {
        const line = element("div", null, "item-line");
        const launch = button(`启动 ${link.label}`, () => inventoryAction("launch", {key: item.key, path: link.path}));
        launch.disabled = Boolean(link.needs_review || link.review);
        if (!index && !launch.disabled) launch.classList.add("primary");
        line.append(launch, element("small", `目标 · ${link.target}`, "path-value"),
          element("small", `参数 · ${link.arguments || "无"}`, "path-value"),
          element("small", `工作目录 · ${link.cwd}`, "path-value"));
        if (link.review || link.needs_review) {
          line.append(element("small", link.review || "请先更新系统快捷方式，再复扫确认。", "muted"));
        }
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
      if (!["archive", "resource"].includes(item.kind)) {
        const work = item.work_actions.map((action) => {
          const row = element("div", null, "item-line");
          const launch = button(`启动 ${action.name}`, () => dailyAction("run-work", {key: item.key, id: action.id}, false));
          launch.disabled = Boolean(action.issue);
          row.append(launch, element("small", `程序 · ${action.program}`, "path-value"),
            element("small", `参数 · ${action.arguments.length ? JSON.stringify(action.arguments) : "无"}`, "path-value"),
            element("small", `工作目录 · ${action.effective_cwd || "不可用"}`, "path-value"),
            button("编辑此入口", () => openWork(item, action)), button("移除入口", async () => {
              if (await confirm("移除工作入口", `移除「${action.name}」？`)) dailyAction("remove-work", {key: item.key, id: action.id});
            }));
          if (action.entry_id !== item.id) row.append(element("small", `原记录 #${action.entry_id} · ${action.entry_name}`));
          if (action.issue) row.append(element("small", action.issue, "muted"));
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
        showText(action === "status" ? "Git 状态" : "本机用途说明", result);
      }
      if (action === "edit" || action === "remove") await refresh(action === "remove" ? null : id);
      if (success) notify(success);
    } catch (error) {
      showError(error);
    }
  }

  function showText(title, text) {
    get("text-title").textContent = title;
    get("text-content").textContent = text;
    get("text-dialog").showModal();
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

  const storageCategories = {files: "条目内其他文件", models: "模型", archives: "归档", environment: "运行环境",
    personal: "可能的输出与个人成果", nested: "其他已登记条目", shared: "共享或正在使用"};
  const pathStatuses = {counted: "已检查", partial: "部分已检查", ready: "可用", offline: "盘符离线", missing: "路径不存在", unreadable: "无法读取",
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
      while (active() && ["running", "canceling"].includes(state.phase)) {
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
        element("span", "已读文件的逻辑大小 · 同一硬链接只计一次", "muted"));
      content.replaceChildren(summary, ...report.locations.map((row) => reportLine(row.path,
        `${formatBytes(row.bytes)} · ${pathStatuses[row.status]}`)));
      content.append(reportLine("台账范围内仅见于该条目的逻辑大小", formatBytes(report.location_only_bytes)),
        reportLine("实际可释放空间", "未知"));
      if (Object.keys(report.categories).length) {
        const categories = section("按文件归属统计", Object.entries(report.categories)
          .map(([kind, bytes]) => reportLine(storageCategories[kind], formatBytes(bytes))));
        categories.open = true;
        content.append(categories);
      }
      const shared = report.protected.filter((row) => row.category !== "personal");
      const personal = [...report.protected.filter((row) => row.category === "personal"), ...report.user_data];
      for (const [label, rows] of [["其他项目或共享依赖", shared], ["目录外的关联", report.external],
        ["可能的个人数据", personal]]) {
        if (!rows.length) continue;
        const details = section(`${label} · ${rows.length} 项`, rows.map((row) => reportLine(row.path, row.reason)));
        details.open = true;
        content.append(details);
      }
      if (report.git.length) {
        const git = section("Git 工作树", report.git.map((row) => reportLine(row.path,
          row.status === "unknown" ? row.reason :
            `${row.branch ? row.branch + " · " : ""}已暂存 ${row.staged} · 工作树修改 ${row.worktree} · 未跟踪 ${row.untracked} · 冲突 ${row.conflicts}`)));
        git.open = true;
        content.append(git);
      }
      if (report.hardlink_count) {
        const links = section(`硬链接文件 ${report.hardlink_count} 个 · ${report.hardlinks_with_unseen_names} 个仍有名称未读到`,
          report.hardlinks.map((row) => reportLine(row.paths.join(" · "),
            `${formatBytes(row.bytes)} · 已见 ${row.observed} / ${row.link_count} 个名称`)));
        content.append(links);
      }
      if (report.coverage_count) {
        const scope = section(`未计量范围 ${report.coverage_count} 项`,
          report.coverage.map((row) => reportLine(row.path, row.reason)));
        scope.open = true;
        content.append(scope);
      }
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
    const purpose = element("div");
    const status = element("span", purposeStatus[entry.purpose_status] || "正在读取用途…");
    status.dataset.purposeStatus = "";
    purpose.append(status);
    if (entry.purpose_hits?.length) purpose.append(purposeSource(entry.purpose_hits[0]));
    detail("用途", purpose);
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
    let legacyLaunch;
    if ((!entry.reason && entry.kind === "app") || entry.command.length) {
      legacyLaunch = button("启动", () => entryAction("launch", entry.id), "button primary");
      legacyLaunch.disabled = true;
      actions.append(legacyLaunch);
    }
    if (entry.reason) {
      const open = button("打开目录", () => dailyAction("open-location", {key: entry.key}, false));
      open.disabled = true;
      availableButtons.push(open);
      actions.append(open);
    } else {
      addAvailable("打开目录", "open", "button");
    }
    actions.append(button("查看说明", () => openDetails(entry)));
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
    showGroupDetails(entry, inspector, header, legacyLaunch);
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
    const running = scanBusy();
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
    get("cancel-scan").hidden = scanState.phase !== "running";
    updateRootButtons();
  }

  function scanBusy() {
    return scanState.phase === "running" || scanState.phase === "canceling";
  }

  function updateRootButtons() {
    const disabled = scanBusy() || !rootSelection().length;
    for (const id of ["set-depth", "remove-roots", "scan-selected"]) get(id).disabled = disabled;
  }

  function openScan() {
    get("scan-error").textContent = "";
    if (scanState.phase === "review") {
      if (get("review-dialog").hidden) renderReview();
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
    if (state.phase === "canceling") return "已请求取消，正在等待扫描停止。";
    if (state.phase === "canceled") return "扫描已取消。";
    if (state.phase === "saved") {
      return `${state.organize ? "已整理" : "已登记"} ${state.added} 项。${state.reviewWarning ?? ""}${state.recovery ? " 已创建恢复点 " + state.recovery : ""}`;
    }
    if (state.phase === "empty" || state.phase === "review") {
      return `已检查 ${state.directories} 个目录 · ${state.candidates.length} 项${state.organize ? "整理建议" : "新候选"} · ${state.inaccessible} 个不可读位置`;
    }
    return "";
  }

  function updateScan(state) {
    if (state.revision < scanState.revision) return;
    scanState = state;
    get("scan-progress").textContent = scanMessage(state);
    get("status").textContent = state.phase === "running" ? `正在扫描 · ${state.directories} 个目录` : scanMessage(state);
    const coverageLabels = {failed: "读取失败", missing: "路径不存在", offline: "盘符离线",
      excluded: "已排除", depth: "超出深度", link: "跳过链接", incomplete: "未扫完"};
    const scanDetails = [...(state.errors ?? []), ...(state.coverage ?? []).map(issue =>
      `${coverageLabels[issue.status] ?? issue.status} · ${issue.path} · ${issue.reason}`)];
    if (state.coverageCount > (state.coverage?.length ?? 0)) {
      scanDetails.push(`共 ${state.coverageCount} 个范围说明，窗口仅显示前 ${state.coverage.length} 项。`);
    }
    get("scan-errors").hidden = !scanDetails.length;
    get("scan-errors").querySelector("pre").textContent = scanDetails.join("\n");
    if (state.phase === "error") showError(new Error(state.error), get("scan-dialog").open ? "scan-error" : undefined);
    if (state.phase === "review" && state.preview !== pausedReview) renderReview();
    if (state.phase !== "running") renderRoots();
  }

  async function pollScan() {
    clearTimeout(scanTimer);
    try {
      updateScan(await api("scan"));
      if (scanBusy()) scanTimer = setTimeout(pollScan, 300);
    } catch (error) {
      showError(error, get("scan-dialog").open ? "scan-error" : undefined);
    }
  }

  async function startScan(paths, organize = false, droppedRoot) {
    get("scan-error").textContent = "";
    try {
      updateScan(await api("scan/start", {paths, organize, droppedRoot, profile: get("scan-profile").value}));
      renderRoots();
      await pollScan();
    } catch (error) {
      showError(error, "scan-error");
    }
  }

  function showReviewWorkspace(show) {
    get("review-dialog").hidden = !show;
    for (const id of ["catalog-topbar", "categories", "catalog-workspace"]) get(id).hidden = show;
    get("discoveries").setAttribute("aria-pressed", String(show));
    for (const node of get("views").querySelectorAll("[data-view]")) {
      node.setAttribute("aria-pressed", String(!show && node.dataset.view === view && !locationFilter));
    }
    if (show && get("scan-dialog").open) get("scan-dialog").close();
  }

  function reviewDrive(path) {
    return path.match(/^[a-z]:|^\\\\[^\\]+\\[^\\]+/i)?.[0].toUpperCase() ?? "";
  }

  function setReviewOptions(control, options, label) {
    const selected = control.value;
    control.replaceChildren(new Option(label, "all"), ...options);
    if ([...control.options].some((option) => option.value === selected)) control.value = selected;
  }

  function reviewCanRecommend(item) {
    return !item.uncertain && !item.blocked && !ignored.has(item.index) &&
      !reviewSelection.has(item.index) && !reviewManualExclusions.has(item.index);
  }

  function renderReview() {
    clearTimeout(reviewSearchTimer);
    reviewFilterPending = false;
    const newPreview = reviewToken !== scanState.preview;
    if (newPreview) {
      reviewToken = scanState.preview;
      reviewPage = 0;
      reviewActive = null;
      exclusionPage = 1;
      reviewSelection.clear();
      reviewManualExclusions.clear();
      ignored.clear();
      if (!scanState.batchSaved) {
        for (const id of ["review-query", "exclusion-query"]) get(id).value = "";
        for (const id of ["review-filter", "review-kind", "review-location"]) get(id).value = "all";
      } else if (["selected", "kept"].includes(get("review-filter").value)) {
        get("review-filter").value = "all";
      }
      reviewNames = new Map([...data.items, ...scanState.candidates].map((item) => [item.key, item.name]));
      reviewEntries = scanState.candidates.map((item) => {
        const drive = reviewDrive(item.path);
        const search = [item.name, item.path, item.evidence, item.blocked, reviewNames.get(item.parent)]
          .join(" ").toLocaleLowerCase();
        return {item, drive, search};
      }).sort(({item: a}, {item: b}) => Number(b.uncertain) - Number(a.uncertain)
        || (reviewNames.get(a.parent) ?? "").localeCompare(reviewNames.get(b.parent) ?? "") || a.name.localeCompare(b.name));
      const kinds = [...new Set(reviewEntries.map(({item}) => item.kind))];
      setReviewOptions(get("review-kind"), kinds.map((kind) => new Option(data.kinds[kind] ?? kind, kind)), "全部类型");
      const drives = [...new Set(reviewEntries.map(({drive}) => drive).filter(Boolean))].sort();
      setReviewOptions(get("review-location"), drives.map((drive) => new Option(drive, drive)), "所有盘符");
      get("review-title").textContent = scanState.organize ? "旧台账整理" : "发现中心";
      get("review-error").textContent = "";
      renderReviewNotes();
    }
    const words = get("review-query").value.trim().toLocaleLowerCase().split(/\s+/).filter(Boolean);
    const filter = get("review-filter").value;
    const drive = get("review-location").value;
    const kind = get("review-kind").value;
    reviewMatches = reviewEntries.filter(({item, drive: location, search}) =>
      (drive === "all" || location === drive) && (kind === "all" || item.kind === kind) &&
      (filter === "all" || filter === "recommended" && !item.uncertain && !item.blocked && !ignored.has(item.index)
        || filter === "uncertain" && item.uncertain || filter === "selected" && reviewSelection.has(item.index)
        || filter === "kept" && ignored.has(item.index)) && words.every((word) => search.includes(word))
    ).map(({item}) => item);
    const size = Number(get("review-size").value);
    const pages = Math.max(1, Math.ceil(reviewMatches.length / size));
    reviewPage = Math.max(0, Math.min(reviewPage, pages - 1));
    reviewVisibleRows = reviewMatches.slice(reviewPage * size, (reviewPage + 1) * size);
    get("review-page").textContent = (reviewPage + 1) + " / " + pages + " · " + reviewMatches.length + " 条匹配";
    get("review-jump").max = pages;
    get("review-jump").value = reviewPage + 1;
    get("review-prev").disabled = reviewPage === 0;
    get("review-next").disabled = reviewPage >= pages - 1;
    get("review-empty").hidden = Boolean(reviewVisibleRows.length);
    const rows = document.createDocumentFragment();
    for (const item of reviewVisibleRows) {
      const row = element("tr");
      row.dataset.uncertain = item.uncertain;
      row.dataset.index = item.index;
      const check = element("input");
      check.type = "checkbox";
      check.value = item.index;
      check.checked = reviewSelection.has(item.index);
      check.disabled = Boolean(item.blocked) || ignored.has(item.index);
      check.setAttribute("aria-label", "登记 " + item.name);
      check.addEventListener("change", () => {
        if (check.checked) {
          reviewSelection.add(item.index);
          reviewManualExclusions.delete(item.index);
        } else {
          reviewSelection.delete(item.index);
          reviewManualExclusions.add(item.index);
        }
        if (filter === "selected") renderReview();
        else updateReviewCount();
      });
      const actions = element("div", null, "review-actions");
      actions.append(check);
      if (!item.blocked) {
        const label = item.update ? "保留当前判断" : scanState.organize ? "保留独立" : "忽略";
        const ignore = button(ignored.has(item.index) ? "取消" + label : label, () => {
          if (ignored.delete(item.index)) {
            ignore.textContent = label;
            check.disabled = false;
          } else {
            ignored.add(item.index);
            reviewSelection.delete(item.index);
            ignore.textContent = "取消" + label;
            check.checked = false;
            check.disabled = true;
          }
          if (filter !== "all" && filter !== "uncertain") renderReview();
          else updateReviewCount();
        }, "review-keep");
        actions.append(ignore);
      }
      cell(row, actions);
      const name = button(item.name, () => focusReview(item), "review-name");
      name.setAttribute("aria-pressed", "false");
      const details = element("div");
      details.append(name, element("p", item.path, "review-row-path"));
      cell(row, details);
      const status = element("div", item.blocked ? "受保护" : item.uncertain ? "需核对" : "推荐", "review-row-status");
      status.append(kindBadge(item.kind));
      cell(row, status);
      rows.append(row);
    }
    get("candidates").replaceChildren(rows);
    focusReview(reviewVisibleRows.find((item) => item.index === reviewActive) ?? reviewVisibleRows[0]);
    updateReviewCount();
    showReviewWorkspace(true);
    if (newPreview && get("review-excluded").open && scanState.excludedCount) void renderExclusions();
  }

  function focusReview(item) {
    reviewActive = item?.index ?? null;
    for (const row of get("candidates").rows) {
      const active = Number(row.dataset.index) === reviewActive;
      row.classList.toggle("review-current", active);
      row.querySelector(".review-name").setAttribute("aria-pressed", String(active));
    }
    const detail = get("review-detail");
    if (!item) {
      detail.replaceChildren(element("p", "选择候选后可查看完整路径与识别依据。", "muted"));
      return;
    }
    const heading = element("h2", item.name);
    const path = element("p", item.path, "path-value review-full-path");
    const copy = button("复制完整路径", async () => {
      try {
        await navigator.clipboard.writeText(item.path);
        notify("已复制路径。");
      } catch (error) {
        showError(error);
      }
    });
    const nodes = [heading, kindBadge(item.kind), element("p", "完整路径", "muted"), path, copy];
    if (reviewNames.has(item.parent)) nodes.push(element("p", "所属项目 " + reviewNames.get(item.parent), "group-parent"));
    nodes.push(reviewEvidence(item, reviewNames));
    detail.replaceChildren(...nodes);
    detail.scrollTop = 0;
  }

  function reviewEvidence(item, names) {
    const deliveries = {installed: "系统安装", official_portable: "官方便携版", third_party_package: "第三方预配置",
      configured_suite: "统一配置的合集", self_deployed: "源码自行部署", standalone_tool: "独立工具",
      learning_collection: "学习资料集合", unknown: "交付来源未核实"};
    const roles = {update: "更新", uninstall: "卸载", repair: "修复", maintenance: "维护", install: "安装", diagnostic: "诊断"};
    const evidence = element("div", null, "review-evidence");
    const label = {group: "归组", merge: "合并位置", hide: "移出台账", update: "更新分组", review: "待核对"};
    evidence.append(element("span", [!item.uncertain && "推荐", label[item.action] ?? (item.update ? "复扫更新" : null), item.evidence]
      .filter(Boolean).join(" · ")));
    if (item.blocked && item.blocked !== item.evidence) {
      evidence.append(element("div", item.blocked, "item-line"));
    }
    if (item.canUnignore) {
      evidence.append(button("解除旧忽略并重新扫描", async () => {
        if (await inventoryAction("unignore", {key: item.path})) await finishReview("discard");
      }));
    }
    if (item.requires) {
      evidence.append(element("div", `同时确认父项 ${names.get(item.requires) ?? item.requires}`, "item-line"));
    }
    if (item.review.length) {
      const fieldLabels = {reason: "识别依据", publisher: "发布者", launchers: "入口",
        members: "成员", directory_owner: "目录归属", owner: "所属分组", hidden: "台账可见性"};
      const records = item.review.map((record) => {
        const {kind, parent, ...other} = record.fields;
        const description = [
          kind && `类型 ${data.kinds[kind.before] ?? kind.before} → ${data.kinds[kind.after] ?? kind.after}`,
          parent && `父项 ${names.get(parent.before) ?? parent.before ?? "无"} → ${names.get(parent.after) ?? parent.after ?? "无"}`,
          ...Object.keys(other).map((field) => fieldLabels[field] ?? field),
        ].filter(Boolean).join("、");
        const detail = section(`#${record.id} ${record.name} · ${record.outcome}`, [
          element("div", `原位置 ${record.path}`, "item-line"),
        ]);
        if (record.destination) detail.append(element("div", `去向 ${record.destination}`, "item-line"));
        if (description) detail.append(element("div", `影响 ${description}`, "item-line"));
        return detail;
      });
      evidence.append(section(`核对 ${records.length} 个旧编号`, records));
    }
    const contained = [...item.members, ...item.launchers].map((member) =>
      element("div", [member.name || member.label, member.path, member.reason].filter(Boolean).join(" · "), "item-line"));
    if (contained.length) evidence.append(section(`${contained.length} 个成员或入口`, contained));
    const recognition = scanState.recognition?.objects[item.key];
    if (recognition) {
      evidence.append(element("div", deliveries[recognition.delivery] ?? recognition.delivery, "item-line"));
      const details = [
        ...recognition.deliveryEvidence.map((path) => element("div", path, "item-line")),
        ...recognition.entries.filter((entry) => entry.role !== "daily").map((entry) =>
          element("div", [roles[entry.role] ?? entry.role, entry.path, entry.reason].join(" · "), "item-line")),
        ...(scanState.recognition?.references ?? []).filter((ref) => ref.owner === item.key || ref.consumers.includes(item.key)).map((ref) => element("div",
          [ref.shared ? "共享引用" : "资源引用", ref.path, ref.consumers.map((key) => names.get(key) ?? key).join("、")]
            .join(" · "), "item-line")),
      ];
      if (details.length) evidence.append(section("交付、维护入口与引用依据", details));
    }
    if (item.canonical) evidence.append(element("div", "合并到 " + item.canonical, "group-parent"));
    return evidence;
  }

  function renderReviewNotes() {
    const counts = scanState.recognition?.counts;
    const pending = scanState.candidates.filter((item) => item.uncertain).length;
    get("review-summary").textContent = [
      scanState.batchSaved && `已保存本批 ${scanState.added} 项`,
      counts && `识别 ${counts.main} 个主项、${counts.children} 个子项目、${counts.review} 个识别待确认项`,
      `${scanState.candidates.length} 条${scanState.organize ? "整理建议" : "待审阅候选"}，其中 ${pending} 条需人工核对`,
    ].filter(Boolean).join(" · ");
    get("review-excluded").hidden = !scanState.excludedCount;
    get("review-excluded").querySelector("summary").textContent = `查看排除依据（${scanState.excludedCount}）`;
    const changes = get("scan-changes");
    const status = {first: "首次扫描", new: "新发现", updated: "程序或入口变更", moved: "可能移动",
      missing: "路径失效", offline: "盘符离线", unreadable: "无法读取",
      incomplete: "范围未扫完整，未更新基线", reused: "路径复用待核对",
      ambiguous: "多个可能对应位置", rule_review: "识别规则版本已变化"};
    changes.hidden = !scanState.changes.length;
    changes.open = Boolean(scanState.changes.length);
    const visibleChanges = scanState.changes.slice(0, 100).map((item) =>
      element("div", [status[item.kind], item.before, item.path, ...(item.candidates ?? [])].filter(Boolean).join(" · "), "item-line"));
    if (scanState.changes.length > visibleChanges.length) {
      visibleChanges.unshift(element("p", "共 " + scanState.changes.length + " 条变化，展示前 100 条。其余候选可在列表搜索。", "muted"));
    }
    changes.querySelector("div").replaceChildren(...visibleChanges);
  }

  async function renderExclusions() {
    const serial = ++exclusionRequest;
    const preview = scanState.preview;
    const text = get("review-excluded").querySelector("pre");
    try {
      const result = await api("review-exclusions", {preview, page: exclusionPage, query: get("exclusion-query").value});
      if (serial !== exclusionRequest || preview !== scanState.preview) return;
      exclusionPage = result.page;
      get("exclusion-page").textContent = `${result.page} / ${result.pages} · ${result.total} 条匹配`;
      get("exclusion-prev").disabled = result.page === 1;
      get("exclusion-next").disabled = result.page >= result.pages;
      text.textContent = result.items.map((item) => [item.path, item.reason, ...item.active].join(" · ")).join("\n");
    } catch (error) {
      if (serial === exclusionRequest && preview === scanState.preview) text.textContent = error.message;
    }
  }

  function updateReviewCount() {
    const count = reviewSelection.size;
    const label = scanState.organize ? "确认整理" : count || ignored.size ? "登记所选" : "记录本次扫描";
    const here = get("candidates").querySelectorAll("input:checked").length;
    const pageRemaining = reviewVisibleRows.filter(reviewCanRecommend).length;
    const pageHasRecommended = reviewVisibleRows.some((item) => !item.uncertain && !item.blocked && !ignored.has(item.index));
    const allRemaining = reviewMatches.filter(reviewCanRecommend).length;
    const select = get("reset-review");
    select.disabled = reviewFilterPending || !pageRemaining;
    select.textContent = pageRemaining ? "勾选本页推荐（" + pageRemaining + "）" :
      pageHasRecommended ? "本页推荐已选完" : "本页无可选推荐";
    const bulk = get("bulk-review");
    bulk.disabled = reviewFilterPending || !allRemaining;
    bulk.textContent = allRemaining ? "勾选筛选内推荐（" + allRemaining + "）" : "筛选内无剩余推荐";
    const inFilter = reviewMatches.reduce((total, item) => total + Number(reviewSelection.has(item.index)), 0);
    const elsewhere = count - here;
    get("review-selection-summary").textContent = [
      "已勾选 " + count + " 条",
      elsewhere ? "其他页 " + elsewhere + " 条" : "",
      count > inFilter ? "其中 " + (count - inFilter) + " 条不在当前筛选范围" : "",
      ignored.size ? "保留或忽略 " + ignored.size + " 条" : "",
    ].filter(Boolean).join(" · ");
    get("save-review").textContent = label + (count ? "（" + count + "，其他页 " + elsewhere + "）" : "");
    get("save-review").disabled = reviewFilterPending || reviewSaving || (!count && !ignored.size &&
      (!scanState.canRecord || scanState.candidates.some((item) => !item.blocked)));
  }

  function reviewSelectionMask() {
    const bytes = new Uint8Array(Math.ceil(scanState.candidates.length / 8));
    for (const index of reviewSelection) bytes[index >> 3] |= 1 << (index & 7);
    const chunks = [];
    for (let start = 0; start < bytes.length; start += 4096) {
      chunks.push(String.fromCharCode(...bytes.subarray(start, start + 4096)));
    }
    return btoa(chunks.join(""));
  }

  async function finishReview(action) {
    if (reviewFilterPending || reviewSaving) return;
    reviewSaving = true;
    get("review-dialog").inert = true;
    get("review-error").textContent = "";
    get("save-review").disabled = true;
    try {
      const state = await api(`scan/${action}`, {selectedMask: reviewSelectionMask(), preview: scanState.preview,
        ignored: [...ignored], continueReview: true});
      if (state.phase !== "review") showReviewWorkspace(false);
      updateScan(state);
      if (action === "save") {
        if (get("scan-dialog").open) get("scan-dialog").close();
        await refresh();
        notify(state.batchSaved ? `已保存本批 ${state.added} 项，剩余 ${state.candidates.length} 条。` : scanMessage(state));
      }
    } catch (error) {
      showError(error, "review-error");
    } finally {
      reviewSaving = false;
      get("review-dialog").inert = false;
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
    node.addEventListener("click", () => {
      const dialog = node.closest("dialog");
      if (dialog.id === "storage-dialog") closeStorage();
      dialog.close();
    });
  }
  get("views").addEventListener("click", (event) => {
    const node = event.target.closest("[data-view]");
    if (node) changeView(node.dataset.view, "");
  });
  get("search").addEventListener("input", () => {
    selected = null;
    page = 0;
    renderSerial++;
    clearTimeout(searchTimer);
    searchTimer = setTimeout(render, 100);
  });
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
  get("storage-dialog").addEventListener("cancel", closeStorage);
  window.addEventListener("pagehide", () => {
    closeStorage();
    if (data?.browserFallback) api("detach", {}, {keepalive: true}).catch(() => {});
  });
  window.addEventListener("lpm-drop", async ({detail: paths}) => {
    try {
      const items = await api("action", {action: "inspect-drop", paths});
      const rows = items.map((item) => {
        const row = element("div", null, "item-line");
        const next = button(item.directory ? "扫描预览" : "核对登记", () => {
          get("organize-tools").close();
          if (item.directory) {
            openScan();
            startScan([], false, item.path);
          } else {
            openEditor();
            get("input-kind").value = "app";
            get("entry-path").value = item.path;
            get("entry-name").value = item.name;
          }
        });
        next.disabled = !item.available;
        row.append(element("span", item.path, "path-value"), next);
        return row;
      });
      openOrganizer("拖入的文件与文件夹", rows);
    } catch (error) {
      showError(error);
    }
  });
  get("maintain").addEventListener("click", () => {
    get("active-data-dir").textContent = `当前台账目录 ${data.dataDir ?? ""}`;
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
      updateScan(await api("scan/cancel", {task: scanState.task}));
      if (scanBusy()) pollScan();
    } catch (error) {
      showError(error, "scan-error");
    }
  });
  get("candidates").addEventListener("change", updateReviewCount);
  function selectRecommendations(items) {
    for (const item of items) {
      if (reviewCanRecommend(item)) reviewSelection.add(item.index);
    }
    for (const checkbox of get("candidates").querySelectorAll("input")) {
      checkbox.checked = reviewSelection.has(Number(checkbox.value));
    }
    updateReviewCount();
  }

  get("reset-review").addEventListener("click", () => selectRecommendations(reviewVisibleRows));
  get("bulk-review").addEventListener("click", () => selectRecommendations(reviewMatches));
  get("save-review").addEventListener("click", () => finishReview("save"));
  get("discard-review").addEventListener("click", () => finishReview("discard"));
  const pauseReview = () => {
    clearTimeout(reviewSearchTimer);
    reviewFilterPending = false;
    pausedReview = scanState.preview;
    showReviewWorkspace(false);
    if (get("scan-dialog").open) get("scan-dialog").close();
  };
  get("pause-review").addEventListener("click", pauseReview);

  get("discoveries").addEventListener("click", () => {
    pausedReview = null;
    if (scanState.phase === "review" || scanState.phase === "empty" && scanState.excludedCount) renderReview();
    else openScan();
  });
  function resetReviewFilter() {
    clearTimeout(reviewSearchTimer);
    reviewPage = 0;
    get("review-scroll").scrollTop = 0;
    renderReview();
  }
  get("review-query").addEventListener("input", () => {
    clearTimeout(reviewSearchTimer);
    reviewFilterPending = true;
    updateReviewCount();
    reviewSearchTimer = setTimeout(() => {
      if (!get("review-dialog").hidden) resetReviewFilter();
    }, 140);
  });
  for (const id of ["review-filter", "review-kind", "review-location", "review-size"]) {
    get(id).addEventListener("change", resetReviewFilter);
  }
  get("review-jump-form").addEventListener("submit", (event) => {
    event.preventDefault();
    reviewPage = Number(get("review-jump").value) - 1;
    renderReview();
    get("review-scroll").scrollTop = 0;
  });
  for (const [id, delta] of [["review-prev", -1], ["review-next", 1]]) {
    get(id).addEventListener("click", () => {
      reviewPage += delta;
      renderReview();
      get("review-scroll").scrollTop = 0;
    });
  }
  get("review-excluded").addEventListener("toggle", (event) => {
    if (event.currentTarget.open) void renderExclusions();
  });
  get("exclusion-form").addEventListener("submit", (event) => { event.preventDefault(); exclusionPage = 1; void renderExclusions(); });
  for (const [id, delta] of [["exclusion-prev", -1], ["exclusion-next", 1]]) {
    get(id).addEventListener("click", () => { exclusionPage += delta; void renderExclusions(); });
  }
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
    if (scanBusy() && !await confirm("退出盘点", "退出时会停止当前扫描，已启动的项目继续运行。")) return;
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

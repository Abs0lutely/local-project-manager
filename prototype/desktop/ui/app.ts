declare global {
  interface Window {
    __TAURI__: {core: {invoke<T>(action: string, args: object): Promise<T>}};
  }
}

type Source = {kind: "local" | "confirmed" | "note"; label: string; text: string; path: string; entry_id?: number};
type Item = {id: number; key: string; name: string; kind: string; path: string; purpose: string; purpose_hits: Source[];
  childCount: number; parentName: string; context: boolean; pinned: boolean};
type LibraryResult = {rows: Item[]; counts: {main: number; children: number; records: number; groupedRows: number};
  rowCount: number; page: number; pages: number; drives: string[]};
type Detail = Pick<Item, "id" | "name" | "kind" | "path"> & {
  reason?: string; purpose_status: "local" | "confirmed" | "unknown"; purpose_evidence: Source[];
  launchers?: {label: string; path: string}[];
  ancestors: {name: string}[]; children: {id: number; name: string}[];
};
type Task = {
  id: number; task: "scan" | "space"; phase: "running" | "canceling" | "canceled" | "ready" | "error";
  directories?: number; path?: string; error?: string;
  result?: {counts?: {main: number; children: number; review: number};
    candidates?: {name: string; path: string; reason: string}[];
    coverage?: {path: string; reason: string}[]; bytes?: number;
    coverage_count?: number; hardlink_count?: number; location_only_bytes?: number;
    categories?: Record<string, number>; git?: {path: string; status: string; reason?: string;
      staged: number; worktree: number; untracked: number; conflicts: number}[]};
};

const form = document.querySelector<HTMLFormElement>("#search-form")!;
const query = document.querySelector<HTMLInputElement>("#query")!;
const searchButton = document.querySelector<HTMLButtonElement>("#search")!;
const items = document.querySelector("#items")!;
const searchStatus = document.querySelector("#search-result")!;
const librarySummary = document.querySelector("#library-summary")!;
const kindFilter = document.querySelector<HTMLSelectElement>("#kind")!;
const driveFilter = document.querySelector<HTMLSelectElement>("#drive")!;
const prev = document.querySelector<HTMLButtonElement>("#library-prev")!;
const next = document.querySelector<HTMLButtonElement>("#library-next")!;
const pageText = document.querySelector("#library-page")!;
const detail = document.querySelector<HTMLElement>("#details")!;
const detailTitle = document.querySelector("#detail-title")!;
const space = document.querySelector<HTMLButtonElement>("#space")!;
const scan = document.querySelector<HTMLButtonElement>("#scan")!;
const cancel = document.querySelector<HTMLButtonElement>("#cancel")!;
const taskStatus = document.querySelector<HTMLElement>("#task-status")!;
const taskResults = document.querySelector("#task-results")!;
let selected = "";
let current: Task | undefined;
const spaceCategories: Record<string, string> = {files: "条目内其他文件", models: "模型", archives: "归档",
  environment: "运行环境", personal: "可能的输出与个人成果", nested: "其他已登记条目", shared: "共享或正在使用"};
let starting = false;
let searchSerial = 0;
let page = 1;
const expanded = new Set<string>();

function call<T>(request: object) {
  return window.__TAURI__.core.invoke<T>("core_request", {request});
}

function node(tag: string, text: string) {
  const el = document.createElement(tag);
  el.textContent = text;
  return el;
}

async function search() {
  const serial = ++searchSerial;
  try {
    const result = await call<LibraryResult>({action: "library", filters: {query: query.value, page,
      expanded: [...expanded], kind: kindFilter.value, location: driveFilter.value}});
    if (serial !== searchSerial) return;
    const drive = driveFilter.value;
    driveFilter.replaceChildren(new Option("全部", ""), ...result.drives.map((value) => new Option(value, value)));
    driveFilter.value = drive;
    page = result.page;
    prev.disabled = page <= 1;
    next.disabled = page >= result.pages;
    pageText.textContent = `${page} / ${result.pages}`;
    items.replaceChildren(...result.rows.map((item) => {
      const li = document.createElement("li");
      li.dataset.key = item.key;
      li.dataset.context = String(item.context);
      if (item.childCount) {
        const toggle = node("button", expanded.has(item.key) ? "▾" : "▸");
        toggle.setAttribute("aria-expanded", String(expanded.has(item.key)));
        toggle.setAttribute("aria-label", "展开或折叠子项目");
        toggle.addEventListener("click", () => {
          if (!expanded.delete(item.key)) expanded.add(item.key);
          void search();
        });
        li.append(toggle);
      }
      const button = node("button", item.name);
      button.className = "result-item";
      button.setAttribute("aria-pressed", String(selected === item.key));
      button.append(node("small", [`#${item.id}`, item.parentName, item.pinned ? "置顶" : "",
        item.context ? "所属主项" : ""].filter(Boolean).join(" · ")));
      const hit = item.purpose_hits[0];
      button.append(node("small", hit ? `${hit.label} · ${hit.text}` : item.purpose || item.path));
      button.addEventListener("click", () => select(item.key, button));
      li.append(button);
      return li;
    }));
    searchStatus.textContent = `${result.counts.main} 个主项 · ${result.counts.children} 个子项目`;
    librarySummary.textContent = `${result.rowCount} 行 · ${result.counts.groupedRows} 条分组视图记录 · ${result.counts.records} 个原编号`;
    document.body.dataset.ready = "true";
    query.disabled = searchButton.disabled = scan.disabled = false;
  } catch (error) {
    if (serial === searchSerial) searchStatus.textContent = String(error);
  }
}

async function select(key: string, button: HTMLElement) {
  selected = key;
  space.disabled = true;
  items.querySelector('[aria-pressed="true"]')?.setAttribute("aria-pressed", "false");
  button.setAttribute("aria-pressed", "true");
  try {
    const result = await call<Detail>({action: "detail", key});
    if (selected !== key) return;
    detailTitle.textContent = result.name;
    const status = {confirmed: "用户已确认用途", local: "有本机用途说明", unknown: "用途未知"};
    detail.replaceChildren(node("p", result.path), node("p", result.reason || ""),
      node("small", [`原编号 #${result.id}`, ...result.ancestors.map((parent) => parent.name)].join(" · ")),
      node("p", status[result.purpose_status]),
      ...result.purpose_evidence.map((source) => node("p", [
        source.kind === "local" ? `本机说明 · ${source.label}` : source.label,
        source.path || (source.entry_id ? `原记录 #${source.entry_id}` : ""), source.text,
      ].filter(Boolean).join(" · "))),
      ...result.children.map((child) => node("small", `子项目 #${child.id} · ${child.name}`)),
      ...(result.launchers ?? []).map((link) => node("small", `${link.label} · ${link.path}`)));
    detail.dataset.key = key;
    space.disabled = starting || busy();
  } catch (error) {
    if (selected === key) detail.replaceChildren(node("p", String(error)));
  }
}

function busy() {
  return current?.phase === "running" || current?.phase === "canceling";
}

function render(task: Task) {
  current = task;
  taskStatus.dataset.phase = task.phase;
  scan.disabled = busy();
  space.disabled = !selected || busy();
  cancel.disabled = task.phase !== "running";
  const titles = {running: "正在读取", canceling: "正在停止读取", canceled: "已取消", ready: "预览完成", error: "预览失败"};
  taskStatus.textContent = [titles[task.phase], task.directories === undefined ? "" : `${task.directories} 个目录`,
    task.path, task.error].filter(Boolean).join(" · ");
  if (task.result) {
    const counts = task.result.counts;
    taskResults.replaceChildren(...(counts
      ? [node("li", `${counts.main} 个主项 · ${counts.children} 个子项目 · ${counts.review} 个待核对`),
        ...(task.result.candidates ?? []).map((item) => node("li", `${item.name} · ${item.path} · ${item.reason}`)),
        ...(task.result.coverage ?? []).map((issue) => node("li", `${issue.path} · ${issue.reason}`))]
      : [node("li", `${(task.result.bytes ?? 0).toLocaleString()} 字节逻辑大小 · 实际可释放空间未知`),
        node("li", `台账范围内仅见于该条目 · ${(task.result.location_only_bytes ?? 0).toLocaleString()} 字节`),
        ...Object.entries(task.result.categories ?? {}).map(([kind, bytes]) =>
          node("li", `${spaceCategories[kind]} · ${bytes.toLocaleString()} 字节`)),
        node("li", `硬链接文件 ${task.result.hardlink_count ?? 0} 个 · 未计量范围 ${task.result.coverage_count ?? 0} 项`),
        ...(task.result.coverage ?? []).map((issue) => node("li", `${issue.path} · ${issue.reason}`)),
        ...(task.result.git ?? []).map((tree) => node("li", `Git · ${tree.path} · ${tree.reason ??
          `已暂存 ${tree.staged} · 工作树修改 ${tree.worktree} · 未跟踪 ${tree.untracked} · 冲突 ${tree.conflicts}`}`))]));
  }
}

async function poll(id: number) {
  while (current?.id === id && busy()) {
    await new Promise((resolve) => setTimeout(resolve, 120));
    const update = await call<Task>({action: "status", id});
    if (current?.id !== id || !busy()) return;
    if (current.phase === "canceling" && update.phase === "running") continue;
    render(update);
  }
}

async function start(action: "scan" | "space") {
  if (starting || busy()) return;
  starting = true;
  scan.disabled = space.disabled = true;
  taskStatus.dataset.phase = "starting";
  taskStatus.textContent = "正在启动预览";
  taskResults.replaceChildren();
  try {
    const task = await call<Task>({action, key: selected});
    render(task);
    starting = false;
    await poll(task.id);
  } catch (error) {
    render({id: current?.id ?? 0, task: action, phase: "error", error: String(error)});
  } finally {
    starting = false;
  }
}

form.addEventListener("submit", (event) => { event.preventDefault(); page = 1; void search(); });
for (const filter of [kindFilter, driveFilter]) {
  filter.addEventListener("change", () => { page = 1; void search(); });
}
prev.addEventListener("click", () => { page -= 1; void search(); });
next.addEventListener("click", () => { page += 1; void search(); });
scan.addEventListener("click", () => void start("scan"));
space.addEventListener("click", () => void start("space"));
cancel.addEventListener("click", async () => {
  if (!current || current.phase !== "running") return;
  const id = current.id;
  render({...current, phase: "canceling"});
  try {
    const update = await call<Task>({action: "cancel", id});
    if (current.id === id && busy()) render(update);
  } catch (error) {
    if (current.id === id) render({...current, phase: "error", error: String(error)});
  }
});
void search();
export {};

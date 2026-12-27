import { invoke, isTauri } from "@tauri-apps/api/core";
import "./volumePreview.css";

// This isolated entry can save only when the native host explicitly binds
// an existing qualification catalogue. The renderer never supplies its path.
const kinds = {
  fixed: "固定磁盘", removable: "可移动磁盘", optical: "光驱", ram_disk: "内存盘",
  network: "网络磁盘", unknown: "未知类型", no_root: "无根目录",
} as const;
const reasons = {
  network: "网络位置未探测", no_media: "未插入介质", access_denied: "无访问权限",
  not_ready: "尚未就绪", reparse: "重解析点", volume_changed: "卷身份已变化",
  unavailable: "当前不可用",
} as const;
type Kind = keyof typeof kinds;
type Reason = keyof typeof reasons;
type Row = {
  letter: string; path: string; kind: Kind; available: boolean;
  default_selected: boolean; suggested_selected: boolean;
  volume_id: string | null; label: string | null; free_bytes: number | null;
  total_bytes: number | null; unavailable_reason: Reason | null;
};
type Preview = {
  supported: boolean;
  state: "ready" | "empty" | "unavailable" | "unsupported";
  reason?: "windows_volume_preview_only";
  suggested_depth: 3;
  volumes: Row[];
  provisional_save_enabled?: true;
};

function object(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}
function exact(value: Record<string, unknown>, keys: readonly string[]): boolean {
  return Object.keys(value).length === keys.length && keys.every(key => Object.hasOwn(value, key));
}
function nullableString(value: unknown): value is string | null {
  return value === null || typeof value === "string";
}
function bytes(value: unknown): value is number | null {
  return value === null || (typeof value === "number" && Number.isSafeInteger(value) && value >= 0);
}
function member<T extends object>(values: T, value: unknown): value is keyof T {
  return typeof value === "string" && Object.hasOwn(values, value);
}

const rowFields = [
  "letter", "path", "kind", "available", "default_selected", "suggested_selected",
  "volume_id", "label", "free_bytes", "total_bytes", "unavailable_reason",
];
function validRow(value: unknown): value is Row {
  if (!object(value) || !exact(value, rowFields)) return false;
  const row = value;
  if (typeof row.letter !== "string" || !/^[A-Z]$/.test(row.letter)
      || row.path !== row.letter + ":\\"
      || !member(kinds, row.kind)
      || typeof row.available !== "boolean"
      || typeof row.default_selected !== "boolean"
      || typeof row.suggested_selected !== "boolean"
      || !nullableString(row.volume_id) || !nullableString(row.label)
      || !bytes(row.free_bytes) || !bytes(row.total_bytes)
      || (row.unavailable_reason !== null && !member(reasons, row.unavailable_reason))) return false;
  if (row.suggested_selected !== (row.available && row.kind === "fixed")) return false;
  if (row.default_selected !== (row.available && (row.kind === "fixed" || row.kind === "removable"))) return false;
  if (row.available) {
    return typeof row.volume_id === "string" && row.volume_id.length > 0
      && row.unavailable_reason === null && ["fixed", "removable", "optical", "ram_disk"].includes(row.kind);
  }
  return row.unavailable_reason !== null && row.volume_id === null && row.label === null
    && row.free_bytes === null && row.total_bytes === null;
}

function validPreview(value: unknown): value is Preview {
  if (!object(value) || value.suggested_depth !== 3
      || typeof value.supported !== "boolean" || !Array.isArray(value.volumes)
      || value.volumes.length > 26 || !value.volumes.every(validRow)) return false;
  const fields = ["supported", "state", "suggested_depth", "volumes"];
  if (Object.hasOwn(value,"provisional_save_enabled")) {
    if (value.provisional_save_enabled !== true) return false;
    fields.push("provisional_save_enabled");
  }
  if (!value.supported) {
    return exact(value, [...fields, "reason"]) && value.state === "unsupported"
      && value.reason === "windows_volume_preview_only" && value.volumes.length === 0;
  }
  if (!exact(value, fields)) return false;
  if (value.volumes.some((row, i, rows) => i > 0 && rows[i - 1].letter >= row.letter)) return false;
  const expected = value.volumes.length === 0 ? "empty"
    : value.volumes.some(row => row.available) ? "ready" : "unavailable";
  return value.state === expected;
}

const button = document.querySelector<HTMLButtonElement>("#read-volumes")!;
const batchButton = document.querySelector<HTMLButtonElement>("#scan-default")!;
const batchPanel = document.querySelector<HTMLElement>("#batch-preview")!;
const batchStatus = document.querySelector<HTMLParagraphElement>("#batch-status")!;
const batchResults = document.querySelector<HTMLUListElement>("#batch-results")!;
const savedButton = document.querySelector<HTMLButtonElement>("#read-saved")!;
const savedPanel = document.querySelector<HTMLElement>("#saved-preview")!;
const savedStatus = document.querySelector<HTMLParagraphElement>("#saved-status")!;
const savedResults = document.querySelector<HTMLUListElement>("#saved-results")!;
const status = document.querySelector<HTMLParagraphElement>("#status")!;
const suggestion = document.querySelector<HTMLParagraphElement>("#suggestion")!;
const list = document.querySelector<HTMLUListElement>("#volumes")!;
const panel = document.querySelector<HTMLElement>("#preview")!;
const projectPanel = document.querySelector<HTMLElement>("#project-preview")!;
const projectStatus = document.querySelector<HTMLParagraphElement>("#project-status")!;
const projectReport = document.querySelector<HTMLElement>("#project-report")!;
const projectSummary = document.querySelector<HTMLParagraphElement>("#project-summary")!;
const projectCandidates = document.querySelector<HTMLUListElement>("#project-candidates")!;
const projectDeferred = document.querySelector<HTMLParagraphElement>("#project-deferred")!;
const candidateHeading = document.querySelector<HTMLHeadingElement>("#candidate-heading")!;
const candidateCategory = document.querySelector<HTMLSelectElement>("#candidate-category")!;
const softwareOption = candidateCategory.querySelector<HTMLOptionElement>('option[value="software"]')!;
const categoryNote = document.querySelector<HTMLParagraphElement>("#candidate-category-note")!;
const projectResults = document.querySelector<HTMLElement>("#project-results")!;
const softwareResults = document.querySelector<HTMLElement>("#software-results")!;
const softwareBoundaryNote = document.querySelector<HTMLParagraphElement>("#software-boundary-note")!;
const softwareCandidates = document.querySelector<HTMLUListElement>("#software-candidates")!;
const softwareDeferred = document.querySelector<HTMLElement>("#software-deferred")!;
const softwareDeferredList = document.querySelector<HTMLUListElement>("#software-deferred-list")!;
const projectCoverage = document.querySelector<HTMLDivElement>("#project-coverage")!;
const projectCoverageTitle = document.querySelector<HTMLButtonElement>("#project-coverage-title")!;
const projectCoverageList = document.querySelector<HTMLUListElement>("#project-coverage-list")!;

const native = isTauri();
if (!native) {
  button.disabled = true;
  batchButton.disabled = true;
  savedButton.disabled = true;
  status.textContent = "需要原生 Windows 预览入口。普通浏览器不能读取本机盘符。";
}
let nextId = 0;
let busy = false;
const malformed = "无法核对原生接口的返回格式，请重试。";
const ioError = "无法获取本机盘符列表，请重试。";
const nativeError = "无法读取本机盘符，请重试。";

class PreviewFailure extends Error {}
function setBusy(value: boolean): void {
  busy = value;
  button.disabled = value;
  batchButton.disabled = value;
  savedButton.disabled = value || !native;
  for (const control of document.querySelectorAll<HTMLButtonElement>("#volumes .preview-projects, #batch-results button")) {
    control.disabled = value;
  }
}

function canPreviewProjects(row: Row): boolean {
  return row.available && row.kind === "fixed" && row.volume_id !== null && /^win-[0-9a-f]{8}$/.test(row.volume_id);
}

async function readNative(id: number): Promise<Preview> {
  const response: unknown = await invoke("rpc", {
    request: { jsonrpc: "2.0", id, method: "scope.preview_volumes", params: {} },
  });
  if (!object(response) || response.jsonrpc !== "2.0" || response.id !== id) {
    throw new PreviewFailure(malformed);
  }
  if (exact(response, ["jsonrpc", "id", "error"])) {
    const error = response.error;
    if (!object(error) || typeof error.code !== "number" || !Number.isInteger(error.code)
        || typeof error.message !== "string" || !object(error.data)
        || typeof error.data.internal_code !== "string") throw new PreviewFailure(malformed);
    throw new PreviewFailure(error.data.internal_code === "ERR_IO_PERMISSION" ? ioError : nativeError);
  }
  if (!exact(response, ["jsonrpc", "id", "result"]) || !validPreview(response.result)) {
    throw new PreviewFailure(malformed);
  }
  return response.result;
}

function amount(value: number | null): string {
  // Render exact represented byte value, not a guessed capacity or rounded GB.
  return value === null ? "未确认" : value.toLocaleString("zh-CN") + " 字节";
}
function field(group: HTMLDListElement, label: string, value: string): void {
  const box = document.createElement("div");
  const term = document.createElement("dt");
  const detail = document.createElement("dd");
  term.textContent = label;
  detail.textContent = value;
  box.append(term, detail);
  group.append(box);
}

function display(value: Preview): void {
  if (value.state === "unsupported") {
    status.textContent = "当前平台不支持原生 Windows 盘符预览。";
    return;
  }
  suggestion.hidden = false;
  if (value.state === "empty") {
    status.textContent = "盘符读取完成：本机未返回任何盘符。";
    return;
  }
  const available = value.volumes.filter(row => row.available).length;
  const suggested = value.volumes.filter(row => row.suggested_selected).length;
  status.textContent = value.state === "unavailable"
    ? `读取到 ${value.volumes.length} 个盘符，但目前均不可用。`
    : `读取到 ${value.volumes.length} 个盘符，${available} 个可用，建议 ${suggested} 个。`;
  for (const row of value.volumes) {
    const item = document.createElement("li");
    const heading = document.createElement("div");
    heading.className = "disk-heading";
    const title = document.createElement("h2");
    title.textContent = row.path;
    heading.append(title);
    if (row.suggested_selected) {
      const badge = document.createElement("span");
      badge.className = "badge";
      badge.textContent = "默认建议";
      heading.append(badge);
    }
    const group = document.createElement("dl");
    group.className = "disk-meta";
    field(group, "类型", kinds[row.kind]);
    field(group, "可用状态", row.available ? "可用" : reasons[row.unavailable_reason!]);
    field(group, "卷标", row.label === null || row.label === "" ? "未确认" : row.label);
    field(group, "总容量", amount(row.total_bytes));
    field(group, "可用容量", amount(row.free_bytes));
    field(group, "建议", row.suggested_selected ? "浅查 3 层" : "不作为默认范围");
    item.append(heading, group);
    if (canPreviewProjects(row)) {
      const scan = document.createElement("button");
      scan.type = "button";
      scan.className = "preview-projects";
      scan.textContent = "预览项目";
      scan.disabled = busy;
      scan.setAttribute("aria-label", "预览项目 " + row.path);
      scan.addEventListener("click", () => { void previewProjects(row, scan); });
      item.append(scan);
    }
    list.append(item);
  }
  list.hidden = false;
}

async function readVolumes(scanDefault: boolean): Promise<void> {
  if (!native || busy) return;
  setBusy(true);
  panel.setAttribute("aria-busy", "true");
  button.textContent = "正在读取…";
  status.textContent = "正在读取本机盘符信息…";
  clearProjects();
  batchPanel.hidden = !scanDefault;
  if (scanDefault) { savedPanel.hidden=true; savedResults.replaceChildren(); }
  batchStatus.textContent = scanDefault ? "正在读取本机盘符信息…" : "";
  batchResults.replaceChildren();
  batchResults.setAttribute("aria-busy", String(scanDefault));
  list.replaceChildren();
  list.hidden = true;
  suggestion.hidden = true;
  try {
    let preview: Preview;
    try {
      preview = await readNative(++nextId);
    } catch (error) {
      status.textContent = error instanceof PreviewFailure ? error.message : nativeError;
      if (scanDefault) batchStatus.textContent = "读取盘符失败，尚未开始扫描。";
      return;
    }
    display(preview);
    panel.setAttribute("aria-busy", "false");
    button.textContent = "重新读取本机盘符（只读）";
    if (scanDefault) await scanDefaultVolumes(preview);
  } finally {
    panel.setAttribute("aria-busy", "false");
    batchResults.setAttribute("aria-busy", "false");
    button.textContent = "重新读取本机盘符（只读）";
    setBusy(false);
  }
}
button.addEventListener("click", () => { void readVolumes(false); });
batchButton.addEventListener("click", () => { void readVolumes(true); });

const coverageReasons = {
  configured_depth: "已到浅查深度", dependency_boundary: "依赖目录未进入", system_boundary: "系统目录未进入",
  link_or_reparse: "链接或重解析点未进入", special_entry: "特殊条目未读取", cross_volume: "其他卷未进入",
  ancestor_cycle: "循环目录未进入", unrepresentable_name: "名称无法表示", changed_during_enumeration: "读取期间发生变化",
  identity_unavailable: "目录身份无法确认", entry_changed_or_unsafe: "条目发生变化或不可安全读取",
  permission_denied: "无读取权限", missing: "条目不再存在", offline_or_nonlocal: "离线或非本机位置",
  unsupported_platform: "平台不支持", io: "读取失败",
} as const;
type Boundary = { relative_path: string; status: "planned_boundary" | "gap"; reason: keyof typeof coverageReasons };
type NameEvidence = { relative_path: string; kind: string; size_bytes: number | null; matched_name: string };
type CandidateRow = { relative_root: string; evidence: NameEvidence[]; direct_coverage: string; observed_gap_in_subtree: boolean;
  nested_candidate_ancestor: string | null };
type GroupMember = { relative_root: string; nearest_candidate_ancestor: string | null };
type GroupRow = { relative_root: string; members: GroupMember[] };
type ProjectGroups = {
  state: "grouped" | "unavailable"; reason: null | "invalid_candidate_ancestry";
  root_identity: Record<string, unknown>; group_count: number | null; observed_candidate_count: number;
  nested_candidate_count: number | null; groups: GroupRow[];
};
type SoftwareGroups = ProjectGroups & { boundary_policy?: "windows_drive_root_isolated" };
type ProjectReport = {
  root_path: string;
  inventory: { configured_depth: number; root_identity: Record<string, unknown>; entries_enumerated: number;
    entry_records: number; directories_completed: number; planned_boundaries: number; gaps: number; scope_complete: boolean };
  coverage: Boundary[];
  projects: { root_identity: Record<string, unknown>; inventory_scope_complete: boolean; candidates: CandidateRow[]; deferred: unknown[] };
  project_groups?: ProjectGroups;
  software_candidates?: SoftwareCandidateReport;
  software_groups?: SoftwareGroups;
};
type SoftwareNameEvidence = { relative_path: string; kind: string; size_bytes: number | null; name_hint: string };
type SoftwareCandidateRow = {
  relative_root: string; evidence: SoftwareNameEvidence[]; non_auxiliary_exe_names: number;
  independent_software_verified: false; primary_entry_verified: false; ownership_verified: false;
  installed_state: "not_evaluated"; direct_coverage: string; observed_gap_in_subtree: boolean;
  nearest_candidate_ancestor: string | null; context_evidence_paths: string[]; reason: string | null;
};
type SoftwareCandidateReport = {
  root_identity: Record<string, unknown>; inventory_scope_complete: boolean;
  candidates: SoftwareCandidateRow[]; deferred: SoftwareCandidateRow[];
};
const markerKinds = ["manifest_name", "engineering_file_name", "workspace_file_name", "entry_name", "unverified_git_directory", "possible_git_worktree_file",
  "python_requirements_name", "python_readme_name", "python_entry_name"];
const deferredReasons = ["no_project_name_combination", "dependency_or_environment_context", "planned_unentered_boundary", "root_not_observed_ordinary_directory", "inconsistent_marker_evidence"];

function relativePath(value: unknown): value is string {
  return typeof value === "string" && (value === "." || (value.length > 0
    && value.split("/").every(part => part.length > 0 && part !== "." && part !== ".." && !/[\\:<>"|*?\u0000-\u001f\u007f]/.test(part))));
}
function count(value: unknown): value is number { return typeof value === "number" && Number.isSafeInteger(value) && value >= 0; }
function identity(value: unknown, row: Row): value is Record<string, unknown> {
  return object(value) && exact(value, ["volume_id", "file_id"]) && value.volume_id === row.volume_id
    && typeof value.file_id === "string" && /^[0-9a-f]{16}$/.test(value.file_id);
}
function nameEvidence(value: unknown): boolean {
  return object(value) && exact(value, ["relative_path", "kind", "size_bytes", "matched_name"])
    && relativePath(value.relative_path) && markerKinds.includes(value.kind as string)
    && bytes(value.size_bytes) && relativePath(value.matched_name);
}
function candidateRow(value: unknown): value is CandidateRow {
  return object(value) && exact(value, ["relative_root", "evidence", "evidence_state", "builtin_name_references",
    "independent_project_verified", "direct_coverage", "observed_gap_in_subtree", "nested_candidate_ancestor", "possible_embedded_layout_name"])
    && relativePath(value.relative_root) && Array.isArray(value.evidence) && value.evidence.length > 0 && value.evidence.every(nameEvidence)
    && ["single_observed_marker_kind", "multiple_observed_marker_kinds"].includes(value.evidence_state as string)
    && Array.isArray(value.builtin_name_references) && value.builtin_name_references.every(ref => typeof ref === "string")
    && value.independent_project_verified === false && ["completed", "gap_or_incomplete"].includes(value.direct_coverage as string)
    && typeof value.observed_gap_in_subtree === "boolean" && (value.nested_candidate_ancestor === null || relativePath(value.nested_candidate_ancestor))
    && typeof value.possible_embedded_layout_name === "boolean";
}
function deferredRow(value: unknown): boolean {
  return object(value) && exact(value, ["relative_root", "evidence", "reason", "context_evidence_paths"])
    && relativePath(value.relative_root) && Array.isArray(value.evidence) && value.evidence.length > 0 && value.evidence.every(nameEvidence)
    && deferredReasons.includes(value.reason as string) && Array.isArray(value.context_evidence_paths) && value.context_evidence_paths.every(relativePath);
}
function boundary(value: unknown): value is Boundary {
  return object(value) && exact(value, ["relative_path", "status", "reason"]) && relativePath(value.relative_path)
    && ["planned_boundary", "gap"].includes(value.status as string) && member(coverageReasons, value.reason);
}
function pathParent(path: string): string {
  const separator=path.lastIndexOf("/");
  return separator<0 ? "." : path.slice(0,separator);
}
function validGroups<T extends { relative_root: string }>(
  value: unknown, candidates: T[], rootIdentity: Record<string, unknown>, row: Row,
  ancestorOf: (candidate: T) => string | null, allowDriveRootBoundary = false,
): value is ProjectGroups {
  if (!object(value)) return false;
  const fields=["state","reason","root_identity","group_count","observed_candidate_count","nested_candidate_count","groups"];
  const isolateDriveRoot=Object.hasOwn(value,"boundary_policy");
  if (isolateDriveRoot) {
    if (!allowDriveRootBoundary || value.boundary_policy!=="windows_drive_root_isolated") return false;
    fields.push("boundary_policy");
  }
  if (!exact(value,fields)
      || !identity(value.root_identity,row) || value.root_identity.file_id!==rootIdentity.file_id
      || value.observed_candidate_count!==candidates.length || !Array.isArray(value.groups)) return false;
  if (value.state==="unavailable") {
    return value.reason==="invalid_candidate_ancestry" && value.group_count===null && value.nested_candidate_count===null && value.groups.length===0;
  }
  if (value.state!=="grouped" || value.reason!==null || !count(value.group_count) || !count(value.nested_candidate_count)
      || value.group_count!==value.groups.length || value.group_count+value.nested_candidate_count!==candidates.length) return false;
  const byPath=new Map(candidates.map(c=>[c.relative_root,c]));
  // Match the real nearest observed candidate using components, not string prefix.
  for (const c of candidates) {
    let at=c.relative_root, nearest: string|null=null;
    while (at!==".") { at=pathParent(at);if(byPath.has(at)){nearest=at;break;} }
    if (ancestorOf(c)!==nearest) return false;
  }
  const effectiveAncestorOf = (candidate: T): string | null => {
    const ancestor=ancestorOf(candidate);
    return isolateDriveRoot && ancestor==="." ? null : ancestor;
  };
  const seen=new Set<string>();
  for(const group of value.groups){
    if(!object(group) || !exact(group,["relative_root","members"]) || !relativePath(group.relative_root)
        || !Array.isArray(group.members) || group.members.length===0 || !byPath.has(group.relative_root)
        || effectiveAncestorOf(byPath.get(group.relative_root)!)!==null) return false;
    if (!object(group.members[0]) || group.members[0].relative_root!==group.relative_root) return false;
    for (const m of group.members) {
      if(!object(m) || !exact(m,["relative_root","nearest_candidate_ancestor"]) || !relativePath(m.relative_root)
          || seen.has(m.relative_root) || !byPath.has(m.relative_root)) return false;
      const observed=byPath.get(m.relative_root)!;
      if(m.nearest_candidate_ancestor!==ancestorOf(observed)) return false;
      let top=observed.relative_root;
      let parent=effectiveAncestorOf(observed);
      while(parent!==null) {
        top = parent;
        parent=effectiveAncestorOf(byPath.get(top)!);
      }
      if(top!==group.relative_root) return false;
      seen.add(m.relative_root);
    }
  }
  return seen.size===candidates.length;
}

const softwareNameKinds=["exe","bat","cmd","sh","ps1"];
const softwareNameHints=["potential_executable_name","auxiliary_or_maintenance_name","script_name","empty_stem"];
const softwareDeferredReasons=["root_not_observed_ordinary_directory","planned_unentered_boundary","inconsistent_entry_evidence",
  "project_name_context","dependency_or_environment_context","no_potential_executable_name"];
function softwareNameEvidence(value: unknown, root: string): value is SoftwareNameEvidence {
  return object(value) && exact(value,["relative_path","kind","size_bytes","name_hint"])
    && relativePath(value.relative_path) && value.relative_path!=="." && pathParent(value.relative_path)===root
    && softwareNameKinds.includes(value.kind as string) && bytes(value.size_bytes) && softwareNameHints.includes(value.name_hint as string)
    && (value.name_hint!=="potential_executable_name" || value.kind==="exe")
    && (value.name_hint!=="script_name" || value.kind!=="exe");
}
function softwareRow(value: unknown, candidate: boolean): value is SoftwareCandidateRow {
  if (!object(value) || !exact(value,["relative_root","evidence","non_auxiliary_exe_names","independent_software_verified",
    "primary_entry_verified","ownership_verified","installed_state","direct_coverage","observed_gap_in_subtree",
    "nearest_candidate_ancestor","context_evidence_paths","reason"])
    || !relativePath(value.relative_root) || !Array.isArray(value.evidence) || value.evidence.length===0
    || !count(value.non_auxiliary_exe_names)
    || value.independent_software_verified!==false || value.primary_entry_verified!==false || value.ownership_verified!==false
    || value.installed_state!=="not_evaluated" || !["completed","gap_or_incomplete"].includes(value.direct_coverage as string)
    || typeof value.observed_gap_in_subtree!=="boolean"
    || (value.nearest_candidate_ancestor!==null && !relativePath(value.nearest_candidate_ancestor))
    || !Array.isArray(value.context_evidence_paths) || !value.context_evidence_paths.every(relativePath)
    || (candidate ? value.reason!==null || value.non_auxiliary_exe_names===0 : !softwareDeferredReasons.includes(value.reason as string))) return false;
  const root=value.relative_root;
  if (!value.evidence.every((e): e is SoftwareNameEvidence=>softwareNameEvidence(e,root))) return false;
  return new Set(value.evidence.map(e=>e.relative_path)).size===value.evidence.length
    && value.evidence.filter(e=>e.name_hint==="potential_executable_name").length===value.non_auxiliary_exe_names;
}
function validSoftware(value: unknown, row: Row, rootIdentity: Record<string, unknown>, scopeComplete: boolean): value is SoftwareCandidateReport {
  if (!object(value) || !exact(value,["root_identity","inventory_scope_complete","candidates","deferred"])
    || !identity(value.root_identity,row) || value.root_identity.file_id!==rootIdentity.file_id
    || value.inventory_scope_complete!==scopeComplete
    || !Array.isArray(value.candidates) || !value.candidates.every(c=>softwareRow(c,true))
    || !Array.isArray(value.deferred) || !value.deferred.every(c=>softwareRow(c,false))) return false;
  const all=[...value.candidates,...value.deferred];
  if (new Set(all.map(c=>c.relative_root)).size!==all.length) return false;
  const roots=new Set(value.candidates.map(c=>c.relative_root));
  for (const c of all) {
    let at=c.relative_root, nearest: string|null=null;
    while (at!==".") { at=pathParent(at);if(roots.has(at)){nearest=at;break;} }
    if (c.nearest_candidate_ancestor!==nearest) return false;
  }
  return true;
}

function validProjects(value: unknown, row: Row): value is ProjectReport {
  if (!object(value)) return false;
  const fields=["root_path","inventory","coverage","projects"];
  const hasGroups=Object.hasOwn(value,"project_groups");
  const hasSoftware=Object.hasOwn(value,"software_candidates");
  const hasSoftwareGroups=Object.hasOwn(value,"software_groups");
  if (hasGroups) fields.push("project_groups");
  if (hasSoftware) fields.push("software_candidates");
  if (hasSoftwareGroups) fields.push("software_groups");
  if (!exact(value,fields) || value.root_path !== row.path
      || !object(value.inventory) || !object(value.projects) || !Array.isArray(value.coverage) || !value.coverage.every(boundary)) return false;
  const inv=value.inventory, projects=value.projects;
  if (!exact(inv, ["configured_depth", "root_identity", "entries_enumerated", "entry_records", "directories_completed",
      "planned_boundaries", "gaps", "scope_complete"]) || inv.configured_depth!==3 || !identity(inv.root_identity,row)
      || !count(inv.entries_enumerated) || !count(inv.entry_records) || inv.entry_records<1 || !count(inv.directories_completed)
      || !count(inv.planned_boundaries) || !count(inv.gaps) || inv.scope_complete!==(inv.gaps===0)
      || inv.planned_boundaries!==value.coverage.filter(c=>c.status==="planned_boundary").length
      || inv.gaps!==value.coverage.filter(c=>c.status==="gap").length) return false;
  if (!exact(projects, ["root_identity","inventory_scope_complete","candidates","deferred"]) || !identity(projects.root_identity,row)
      || projects.root_identity.file_id!==inv.root_identity.file_id || projects.inventory_scope_complete!==inv.scope_complete
      || !Array.isArray(projects.candidates) || !projects.candidates.every(candidateRow) || !Array.isArray(projects.deferred)
      || !projects.deferred.every(deferredRow)) return false;
  const roots = projects.candidates.map(c=>c.relative_root);
  if (new Set(roots).size!==roots.length || (hasGroups
      && !validGroups(value.project_groups,projects.candidates,inv.root_identity,row,c=>c.nested_candidate_ancestor))) return false;
  if (!hasSoftware) return !hasSoftwareGroups;
  const software = value.software_candidates;
  // The report root has already been matched to the offered drive-root path.
  return validSoftware(software,row,inv.root_identity,inv.scope_complete as boolean)
    && (!hasSoftwareGroups || validGroups(value.software_groups,software.candidates,inv.root_identity,row,c=>c.nearest_candidate_ancestor,true));
}
async function readProjects(id: number, row: Row): Promise<ProjectReport> {
  const response: unknown = await invoke("rpc", { request: { jsonrpc:"2.0", id, method:"scope.preview_volume_projects",
    params:{letter:row.letter,volume_id:row.volume_id} } });
  if (!object(response) || response.jsonrpc!=="2.0" || response.id!==id) throw new PreviewFailure(malformed);
  if (exact(response,["jsonrpc","id","error"])) {
    const error=response.error;
    if (!object(error) || typeof error.code!=="number" || !Number.isInteger(error.code)
        || typeof error.message!=="string" || !object(error.data) || typeof error.data.internal_code!=="string") throw new PreviewFailure(malformed);
    throw new PreviewFailure(error.data.internal_code==="ERR_STALE_REVISION"
      ? "盘符状态或身份可能已变化，请重新读取本机盘符。"
      : error.data.internal_code==="ERR_BUSY" ? "已有预览正在进行，请稍候重试。" : "无法预览该盘，尚未生成候选。请重试。");
  }
  if (!exact(response,["jsonrpc","id","result"]) || !validProjects(response.result,row)) throw new PreviewFailure(malformed);
  return response.result;
}
type SaveReceipt = {
  report_digest: string; root_identity: Record<string,unknown>; root_path: string;
  scope_complete: boolean; candidates_observed: number; inserted: number; revisited: number;
  category: "unclassified"; global_revision: number; formal_assets_registered: 0;
};
function sha256(value: unknown): value is string {
  return typeof value==="string" && /^[0-9a-f]{64}$/.test(value);
}
function sameIdentity(a: unknown, b: unknown): boolean {
  return object(a) && object(b) && exact(a,["volume_id","file_id"]) && exact(b,["volume_id","file_id"])
    && typeof a.volume_id==="string" && a.volume_id.length>0 && typeof a.file_id==="string" && a.file_id.length>0
    && a.volume_id===b.volume_id && a.file_id===b.file_id;
}
function validSave(value: unknown, report: ProjectReport): value is SaveReceipt {
  if (!object(value) || !exact(value,["report_digest","root_identity","root_path","scope_complete","candidates_observed",
    "inserted","revisited","category","global_revision","formal_assets_registered"])) return false;
  const groups=(report.project_groups?.group_count ?? 0)+(report.software_groups?.group_count ?? 0);
  return sha256(value.report_digest) && sameIdentity(value.root_identity,report.inventory.root_identity)
    && value.root_path===report.root_path && value.scope_complete===report.inventory.scope_complete
    && count(value.candidates_observed) && value.candidates_observed===groups
    && count(value.inserted) && count(value.revisited) && value.inserted+value.revisited===value.candidates_observed
    && value.category==="unclassified" && count(value.global_revision) && value.global_revision>0 && value.formal_assets_registered===0;
}
async function importProjects(id:number,row:Row):Promise<{report:ProjectReport;saved:SaveReceipt}> {
  const response:unknown=await invoke("rpc",{request:{jsonrpc:"2.0",id,method:"scope.import_volume_provisional",
    params:{letter:row.letter,volume_id:row.volume_id}}});
  if (!object(response) || response.jsonrpc!=="2.0" || response.id!==id) throw new PreviewFailure(malformed);
  if (exact(response,["jsonrpc","id","error"])) {
    const error=response.error;
    if (!object(error)||!object(error.data)||typeof error.data.internal_code!=="string") throw new PreviewFailure(malformed);
    throw new PreviewFailure(error.data.internal_code==="ERR_STALE_REVISION"
      ? "盘符状态或身份已变化；未收到本盘保存成功确认。"
      : "本盘扫描或保存未完成；未收到保存成功确认。");
  }
  if (!exact(response,["jsonrpc","id","result"])||!object(response.result)
      || !exact(response.result,["report","saved"])||!validProjects(response.result.report,row)
      || !validSave(response.result.saved,response.result.report)) throw new PreviewFailure(malformed);
  return {report:response.result.report,saved:response.result.saved};
}

type SavedDisplay={label:string;family:string;members:number};
function savedDisplay(value:unknown):SavedDisplay[]|null {
  if (!object(value)||!exact(value,["items","reports","global_revision"])||!Array.isArray(value.items)
      ||!Array.isArray(value.reports)||!count(value.global_revision)) return null;
  const reports=new Map<string,Record<string,unknown>>();
  for (const r of value.reports) {
    if(!object(r)||!sha256(r.report_digest)||reports.has(r.report_digest)||typeof r.root_path!=="string"
       ||r.root_path.length===0||!sameIdentity(r.root_identity,r.root_identity)) return null;
    reports.set(r.report_digest,r);
  }
  const ids=new Set<string>(); const result:SavedDisplay[]=[];
  for (const item of value.items) {
    if(!object(item)||!sha256(item.provisional_id)||ids.has(item.provisional_id)||!sha256(item.last_report_digest)
       ||item.category!=="unclassified"||!relativePath(item.relative_group_path)
       ||!["project_names","software_names"].includes(item.source_family as string)
       ||!object(item.group_evidence)||!object(item.group_evidence.group)
       ||item.group_evidence.group.relative_root!==item.relative_group_path
       ||!Array.isArray(item.group_evidence.observed_members)||item.group_evidence.observed_members.length<1) return null;
    const r=reports.get(item.last_report_digest);
    if(!r||!sameIdentity(item.root_identity,r.root_identity)) return null;
    ids.add(item.provisional_id);
    result.push({label:item.relative_group_path==="." ? String(r.root_path) : String(r.root_path).replace(/[\\/]$/,"")+"/"+item.relative_group_path,
      family:item.source_family==="project_names" ? "项目名称线索" : "运行软件名称线索",members:item.group_evidence.observed_members.length});
  }
  return result;
}
async function readSaved():Promise<void> {
  if(!native||busy)return;
  setBusy(true);savedPanel.hidden=false;savedResults.replaceChildren();
  savedStatus.textContent="正在读取已保存候选…";
  try {
    const id=++nextId;
    const response:unknown=await invoke("rpc",{request:{jsonrpc:"2.0",id,method:"scope.provisional_list",params:{}}});
    if(!object(response)||response.jsonrpc!=="2.0"||response.id!==id)throw new PreviewFailure(malformed);
    if(exact(response,["jsonrpc","id","error"])) {
      if(!object(response.error)||!object(response.error.data)||typeof response.error.data.internal_code!=="string")throw new PreviewFailure(malformed);
      throw new PreviewFailure(response.error.data.internal_code==="ERR_VALIDATION"?"此窗口未指定独立暂定台账，只能只读预览。":"无法读取已保存候选，请重试。");
    }
    if(!exact(response,["jsonrpc","id","result"]))throw new PreviewFailure(malformed);
    const items=savedDisplay(response.result);
    if(!items)throw new PreviewFailure(malformed);
    savedStatus.textContent=items.length ? "已保存 "+items.length+" 组未分类候选。" : "暂定库为空，尚无已保存候选。";
    for(const row of items) {
      const li=document.createElement("li");
      const label=document.createElement("strong");label.textContent=row.label;
      const detail=document.createElement("p");detail.className="member-note";
      detail.textContent=row.family+" · 未分类 · "+row.members+" 条原始名称观察";
      li.append(label,detail);savedResults.append(li);
    }
  }catch(error){savedStatus.textContent=error instanceof PreviewFailure?error.message:"无法读取已保存候选，请重试。";}
  finally{setBusy(false);}
  savedPanel.scrollIntoView({block:"nearest"});
}
savedButton.addEventListener("click",()=>{void readSaved();});

function clearProjects(): void {
  batchResults.querySelector('[aria-current="true"]')?.removeAttribute("aria-current");
  projectPanel.hidden=true;
  projectReport.hidden=true;
  projectCoverage.hidden=true;
  setDisclosure(projectCoverageTitle,projectCoverageList,false,"查看扫描范围","未进入范围及读取缺口");
  projectCandidates.replaceChildren();
  projectSummary.textContent="";
  projectDeferred.textContent="";
  softwareCandidates.replaceChildren();
  softwareDeferredList.replaceChildren();
  softwareDeferred.hidden=true;
  softwareResults.hidden=true;
  softwareBoundaryNote.hidden=true;
  projectResults.hidden=false;
  candidateHeading.textContent="项目候选预览";
  candidateCategory.value="projects";
  candidateCategory.onchange=null;
  candidateCategory.removeAttribute("aria-describedby");
  softwareOption.disabled=true;
  categoryNote.hidden=true;
  projectCoverageList.replaceChildren();
  projectStatus.textContent="";
}
function appendText(target: HTMLUListElement, text: string): void {
  const item=document.createElement("li");item.textContent=text;target.append(item);
}
const markerLabels: Record<string,string> = {
  manifest_name:"清单名称", engineering_file_name:"工程文件名称", workspace_file_name:"工作区名称",
  entry_name:"入口文件名称（未验证）", unverified_git_directory:"Git 目录名称（未验证）",
  possible_git_worktree_file:"Git 工作树文件名称（未验证）",
  python_requirements_name:"Python 依赖文件名称（未验证）", python_readme_name:"说明文件名称",
  python_entry_name:"Python 入口文件名称（未验证）",
};
function rootLabel(path: string): string {return path==="." ? "盘根" : path;}
function candidateDetail(target: HTMLUListElement,row: CandidateRow): void {
  const member=document.createElement("li");member.className="project-member";
  const name=document.createElement("strong");name.textContent=rootLabel(row.relative_root);
  member.append(name);
  const note=document.createElement("p");note.className="member-note";
  const parent=row.nested_candidate_ancestor===null ? "顶层名称观察" : "最近观察候选祖先："+rootLabel(row.nested_candidate_ancestor);
  const coverage=row.direct_coverage==="completed" ? "直接目录已读取" : "直接目录未完整读取";
  note.textContent=`${parent}；${coverage}${row.observed_gap_in_subtree ? "；子树有读取缺口" : ""}；${row.evidence.length} 项名称线索。`;
  member.append(note);
  const markers=document.createElement("ul");markers.className="project-name-evidence";
  for(const evidence of row.evidence){
    appendText(markers,`${evidence.relative_path} · ${markerLabels[evidence.kind]}${evidence.size_bytes===null ? "" : " · "+amount(evidence.size_bytes)}`);
  }
  member.append(markers);target.append(member);
}
// Native buttons provide one click for mouse, Enter and Space. Toggling
// already observed evidence never requests a fresh scan or moves focus.
function setDisclosure(trigger: HTMLButtonElement, content: HTMLElement, open: boolean, closedLabel: string, context: string): void {
  const label=open ? "收起" : closedLabel;
  trigger.textContent=label;
  trigger.setAttribute("aria-label",label+"，"+context);
  trigger.setAttribute("aria-expanded",String(open));
  content.hidden=!open;
}
function toggleDisclosure(trigger: HTMLButtonElement, content: HTMLElement, closedLabel: string, context: string): void {
  setDisclosure(trigger,content,trigger.getAttribute("aria-expanded")!=="true",closedLabel,context);
}
function evidenceGroup(
  target: HTMLUListElement, id: string, title: string, context: string, closedLabel: string,
): HTMLUListElement {
  const item=document.createElement("li");item.className="project-group";
  const heading=document.createElement("div");heading.className="project-group-heading";
  const label=document.createElement("strong");label.className="project-group-label";label.textContent=title;
  const trigger=document.createElement("button");trigger.type="button";trigger.className="disclosure-toggle";
  const members=document.createElement("ul");members.className="project-group-members";members.id=id;
  trigger.setAttribute("aria-controls",members.id);
  setDisclosure(trigger,members,false,closedLabel,context);
  trigger.addEventListener("click",()=>toggleDisclosure(trigger,members,closedLabel,context));
  heading.append(label,trigger);item.append(heading,members);target.append(item);
  return members;
}
function coverageLabel(): string { return `查看 ${projectCoverageList.children.length} 项范围说明`; }
projectCoverageTitle.addEventListener("click",()=>{
  toggleDisclosure(projectCoverageTitle,projectCoverageList,coverageLabel(),"未进入范围及读取缺口");
});
function displayGroups(report: ProjectReport): void {
  const groupInfo=report.project_groups;
  const candidates=report.projects.candidates;
  if (candidates.length===0) {
    appendText(projectCandidates,"本轮没有观察到符合名称条件的候选，不表示该盘没有项目。");
    return;
  }
  if(!groupInfo || groupInfo.state!=="grouped"){
    appendText(projectCandidates,"分组尚未核对；以下仅为原始名称观察，不是独立项目数量。");
    for(const row of candidates) candidateDetail(projectCandidates,row);
    return;
  }
  const byPath=new Map(candidates.map(row=>[row.relative_root,row]));
  for(const [index,group] of groupInfo.groups.entries()){
    const nested=group.members.length-1;
    const closedLabel=nested>0 ? `查看 ${nested} 项关联内容` : "查看识别依据";
    const context=rootLabel(group.relative_root);
    const members=evidenceGroup(projectCandidates,`project-group-members-${index+1}`,
      `${context} · ${group.members.length} 条观察（嵌套 ${nested}）`,context,closedLabel);
    for(const member of group.members)candidateDetail(members,byPath.get(member.relative_root)!);
  }
}

const softwareHintLabels: Record<string,string> = {
  potential_executable_name:"可能的可执行文件名", auxiliary_or_maintenance_name:"辅助或维护名称",
  script_name:"脚本名称", empty_stem:"名称缺少主体",
};
const softwareDeferredLabels: Record<string,string> = {
  root_not_observed_ordinary_directory:"尚未观察到普通目录",
  planned_unentered_boundary:"按计划未进入该范围",
  inconsistent_entry_evidence:"名称证据不一致",
  project_name_context:"存在项目名称线索",
  dependency_or_environment_context:"位于依赖或环境目录",
  no_potential_executable_name:"未观察到可能的可执行文件名",
};
function softwareDetail(target: HTMLUListElement, row: SoftwareCandidateRow): void {
  const member=document.createElement("li");member.className="project-member";
  const name=document.createElement("strong");name.textContent=rootLabel(row.relative_root);
  const note=document.createElement("p");note.className="member-note";
  const ancestor=row.nearest_candidate_ancestor===null ? "无已观察候选祖先"
    : "最近观察候选祖先："+rootLabel(row.nearest_candidate_ancestor);
  const coverage=row.direct_coverage==="completed" ? "直接目录已读取" : "直接目录未完整读取";
  note.textContent=`${ancestor}；${coverage}${row.observed_gap_in_subtree ? "；子树有读取缺口" : ""}；${row.evidence.length} 项名称线索。`;
  member.append(name,note);
  if (row.reason!==null) {
    const reason=document.createElement("p");reason.className="member-note";
    reason.textContent="待判断："+softwareDeferredLabels[row.reason]+"。";
    member.append(reason);
  }
  const evidenceList=document.createElement("ul");evidenceList.className="project-name-evidence";
  for (const evidence of row.evidence) {
    appendText(evidenceList,`${evidence.relative_path} · ${evidence.kind.toUpperCase()} · ${softwareHintLabels[evidence.name_hint]}（未验证） · ${amount(evidence.size_bytes)}`);
  }
  for (const path of row.context_evidence_paths) appendText(evidenceList,`上下文线索：${rootLabel(path)}`);
  member.append(evidenceList);target.append(member);
}
function displaySoftware(report: SoftwareCandidateReport, groups: SoftwareGroups | undefined): void {
  softwareBoundaryNote.hidden=groups?.state!=="grouped" || groups.boundary_policy!=="windows_drive_root_isolated"
    || !report.candidates.some(row=>row.relative_root===".");
  if (report.candidates.length===0) {
    appendText(softwareCandidates,"本轮没有观察到符合名称条件的运行软件候选。");
  } else if (groups?.state==="grouped") {
    const byPath=new Map(report.candidates.map(row=>[row.relative_root,row]));
    for (const [index,group] of groups.groups.entries()) {
      const context=rootLabel(group.relative_root);
      const nested=group.members.length-1;
      const members=evidenceGroup(softwareCandidates,`software-group-members-${index+1}`,
        `${context} · ${group.members.length} 条观察（嵌套 ${nested}）`,context,
        nested>0 ? `查看 ${nested} 项关联内容` : "查看识别依据");
      for (const member of group.members) softwareDetail(members,byPath.get(member.relative_root)!);
    }
  } else {
    for (const [index,row] of report.candidates.entries()) {
      const context=rootLabel(row.relative_root);
      softwareDetail(evidenceGroup(softwareCandidates,`software-observation-${index+1}`,
        context,context,"查看识别依据"),row);
    }
  }
  for (const [index,row] of report.deferred.entries()) {
    const context=rootLabel(row.relative_root);
    softwareDetail(evidenceGroup(softwareDeferredList,`software-deferred-row-${index+1}`,
      context,context,"查看识别依据"),row);
  }
  softwareDeferred.hidden=report.deferred.length===0;
}
function resultStatus(report: ProjectReport, countText: string): void {
  projectStatus.textContent=report.inventory.scope_complete ? `${report.root_path} 浅层查找完成：${countText}`
    : `${report.root_path} 有部分位置未完整读取：${countText}`;
}
function displayProjects(report: ProjectReport): void {
  const inv=report.inventory;
  const groupInfo=report.project_groups;
  const grouped=groupInfo?.state==="grouped";
  const countText=grouped
    ? `${groupInfo.group_count} 个候选组 / 已观察 ${groupInfo.observed_candidate_count} 个候选（嵌套 ${groupInfo.nested_candidate_count}）。`
    : `已观察 ${report.projects.candidates.length} 个名称候选（分组尚未核对）。`;
  resultStatus(report,countText);
  const software=report.software_candidates;
  softwareOption.disabled=software===undefined;
  categoryNote.hidden=software!==undefined;
  if (!software) candidateCategory.setAttribute("aria-describedby","candidate-category-note");
  if (software) {
    const groups=report.software_groups;
    const softwareCount=groups?.state==="grouped"
      ? `${groups.group_count} 个顶层候选组 / 已观察 ${groups.observed_candidate_count} 个候选（嵌套 ${groups.nested_candidate_count}）`
      : `未分组 / 已观察 ${software.candidates.length} 个名称候选`;
    let rendered=false;
    candidateCategory.onchange=()=>{
      const showSoftware=candidateCategory.value==="software";
      if (showSoftware && !rendered) {
        displaySoftware(software,groups);
        rendered=true;
      }
      projectResults.hidden=showSoftware;
      softwareResults.hidden=!showSoftware;
      candidateHeading.textContent=showSoftware ? "运行软件候选预览" : "项目候选预览";
      resultStatus(report,showSoftware ? `${softwareCount}，另有 ${software.deferred.length} 条待判断。` : countText);
    };
  }
  projectSummary.textContent=`范围：盘根为第 0 层，浅查 3 层目录及其直接文件。共完成读取 ${inv.directories_completed} 个目录；${inv.planned_boundaries} 项按计划未进入，${inv.gaps} 项读取缺口。不是全盘深查。`;
  displayGroups(report);
  projectDeferred.textContent=`另有 ${report.projects.deferred.length} 组名称线索暂不足以列为项目候选。`;
  if (report.coverage.length>0) {
    for (const row of report.coverage) appendText(projectCoverageList,
      `${row.relative_path==="." ? "盘根" : row.relative_path}：${row.status==="gap" ? "读取缺口" : "计划边界"} · ${coverageReasons[row.reason]}`);
    setDisclosure(projectCoverageTitle,projectCoverageList,false,coverageLabel(),"未进入范围及读取缺口");
    projectCoverage.hidden=false;
  }
  projectReport.hidden=false;
}
async function previewProjects(row: Row, clicked: HTMLButtonElement): Promise<void> {
  if (!native || busy || !canPreviewProjects(row)) return;
  setBusy(true);
  clearProjects();
  projectPanel.hidden=false;
  projectPanel.setAttribute("aria-busy","true");
  clicked.textContent="正在预览…";
  projectStatus.textContent=`正在浅查 ${row.path} 的目录和文件名称，请稍候…`;
  try { displayProjects(await readProjects(++nextId,row)); }
  catch(error) { projectStatus.textContent=error instanceof PreviewFailure ? error.message : "预览失败，请重试。"; }
  finally {
    setBusy(false);
    clicked.textContent="预览项目";
    projectPanel.setAttribute("aria-busy","false");
  }
  projectPanel.scrollIntoView({block:"nearest"});
}

function showBatchReport(report: ProjectReport, trigger: HTMLButtonElement): void {
  clearProjects();
  trigger.setAttribute("aria-current", "true");
  projectPanel.hidden = false;
  displayProjects(report);
}

async function scanDefaultVolumes(preview: Preview): Promise<void> {
  const targets = preview.volumes.filter(row => row.suggested_selected);
  if (targets.length === 0) {
    batchStatus.textContent = preview.supported
      ? "没有可扫描的可用固定盘。"
      : "当前平台不支持原生 Windows 盘符扫描。";
    return;
  }

  let attempted = 0;
  let complete = 0;
  let partial = 0;
  let failed = 0;
  let skipped = 0;
  let savedVolumes=0, inserted=0, revisited=0;
  const saving=preview.provisional_save_enabled===true;
  let first: { report: ProjectReport; trigger: HTMLButtonElement } | undefined;
  for (const row of targets) {
    const item = document.createElement("li");
    batchResults.append(item);
    if (!canPreviewProjects(row)) {
      skipped++;
      item.textContent = `${row.path} · 未扫描，卷身份无法核对。`;
      continue;
    }
    attempted++;
    item.textContent = `${row.path} · 正在浅查`;
    batchStatus.textContent = `正在浅查 ${row.path}。已尝试 ${attempted}/${targets.length}，已结束 ${attempted - 1}，读取完整 ${complete}。`;
    let report: ProjectReport;
    let saved: SaveReceipt | undefined;
    try {
      // In bound mode one native call performs the same guarded observation
      // and saves it. Never run another scan or pass report JSON back.
      if(saving){const result=await importProjects(++nextId,row);report=result.report;saved=result.saved;
        savedVolumes++;inserted+=saved.inserted;revisited+=saved.revisited;}
      else report = await readProjects(++nextId, row);
    } catch (error) {
      failed++;
      const reason = error instanceof PreviewFailure ? error.message : saving ? "未收到本盘保存成功确认。" : "无法预览该盘，尚未生成候选。";
      item.textContent = `${row.path} · 失败。${reason}`;
      continue;
    }
    if (report.inventory.scope_complete) complete++;
    else partial++;
    item.textContent = report.inventory.scope_complete
      ? `${row.path} · 本次范围读取完整`
      : `${row.path} · 有 ${report.inventory.gaps} 项读取缺口`;
    if(saved)item.textContent+=` · 观察报告已保存，未分类候选 ${saved.candidates_observed} 组（新增 ${saved.inserted}，重扫 ${saved.revisited}）`;
    const trigger = document.createElement("button");
    trigger.type = "button";
    trigger.className = "disclosure-toggle";
    trigger.textContent = `查看 ${row.path} 结果`;
    trigger.disabled = busy;
    trigger.addEventListener("click", () => {
      if (busy) return;
      showBatchReport(report, trigger);
      projectPanel.scrollIntoView({block:"nearest"});
    });
    item.append(trigger);
    first ??= {report, trigger};
  }

  const summary = !first ? "本次没有可用扫描报告。"
    : complete === targets.length ? "扫描完成，所有目标盘符均在本次范围内读取完整。"
    : "扫描结束，部分目标盘符未完整读取。";
  batchStatus.textContent = `${summary}已尝试 ${attempted}/${targets.length}，读取完整 ${complete}，有缺口 ${partial}，失败 ${failed}${skipped ? `，未扫描 ${skipped}` : ""}。`;
  if(saving)batchStatus.textContent+=`已确认保存 ${savedVolumes} 盘的观察报告，新增未分类候选 ${inserted} 组，重扫已有 ${revisited} 组${failed ? "；失败盘未收到保存成功确认" : ""}。点击“查看已保存未分类候选”可进入暂定库。`;
  if (first) showBatchReport(first.report, first.trigger);
}

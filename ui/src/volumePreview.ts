import { invoke, isTauri } from "@tauri-apps/api/core";
import "./volumePreview.css";

// This isolated entry has exactly one read-only native method. It never
// supplies a catalogue path, writes scope settings, or fabricates metadata.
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
const status = document.querySelector<HTMLParagraphElement>("#status")!;
const suggestion = document.querySelector<HTMLParagraphElement>("#suggestion")!;
const list = document.querySelector<HTMLUListElement>("#volumes")!;
const panel = document.querySelector<HTMLElement>("#preview")!;

const native = isTauri();
if (!native) {
  button.disabled = true;
  status.textContent = "需要原生 Windows 预览入口。普通浏览器不能读取本机盘符。";
}
let nextId = 0;
let busy = false;
const malformed = "无法核对原生接口的返回格式，请重试。";
const ioError = "无法获取本机盘符列表，请重试。";
const nativeError = "无法读取本机盘符，请重试。";

class PreviewFailure extends Error {}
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
    list.append(item);
  }
  list.hidden = false;
}

button.addEventListener("click", async () => {
  if (!native || busy) return;
  busy = true;
  button.disabled = true;
  panel.setAttribute("aria-busy", "true");
  button.textContent = "正在读取…";
  status.textContent = "正在读取本机盘符信息…";
  list.replaceChildren();
  list.hidden = true;
  suggestion.hidden = true;
  try {
    display(await readNative(++nextId));
  } catch (error) {
    // Do not surface untrusted native exception text or malformed payloads.
    status.textContent = error instanceof PreviewFailure ? error.message : nativeError;
  } finally {
    busy = false;
    panel.setAttribute("aria-busy", "false");
    button.textContent = "重新读取本机盘符（只读）";
    button.disabled = false;
  }
});

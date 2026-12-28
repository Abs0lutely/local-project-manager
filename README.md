# 盘点 · 原生重构开发分支

「盘点」是一个优先服务 Windows 的本地软件和项目管理器。它在选定的目录中发现线索，让人核对主程序、组件、工作树和共享依赖；同目录不等于同一软件。完成扫描并不等于登记资产。比如一个目录里有多个程序，结构证据可以触发“请选择”的问题，但不证明哪个一定是主程序。

**这是可审查的开发源码，不是 RC2、不是稳定版，没有替换主线。** 旧 RC2 和这个 Rust / SQLite / Tauri 分支有各自的代码和测试历史。这里的 V124R2 是内部算法检查点，不是安装包版本；manifest、部分包名和窗口标记仍保留先前版本编号，以免改变既有协议。

## 从哪里读

| 目录 | 用途 |
|---|---|
| `crates/lpm-scanner`、`crates/lpm-session-evidence`、`crates/lpm-os-win` | 有范围和预算的扫描，区分文件身份与名称线索，读取已授权的 Windows 来源 |
| `crates/lpm-rules`、`crates/lpm-core` | 分类规则、候选和登记流程、预览/确认/撤销、运行与备份相关逻辑 |
| `crates/lpm-library-query`、`crates/lpm-discovery-read`、`migrations/` | 项目库和发现中心的查询、SQLite 结构迁移 |
| `crates/lpm-cli`、`crates/lpm-desktop`、`ui/` | 命令行、Tauri 原生桥及 React/TypeScript 界面 |
| `qa/`、`validation/`、`packaging/` | 测试驱动、历史 Windows 资格工具、带保护的实验安装配方；不含安装程序或真实台账 |

### 构建和安全试跑

使用 Rust stable（冻结源码限定验证使用 1.100.1），Node.js 22.12 或更新的受支持版本；桌面构建另需 Windows C++ Build Tools/WebView2 等 [Tauri v2 前置依赖](https://v2.tauri.app/start/prerequisites/)。以下在仓库根目录执行：

```sh
cargo build --locked -p lpm-cli
cargo test --locked -p lpm-core -p lpm-cli
npm --prefix ui ci
npm --prefix ui run build
cargo run --locked -p lpm-desktop --features desktop
```

首轮仅使用新的空白测试台账，勿将开发版直接用于唯一的生产数据库。在 Windows 上，命令行程序是 `target/debug/lpm.exe`。不需要桌面的贡献者可只构建 CLI 并运行合成测试。此分支没有附带第三方运行时二进制，也不会自动装浏览器。

### 当前检查点的一个可复现测试

Linux 下先构建 CLI，再运行以下命令，末尾的路径必须尚不存在；驱动仅创建自己的合成目录、PE 结构和 SQLite 测试库，不执行扫描到的程序：

```sh
python3 qa/check-v124r2-manual-boundary.py target/debug/lpm test-output
```

包括目录证据不足、仅有程序自述、两个名字指向同一物理文件、扫描后文件变化、精确文件的预览/确认/撤销和 16 个长文件名。末尾如报告 **SKIP**，仅表示没有传入经验证的旧 V124 R1 CLI，未执行跨版本预览失效断言；使用 `--previous-cli PATH` 可启用。其他历史脚本部分依赖单独的冻结测试语料、旧 CLI 或浏览器夹具，不随此分支提供，不能把它们统称为可一键复跑的 CI。

## 本次公开化副本的检查

逐项核过 628 个冻源成员；校验公开树 Cargo 的工作区元数据、所有本地 crate 路径及 Rust 编译期资源路径，解析 Python、TOML、JSON。使用冻结依赖，对公开 UI 源码重新运行了 TypeScript 检查和 Vite 生产构建。合成 PE 字节与冻源相同；用原冻结 Linux CLI 和新的公开测试适配器在一个空测试库完成一次扫描，自动登记为 0。

**公开树并未重新全量编译 Rust 或进行 Windows、浏览器和安装器实测**。资格目录、测试资源的表示和图标已变更，原 Windows 资格二进制不能冒充由本提交逐字构建。

## 已知结果和空白

下列是**原冻结源码**的历史结果，不是公开树在各平台重新通过的证明：

- Linux 的当前人工归属边界测试记录 58 项；独立检查原 46 个布局全部通过，额外冻结的 24 个布局全部通过。仅说明这些案例成立，不能推断真实电脑上分类总是正确。
- 历史通用回归有 40 个布局、460 条断言：450 通过，10 条与 R02 归属和关系相关的旧失败仍在。不要把“无新增失败”写成全绿。
- Windows x64 CLI 资格程序曾交叉构建；V124R2 没有同版真实 Windows 27 根回归结果。真实桌面窗口、安装/卸载、同版 Setup 及分支 CI 均未验收。这次是源码提交，没有安装包、Release 或标签。
- 完整验收签署仍为需求 0/68、验收案例 0/31、里程碑 0/8。旧版真机测试不能转记给本版。
- 接下来先补 Windows 同版对照，检查哪些应询问、哪些不应询问，以及是否误登记；再走实际 GUI 的预览、确认、撤销和安装/迁移闭环。替换主线应另行评审，而不是本分支的默认下一步。

## 快照与再分发

原冻结源码包 SHA-256：`8d7da984acd5870b2d1d415d6c4f87aa03c667bf3deb76a82b6e25e2b4b27cbe`。公开树不包含原需求包、使用者的目录与数据库、原始日志、真实测试清单、旧版安装包或已经停用的源码副本。变动说明见 [公开化说明](PUBLIC-SOURCE.md)；逐文件哈希见 [清单](SOURCE-MANIFEST.json)。

## 许可证

自本次许可证变更起，本分支的盘点自有代码采用 [PolyForm Noncommercial License 1.0.0](LICENSE)。源码公开，可按许可条款用于非商业目的；不在许可范围内的商业使用须另获授权。

截至 `3978b6739d0c0ddead0227316d821b873ca427ab` 已按 MIT 发布的版本不受本次变更影响，已获得的 MIT 授权继续有效。原版权声明和许可全文见 [历史 MIT 许可证](licenses/legacy-MIT.txt)。

第三方代码、依赖、工具生成内容及另有声明的材料不因本次变更而改换许可，仍按各自适用条款使用；参见 [npm 许可文本](licenses/npm)、[Rust 许可文本](licenses/rust) 及相应上游声明。

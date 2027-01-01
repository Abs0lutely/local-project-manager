# C3 · 普通项目库专属配套纠错 → 局部规则建议（只读）

本票只完成普通项目库现有「归为配套组件」纠错的学习提示；**不创建规则草案，不做模拟或启用，不改识别、归属、类别、启动、物理文件及高级规则优先级**。不迁移（schema 25），不把普通暂定候选注册成高级资产。需求依据：原 05 文档 §3.2 L50–52 的 assign_parent/mark_bundled 和“同类纠错两次提示”；01 L34 的限定范围规则、04 REQ-DIS-05 的冲突待审只作后续规则设计约束。

## 第一票可证明的支持范围

- 019 事件表的现有快照仅有对象身份、候选 ID、路径、类别、来源和报告摘要，不能凭历史名称声称结构相同。使用最近**两次**普通 exclusive-component 事件（都必须仍为 active assign），在当前投影中复核各自唯一主体、唯一配套身份与事件保存内容，并绑定 **同一个最新、完整、无覆盖缺口的浅扫报告**。历史报告更新（包括同摘要的再保存）、未确认或不同报告均不给建议。
- 第一票仅纳入独立正证据都存在的结构：已验证 Node/Rust 项目根 + 严格位于该项目根下的另一个已验证 Obsidian 资料目录。比较项目验证的清单/源入口类型和相对位置（包含 Vite、Rust 源目标等必要结构）以及资料的 .obsidian 标记、配置见证和笔记身份，比较精确的目录段级相对关系。两个语义样本必须同根/同报告、不同物理父、不同物理子，所有正证据物理 ID 也不得重用；路径名、人工类别和未知手补条目单独不足以构成依据。
- 检查当前双方身份/类别一致、未忽略、无独立钉选、其他显式归属/共享/合并/交付物冲突。撤回、旧/不完整报告、同名替换、同父重复、最新异结构/异范围均不提示。不跨历史撤回寻找旧样本凑数。实际子资源还未确认时不会自动附属（第三组仍在原类别）。
- Windows 查询只按已保存、已核根及对象的路径重新核验根/目录物理身份与目录时间，以及小清单哈希和已验证源入口的元数据、资料标记/配置文件身份。已有资料证据未保存笔记文件路径，**不能宣称重新打开该笔记或核实全部当前结构**；仅使用保存时的笔记身份证据，绝不读取笔记正文或遍历额外文件。非 Windows 测试只验证保存的扫描结构，不宣称实时 Windows 身份。
- UI 项目库显示“发现配套纠错建议（2 次已确认）”，可展开核对范围、结构、相对路径和两组确认样本；无创建/应用按钮。其他尚不支持的结构继续正常手工纠错。只有普通窗口支持此只读RPC `scope.simple_component_rule_advice({expected_revision})`，扫描进行中拒绝，版本改变拒绝；高级入口明确没有该方法。读取 SQLite 所有表零写入。

## 可复现验证

```sh
cargo test --locked -p lpm-core --lib ordinary_component_advice -- --nocapture
cargo test --locked -p lpm-desktop --lib ordinary_component_advice_boundary -- --nocapture
npm --prefix ui ci
npm --prefix ui run build
node validation/c3-component-advice/audit.cjs
```

Linux 独立验证可从真实目录扫描并分类，生成仅用于 QA 的保留观察（Windows 路径显示标签与显式历史样本在测试代码中生成）。Windows 专属归属写入函数在 Linux 正确拒绝；**不伪称 Linux 已真实完成两次 Windows 确认**。测试脚本先通过生产程序真实观察该拒绝，再向这一个隔离合成台账插入两条从实际扫描证据产生的 QA 历史事件。浏览器的建议查询、第三组仍独立、重开和撤回走真实普通 RPC，不模拟返回值。每个建议请求前后比较 70 个表的行数及摘要，真实快照和物理文件哈希保留。浏览器及测试夹具已有前置双环境限制。

```sh
export PANDIAN_COMPONENT_ADVICE_FIXTURE=/absolute/new-component-advice-fixture
cargo test --locked -p lpm-core --lib ordinary_component_advice_renderer_fixture -- --ignored --nocapture
cargo build --locked -p lpm-desktop --example qa_batch_category_bridge
python validation/c3-component-advice/browser.py target/debug/examples/qa_batch_category_bridge ui/dist "$PANDIAN_COMPONENT_ADVICE_FIXTURE" /absolute/new-component-advice-browser-evidence
```

需另行通过 Windows 真机：G 盘新隔离目录，使用现有普通选择目录扫描生产路径；三套 Node 项目内 Obsidian 配套，逐个在真实 GUI 确认前两套、提示可查看但第三套不变、关闭/重开、撤回后提示撤销。随后不同结构/同物理重复等负例必须继续不生成建议。不修改任何旧测试目录。普通接口新增静态核验只查普通 allow-list/参数和实际 UI literal call；原 qa/audit-native-rpc.cjs 只查高级映射，本票如实报告其差异，不能伪装全绿或把普通方法塞入高级白名单。

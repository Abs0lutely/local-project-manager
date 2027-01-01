# C3 普通配套纠错建议 → 保存禁用规则草案

依据原需求 05 §3.2（assign_parent/mark_bundled 的同类纠错学习提示）、01 L34（限定范围个人规则）、04 L11/L97（声明式规则和应用前审核）与最终计划 C3。此票完成**只保存和查看历史禁用草案**，不实现模拟或激活、自动归属和优先级引擎。

- 普通项目库的已核两次配套纠错建议展开后，可预览禁用草案，取消不修改台账；明确确认仅保存一份。请求仅有当前 revision；确认另带服务端预览 digest 与 confirm。客户端不能传路径、条件、证据或规则正文。
- 服务端在确认的同一个立即写事务中重新检查当前 revision、活动扫描、从上一票实际 derive 获得当前建议及来源、限定范围、两组已核物理对象及结构。两次不同时间的读不被拼装成写入。陈旧预览、错误 digest、未确认、重复同物理范围/结构条件、撤回后的旧建议均拒绝。
- 复用 recognition_rule_packs 的 personal + disabled、operation_journal 的一个新操作类型和一个 catalog revision 更新。新增独立 manifest format ordinary_component_draft_v1，仅历史展示，旧已登记项目的 v101 .exe/CLI 草案与现有启停/模拟/撤回均不接收普通新格式。现有识别规则页分流显示。单份草案保存和读取使用相同的 65,536 字节上限（UTF-8 字节，不按字符数）；不会返回保存成功却无法读回的超长草案。没有 formal 资产、scan_root/session、运行入口、分类、文件或其他归属写入；无迁移，不新增外部包或依赖。
- 草案中的两组源、范围、结构为保存时历史证据。Windows 当前建议依旧执行原有的有限实时重查（笔记未逐个重新读取）；草案列表不能伪装为当前可信识别。“禁用”不能通过旧接口激活或模拟，源关系之后撤回也不自动改变草案。
- 旧流程回归：用明确的历史旧 V101 行及对应旧日志格式作为隔离 QA 夹具，真实执行混合列表与原 V101 撤回，前者及新草案均不乱改。现有外部原 R02 corpus 的全流程高级创建验收不是本票的云端证明，不伪造其生产步骤。

### 验证

```sh
cargo test --locked -p lpm-core --lib ordinary_component_draft_ -- --nocapture
cargo test --locked -p lpm-desktop --lib ordinary_component_draft_boundary -- --nocapture
npm --prefix ui ci
npm --prefix ui run build
node validation/c3-component-draft/audit.cjs
```

生产 UI 的实际 Chromium + 真实 Rust RPC 验证复用上一票专门合成的实际扫描夹具生成器。Linux 普通 native assign 实际拒绝，之后只向此隔离夹具植入两个来自真实已分类扫描的 QA 历史收据，不能宣称它们是 Windows 原生确认；普通草案预览/取消/确认、旧预览重放拒绝、普通撤回、全部70表校验和识别规则页重开走真实方法；实测预览及历史列表样本每行采用独立网格，路径不重叠或溢出。Windows 仍须用两次实际普通 GUI 归属进行独立真机验收。

```sh
export PANDIAN_COMPONENT_ADVICE_FIXTURE=/absolute/new-draft-qa-fixture
cargo test --locked -p lpm-core --lib ordinary_component_advice_renderer_fixture -- --ignored --nocapture
cargo build --locked -p lpm-desktop --example qa_batch_category_bridge
python validation/c3-component-draft/browser.py target/debug/examples/qa_batch_category_bridge ui/dist "$PANDIAN_COMPONENT_ADVICE_FIXTURE" /absolute/new-draft-browser-evidence
```

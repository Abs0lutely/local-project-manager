# 单个已确认资产「移出台账」验收（REQ-LIB-05）

## 需求、范围及契约

原14份需求压缩包 SHA-256 `509313c1e2f1a5d6226502967f9aabf1a3b94de28c8c803601f709a51c43e740`：
- 05-library-and-review-center，L11、L53：移出台账仅删除登记记录，磁盘不受影响，不自动生成个人规则；L33、L91：最新批次及全局修订号一致才撤销，不覆盖后改笔记。
- 03-ipc-and-cli-contract L85、L139、L160、L165：`assets.remove_from_catalog`，CLI `asset remove`、预览令牌与提交；随机256-bit，15分钟，GUI/CLI跨端有效，错误区分 Exit 5 / Exit 4。

正式「项目库 → 已确认资产 → 条目详情 → 移出台账」按钮打开明确预览，显示名称、登记位置/入口、知识关联及候选数量；确认后刷新正式项目库。「最近移出台账」区域读持久批次，可在重新打开应用后撤销（若其后未编辑/扫描/再执行其他改库动作）。不修改普通浅扫、分类、C2、入口执行、原测试目录。普通盘点观察和既有的独立个人分类保留；这不是忽略、归档、卸载或清理。

- 仅一个活动的独立正式资产，支持其自有部署、入口、无外部环境关联的入口意图、文件与大小记录及备注/标签等。受影响的已接受候选回到待审，知识资料全文及修订/附件保留，暂解除本条的 FK 关联；撤销恢复原资产 ID、部署/入口、候选及知识关联。
- 有跨资产关系、共享环境、运行历史/日志、启动组合、Git、更新渠道、归档/隔离的 FK、知识文档跨资产、明确工作流/视图/定时任务/授权或个人规则 ID 关联，拒绝并提示。扫描中的普通活动也须完成后再移出。独立普通观察/既有路径规则不等于正式资产关联；不修改这些记录。
- 目标文件缺失/离线不阻挡纯逻辑移出；不检查其当前路径/身份，不执行目标文件。办理移出前只读取台账和生成自带校验的台账恢复点（不是项目文件备份）。一次恢复快照上限32MiB；超过则明确拒绝。较复杂关系过渡、批量移出以及正式资产与普通观察的统一不是本票。
- 删除后，原接受记录不留「accepted + 无目标」悬空状态。重新扫描可能再发现，同样需明确登记为新的资产；没有新增忽略规则。随后再编辑任何项目，旧撤销严格失败；已撤销的记录仍可正常浏览。

IPC:
```
assets.remove_preview({asset_ids:[ID], expected_revision?})
assets.remove_from_catalog({asset_ids?:[ID],expected_revision?,confirm_token,confirm:true})
assets.remove_recent({})
review.undo_batch({batch_id,expected_revision,confirm:true})
```
CLI:
```
lpm --data-dir <catalog> --json asset remove preview <ID>
lpm --data-dir <catalog> --json asset remove apply <TOKEN>
lpm --data-dir <catalog> --json asset remove recent
lpm --data-dir <catalog> --json review undo '{"batch_id":"...","expected_revision":123,"confirm":true}'
```
另提供 `asset remove-preview JSON` 和 `asset remove-apply JSON` 供跨端自动化。目标数组暂限一个；令牌本身绑定实际台账文件物理身份、目标、修订与完整被影响行的摘要。审计 actor/pid 不是授权边界。校验令牌→预览安全检查→恢复点→立即事务内原子消费→重新计算完整摘要→删除/批次/日志；失败回滚业务变化及令牌消费。独立025表保留之前确认表的结构和历史令牌，没有执意重建旧表。

## 可复现验证

在独立源代码副本下：
```sh
cargo build --locked -p lpm-cli
cargo build --locked -p lpm-desktop --example qa_remove_catalog_bridge
cargo test --locked -p lpm-core --lib remove_catalog_upgrade::
cargo test --locked -p pandian-review-commit -p pandian-m1-library-query -p pandian-native-catalog-bridge --lib
cd ui && npm ci && npm run build
```
正式父 SHA `ae255ac78c5294bbfcdaec4549aa5e6ab905c2f6` 须另工作副本、另 Cargo target 编译 schema 24 CLI。不能用当前候选或共享构建产物冒父版本。新增 QA 仅使用新建合成目录和台账，且从不执行其中 EXE 文件：
```sh
python qa/check-remove-catalog.py <25-cli> <exact24-cli> <25-qa_remove_catalog_bridge> <new-output>
python qa/check-remove-catalog-renderer.py <25-cli> <25-qa_remove_catalog_bridge> ui/dist <new-output>
```
第二条要求 Chromium/Playwright，构建的实际 React 页面由生产 Rust dispatch 提供真实数据库请求；只模拟普通壳状态、导航、事件和普通观察传输，不是正式 Windows WebView/OS 真机。若 Chromium 已安装在非默认位置，指定 `PANDIAN_CHROMIUM`。**不支持工具时不得宣称真实浏览器验证**。

若 Chromium 缺失，可用隔离安装的 `jsdom@26.1.0` 对最终构建的 React 模块做真实 DOM 事件行为检查；不是浏览器布局/截图/Windows:
```sh
npm install --prefix <new-qa-deps> --ignore-scripts --no-audit --no-fund --save-exact jsdom@26.1.0
node qa/check-remove-catalog-dom.mjs <25-cli> <25-qa_remove_catalog_bridge> ui/dist <new-qa-deps> <check-remove-catalog.py-output/ledger> <new-dom-output>
```
这个替代 QA 复制的是上一条合成台账，打开生产 bundle，点击真实 UI 控件，并把真实请求交给 Rust desktop dispatch。三个独立 Node 进程核对取消→确认移出→重开→撤销→重开；没有模拟本票业务响应。


## Windows 必须补齐的实际资格门禁

仅在用户本机已在线且允许测试时，用 G 盘现有专用测试根下全新隔离子目录（不改已有测试目录、不用个人真台账）。用正式父和新候选各自 Win-x64 编译产物，确认目标 schema 24/25，记录源码 SHA、EXE SHA、健康、UI实际过程；保留旧台账原件。
1. 以正式父生成两条不同位置的已确认正式主项（可在隔离目录建两个 README 声明的惰性 PE 头程序，绝不要执行），编辑一条备注/标签；如已有父版本生成文件，应另取副本做资格升级。
2. 首次新版打开该24库走真实升级，核迁移前 verified backup、健康/FK、真实业务行以及旧令牌保留；升级期间故障回滚以真实新迁移 Rust 控制用例/Windows qualification 复现。
3. 在真实 Windows 桌面程序点击项目库，分类选择「已确认资产」；查看两项、进入所需详情，点击「移出台账」，核对预览文字和实际路径；点取消为2项、再确认后为1项。检查目标真实文件名、文件ID、SHA-256保持不变，台账候选进入待审，未添加规则。
4. 完全退出/重开，已确认资产仍为1项；点击「撤销本次移出」，恢复2项、原ID/路径/入口/笔记资料；再次退出/重开，2项持久。不能只测IPC。
5. 在隔离库补 API 正负证据：过期、伪造、跨库、重放、后编辑拒过期撤销、真实关系阻止、故障注入回滚。缺失位置仍可移出和撤销；实际扫描重新发现，不自动登记、不永久忽略。不做全盘或运行任何惰性合成程序。
6. 新数据库的 schema 25 健康、原已确认搜索与高级发现可用；不改变原 C2 门禁。Windows 实机验收前不能宣布此票已发布/验收。

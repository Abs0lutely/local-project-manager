# R07 可信本地具名入口：formal 扫描专项
本票只改变 builtin `portable.declared` 成功的 `rule_evidence/auto_recommended` 具名本地正收据中的默认入口猜测：具名入口主候选且锁定；同一组其余无独立物理/来源/人工证据的默认 primary 改 unknown + requires_review。继续可见、待核；不是断言这些文件都是包装、附属、维护或无用。文件物理归属、kind/form/purpose/confidence、原本地声明 receipt、规则语法和普通产品投影都不变。没有自动运行或登记。
依据原04 L89四维、R07 L159来源、R04 L156双日常/维护、R12 L164无EXE项目和手动脚本、R13 L165人工决定保护；06 REQ-RUN-01 每部署入口与维护隔离。
## 复现
在 exact 父 208ba14d7833a67b4d7de26662391460ec87f2a0 和候选各 `cargo build --locked -p lpm-cli`（可用本地 lock 缓存加 --offline；各保存独立二进制，勿覆盖）。
- `python qa/check-issue5-entry-role.py /actual/base/lpm /new/base-output --baseline`
- `python qa/check-issue5-entry-role.py /actual/candidate/lpm /new/candidate-output`
- `python qa/check-issue5-entry-role-existing-catalog.py /actual/base/lpm /actual/candidate/lpm /new/existing-output`
- `cargo test --locked -p lpm-core --lib source_declaration:: -- --nocapture`
两Python测试只在新隔离输出目录构建合成样本/SQLite；脚本、EXE、源码均惰性，绝不运行。第三项显式的 QA 审阅登记行为只作用于合成台账。这些断言专门针对实际 Linux formal 复现；Windows 原生证据阶段可能已把附加入口保留 UNKNOWN，不能强制期待旧版出现与 Linux 相同的 key 漂移。若后续在 G:\dot-software-tests 独立目录检查 Windows，请记录实际两版角色并保留 OS 原生证据，禁止执行 fixture。不需 Codex，不需全盘或改真实库。
验收：原例、文件名排序更早 aaa-launch.cmd、反向具名 CMD 后加 AAA.exe，在完整观察/真实SQLite之父子三阶段对照中只有具名候选获 primary，其余无明确角色可见 unknown，均 requires_review；新的无人工决定候选在增加排序更早入口后 key 保持不变。R04明确两入口以及 R12 项目、独立手动脚本、既有来源类别、人工独立 pin、否定/冲突/缺名/摘来源保持原口径。系统原生/人工/规则包入口证据保留（Linux测试以实际本地来源收据 + 明确合成的 native 证据验证防降级，不冒充 Windows 原生证据）。对旧台账猜测的第一进入口改变，候选 staging key 可能一次变化并出现 new；物理对象相同，显式再次审阅复用原资产而不重复登记或覆盖人工/原 locked entries。新显式登记仅写已确定具名主入口，未核角色仍见于发现观察。无首选执行授权。不能用此专项替代 Windows普通/C2、全部产品回归或运行授权。

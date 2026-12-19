# SPEC-1054：V2 顺序容器元素访问的影子对照

> **性质**：变更合同与验收账本 · **状态**：in-progress · **读取时机**：核对顺序容器元素与整根权限时 · **唯一真源**：本批范围及验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | Phase 3 只读影子及离线验证 |
| 批准依据 | 用户要求沿 V2 路线继续开发，复用已有工作并本地合流 |
| 前置 Spec | SPEC-1045、SPEC-1046 |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

在 [V2 路线](../../proposals/v2-kernel-roadmap.md) 的对照阶段，核对现行前端对顺序容器下标与整根访问的处理。以同轮定型事实证明直接名称根、可变元素和逻辑下标。只有在证据充分的调用内区分下标，保持所有权检查器为唯一正式判定者。

## 2. 验收

- [ ] 对照 `sequential-containers.ko::containers`、`basic.ko::containerPass` 及现有元素写入、借用、捕获的正反例。预先复现两项范围外。只有逐例匹配后才修订门禁名单。
- [ ] 中立输入与结构校验明确区分元素、整根和字段。在同一调用中仅不同的已知逻辑下标能证明不重叠。同值异写、未知下标与整根的重叠均要有反例。
- [ ] 元素写入不更新根的可用性或可变性。只读根、受限捕获、已有整根借用、先移出、根赋值及变异成员的错误码与区间逐项核对。验证未获证明的访问保守退出。
- [ ] 独立复核、定向回归、影子语料对照，记录局限和未执行项。

## 3. 非目标

不解释 Guide 的留白，不改变正式检查、诊断、标准库、生成代码或 ABI。不将静态对照作为生产接管批准。多层下标、成员根、跨语句的下标分离及含提前退出或未建模副作用的实参不在本批扩展范围。

## 4. 验证依据

- 从 `cd2813ceb` 合流独立工作树的内核、投影和重放适配。两份既有输入 [containers](../../../crates/lang-frontend/tests/fixtures/phase2/type-pass/sequential-containers.ko) 和 [containerPass](../../../crates/lang-frontend/tests/fixtures/phase3/ownership-pass/basic.ko) 原先各有一个函数因不可变绑定退出对照。先用同源重放逐函数断言，再运行 CLI，分别得到 1/1、8/8 一致。门禁只删除这两项旧豁免，最低一致数从 2,354 提至 2,356。
- [元素描述符](../../../crates/lang-frontend/src/ownership_checking/kernel_projection/element.rs)核对同一轮接收者与下标身份。复用现有整数语法折叠，覆盖分组、正负号、不同进制同值、未知下标及整根重叠。类型与容器能力由宿主证明，[中立输入](../../../crates/lang-frontend-kernel/src/input.rs)不使用源码拼写判断下标。内核拒绝字段、接收者和元素互相混用的畸形输入。
- [调用与赋值对照](../../../scripts/loan_kernel/phase2_replay/tests/general_element_access.rs)对拒绝例仅交付正式首条诊断，避免后续错误掩盖主区间差异。先在根名处核对已移出，再核对下标、替换右值与写入。隐藏保留分别用根名和完整实参报告不可用和冲突。下标受闭包独占持有时，失败的实参不建立新的元素借用。
- 复审发现嵌套保留会丢失根名，已有独占捕获又会缩短冲突区间。实测修复两类错误，并补充按值复制下标的 `insertAt`、`removeAt`、`swap`，独立丢弃移动专属元素和下标求值移出容器的反例。合流时先复现 [SPEC-1049 的实参边界](../../../crates/lang-frontend/tests/ownership_borrow_origins.rs)退化，再恢复局部来源守卫。
- 在 [A05](../../../scripts/loan_kernel/phase2_replay/tests/call_diagnostics.rs) 和 [B05](../../../scripts/loan_kernel/phase2_replay/tests/b05.rs) 把整根实参篡改成未知下标元素。两处旧核对均未检测到变异，现分别在诊断和槽位核验时拒绝。
- 如果前序实参已交付根，下标读取失败不能掩盖根名处的 L0131。前序实参仍借用同一元素时，尝试移出先报 L0135，若可证明为不同元素则报 L0136。失败不清空根，也不能成为下一次移动的来源。[内核回归](../../../crates/lang-frontend-kernel/tests/element_access.rs)分别覆盖普通判定、逐条诊断、循环和整根专用查询。[清理来源校验](../../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/call_targets.rs)也独立拒绝伪造的元素标签。
- `eat(xs.size, xs[0])` 与 `spaced(xs[1], xs.size, xs[0])` 的最后一个形参按值接收移动专属元素。把中间的 `size` 折成整根借用会将 L0136 错报成 L0135。直接容器的这次读取不延长借用，早先的共享元素仍保持自己的区间。前序已独占或交付的操作数仍按原顺序处理。

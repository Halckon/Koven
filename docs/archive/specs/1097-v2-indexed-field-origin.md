# SPEC-1097：V2 带下标的借用返回与前序字段移出

> **性质**：变更合同与验收账本 · **状态**：done · **读取时机**：核对带下标的借用返回与局部初始化实参冲突时 · **唯一真源**：本批范围和验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 3 只读所有权影子，复用同轮 Phase 2 事实 |
| 批准依据 | 用户要求沿 V2 路线持续开发，复用已有工作并在本地合流 |
| 前置 Spec | SPEC-1066、SPEC-1073、SPEC-1088 |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

接续 [M2 来源与调用对照](../../proposals/v2-kernel-roadmap.md)。局部以自有结果的直接调用初始化，初始化中先借用再按值交付同一移动专属字段。后续借用返回的辅助实参从顺序容器读取，真正的返回来源是该局部。复用现有字段权限判定与已解析的实参绑定，验证初始化中的冲突不会被后续的来源错误覆盖。

## 2. 验收

- [x] 复用 [SPEC-1066 的双入口测试](../../../crates/lang-frontend/tests/ownership_borrow_origins.rs)，先复现旧版投影退出。核对冲突 L0135 的完整区间和标签，及后续 L0162 的位置。
- [x] 区分实参源码顺序和形参绑定，覆盖更早的根不可用、同型不同根或字段、具名实参和分组。未证明的转换、借用局部、元素本身作来源、嵌套调用和隐式持有继续排除。
- [x] 保持原有按实际求值顺序报告移出错误的内核约定。复核下标样本与相关定向目标，确认正式诊断未改变。
- [x] 独立复审、联合回归、文档门禁与本地合流。

## 3. 非目标

不改变 Guide、正式诊断、E2/E3 和生产接管条件。不将读取元素的能力扩展为证明元素可以提供返回来源。

## 4. 复现与实现边界

- 基底 `e1128865f14332c92a4272e499b0225e71b2f7ac`。先改 `shadow_indexed_return_does_not_hide_a_borrowed_fields_conflict_on_value_delivery` 的预期，单独运行失败，旧投影返回 `general: borrowed result without a proven source`。首例与 SPEC-1073 的 `indexed1066.ko` 仅差末尾换行。正式 L0135 指向 `inner` 的 `413..418`，首个借用标签覆盖 `w.inner` 的 `402..409`。随后 L0162 指向 `pick(xs[0], b)` 的 `428..442`，声明来源为 `a` 的 `327..328`。修改前后的正式区间与标签一致。
- [借用返回投影](../../../crates/lang-frontend/src/ownership_checking/kernel_projection/borrow_return.rs)按同轮绑定的实参下标识别按值字段，核对调用确为普通局部的直接初始化、无接收者且返回自有 MoveOnly 值。只处理无需转换的 MoveOnly place，借用可取直接名称或一级字段，按值交付限于有声明及权限证据的一级字段。重叠与根权限仍由原调用投影和内核检查。分组接收者的证据仅用于这次初始化。
- [双入口边界](../../../crates/lang-frontend/tests/ownership_borrow_origins/indexed_fields.rs)另复现初版遗漏的独立根读取。已经移出的 `prior` 先于同字段冲突求值，正式诊断依次为 L0131、L0135、L0162，内核先报 `LOAN_UNAVAILABLE`。SPEC-1066 另有返回调用自身的实参已移出，正式列表先列 L0162，内核仍按源码顺序先报该实参的 L0131。兄弟字段、异根及反向交付保持 L0132，借用根保持 L0133。

## 5. 定向验收

使用独立 Cargo target，设置 `CARGO_PROFILE_TEST_DEBUG=0`。以下 Cargo 命令均附 `--offline --locked --jobs 1 -p lang-frontend`。

| 验收项 | 测试目标或过滤器 | 实测 |
|---|---|---|
| 原样本与实参边界 | `cargo test --test ownership_borrow_origins shadow_indexed` | 旧版 2 项失败、7 项通过、17 项未选。补充独立根后初版 1 项失败、10 项通过、17 项未选。修正后 11 项通过、17 项未选 |
| 来源和延续 | `cargo test --test ownership_borrow_origins --test ownership_borrow_result --test ownership_borrow_continuation --no-fail-fast` | 28、14、14 项通过，无忽略或过滤 |
| 静态检查 | `cargo clippy --lib` 附上述三个测试目标和 `-- -D warnings`，改动文件 `rustfmt --edition 2024 --check`，`git diff --check` | 通过 |

本片未跑全量测试、CLI 或远端 CI。独立复审和合流证据另记。

## 6. 独立复核与合流

- 独立复审选取 11 个下标回归，17 项未选。另对 2,520 份通过类型检查的输入作对照，2,122 一致，398 范围外，无分歧。另 128 份标识符输入未通过解析，不计入所有权结果。244 份正式列表先列来源错误 L0162。逐项核实可比输入中的首个访问错误位置及 L0135 的首个冲突来源，保留 [SPEC-1066](1066-v2-indexed-arguments.md) 对已移出实参的判定次序。
- 将两种来源形态、三种顺序容器、具名顺序、同型根及前序移出交叉组合。新组共 144 份，原 48 份一致，96 份范围外。合流后 144 份均与正式首错一致。SPEC-1073 的 304 份同调用样本中，余下的下标一例也已进入一致对照。另 27 份跨语句持有和 240 份多级字段变体均一致。
- 复用原下标样本两组，按正式完整诊断对照分别为 67/97、35/56，其余 30、21 份仍在范围外。强制只喂入正式第一条诊断时，分别有 12、4 份先列 L0162，内核先报实参已移出的 L0131。前后相同。没有把匹配列表中的一条诊断记为与列表第一条一致。
- 定向命令与合流候选身份见 [SPEC-1098](1098-v2-selected-shared-roots.md)。

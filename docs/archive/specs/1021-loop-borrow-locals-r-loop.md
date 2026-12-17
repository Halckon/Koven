# SPEC-1021：启用循环体内的借用局部（Guide v0.94 R-loop）

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护循环体内借用局部的所有权检查、L0164 适用范围或其影子对照时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 3（所有权检查）；Phase 4 lowering 不变，非 no-carry 形状的 native 构建暂报 UnsupportedNode |
| 语言规范 | 启用 [Guide v0.94](../../guide/README.md)：[循环体内的借用局部](../../guide/10-ownership-borrowing-drop.md#循环体内的借用局部) |
| 批准依据 | 2026-12-18 用户裁定 Q1–Q3 并确认“启用”，见 [v0.94 启用账本](../migrations/v0.94-enablement.md) |
| 前置 Spec | [SPEC-1018](1018-ownership-shadow-loop-borrow-local-unsupported.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 是（v0.94） |

## 1. Goal

v0.93 中，循环体内的借用局部只要不在 fresh list body 或 no-carry 专用证明之内，就一律报 L0164（“受限借用路径尚无完整 origin/终止证明”）。按[候选与裁定记录](../guides/v0.94-candidate.md)，v0.94 启用 R-loop：借用局部每轮在声明处建立；按受限 last-use 结束，不能证明时持有到所在词法 scope 退出；本轮新建的借用不跨过所属循环的下一轮入口。`for` 循环 binding 作来源时，首批只接受顺序容器的单名称 element binding 本身。

## 2. 范围

- **规范**：v0.93 快照与启用账本；Guide 10 新增“循环体内的借用局部”一节；Guide 12 写明 element 子借用的清理顺序；Guide 15 新增 v0.94 启用边界；当前版本引用改为 v0.94。
- **前端**（两个入口：编译单元检查器 `compilation_unit/dataflow` 与单文件检查器 `checker`）：循环体内借用局部的 L0164 闸门改为只在来源超出首批范围时报告（`loop_borrow_source_supported`）。来源经借用局部链归一后，不是循环 binding 时由通用规则判定；是循环 binding 时只接受顺序容器单名称 element binding 本身。Map 解构 binding、value class 解构分量、element 的投影与其他 provider 的 binding 继续报 L0164，消息改为 “borrow result loop source is not yet proven”。条件建立（“borrow binding control-flow origin”）与闭包捕获（“borrow result capture continuation”）的 L0164 闸门不变。fresh list body 与 no-carry 的专用证明仍优先。
- **影子对照**：投影去掉循环内借用局部的闸门，撤销 SPEC-1018 的分类与随机差分生成器降权；随机差分汇总中的 `frontend_unsupported` 计数保留。
- **已知限制**：[已知限制页](../../tutorials/known-limitations.md#循环体内的借用局部)登记 native 构建失败与绕行写法，由 `check_known_limitations.py` 实测。
- **测试**：前端 R-loop 正反例与首批范围外清单；把循环内借用局部当作必然出错夹具的旧测试改用条件建立的借用；two-source no-carry 候选测试改为“两种源码都接受，只有同源计数分支取得 no-carry 证明”；回放与 CLI 测试改为对照判定。

## 3. 非目标

- 条件建立、被闭包捕获、可重绑定的借用局部；Map 解构、value class 解构分量、element 投影与其他 provider 的 binding 作来源。
- 非 no-carry 形状的 native lowering（Phase 4），留给后继 Spec。
- 更精确的循环内 last-use（完整 CFG/NLL）。
- 循环内以移动专属元素下标为初值的借用局部按元素移出投影（SPEC-1008 只在循环外），影子仍报告范围外。

## 4. 验收

- [x] 规范：Guide 10、12、15 条文与启用账本；v0.93 快照可逆还原逐页一致。
- [x] 前端正例、反例与首批范围外清单逐例通过，反例主区间与内核拒绝点一致。
- [x] 前端、CLI、回放、文档与脚本测试通过；全仓门禁零分歧；随机差分（恢复原权重）零失败；conformance 门禁通过。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| v0.93 快照可逆还原 | 16 页逐页一致 | 链接反改写后与 main `9a9e31b00` 的 `docs/guide` 摘要相同 |
| `cargo test -p lang-frontend --no-fail-fast` | 4615 通过，0 失败（变基到 `a2171a3d6` 后重跑） | 含 `ownership_loop_borrow_locals`：正例（含外层借用跨内层回边、`for` element 子/孙借用）、反例主区间、首批范围外 L0164 |
| `cargo test -p lang-cli --no-fail-fast` | 953 通过，0 失败（变基后重跑） | 首次运行 `run_control` 11 例在本机负载下偶发失败，单独与整体重跑均通过 |
| `phase2_replay` `cargo test --no-fail-fast` | 559 通过，0 失败 | 循环内借用局部、carrier 局部与 lambda 体用例由范围外改为与前端逐例对照 |
| `cargo clippy --workspace --all-targets -- -D warnings`、`cargo fmt --all --check` | 通过 | |
| `check_rust_sizes.py --base origin/main` | 通过 | 未新增超限文件 |
| `check_docs.py`、`unittest test_check_docs test_ownership_shadow_fuzz` | 通过 | |
| `check_known_limitations.py` | 变基后 2 条复现 | 新增 `loop-borrow-local` |
| `check_guide_litmus.sh` | 通过 | |
| `check_ownership_shadow.py --jobs 4` | files=812 functions=2320 agree=2308 out_of_scope=12 frontend_unsupported=0 divergences_or_errors=0 | |
| `ownership_shadow_fuzz.py --seed 0 --count 6000 --jobs 4` | compared_f=4419 out_of_scope=1222 frontend_unsupported=0 failures=0 | 原权重新基线 |
| `conformance_gate.py --baseline conformance/baseline-aef3f4f8.tsv --jobs 4` | regression=0 internal_error=0 | probes 198/199（1 已知未实现），programs 13/13 |
| 12 个内核实验差分复核 | 全部为 v0.93 被 L0164 掩盖的真实错误 | 10 例去借用机械确认、2 例人工确认 |
| 旧/新前端对照（测试语料 1027 段） | 81 段变化：77 段 L0164→接受，4 段只去掉 L0164；影子 0 分歧 | |
| native 端到端 | 放行的 77 段中 75 段 `build` 报 UnsupportedNode，2 段构建并运行输出正确 | 未出现误编译；限制登记于已知限制页 |


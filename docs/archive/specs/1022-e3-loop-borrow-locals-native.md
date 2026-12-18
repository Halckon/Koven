# SPEC-1022：E3 循环体内借用局部的 native lowering

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护循环体内借用局部（R-loop）的细化层 lowering、SSA 不变量或 native 构建时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 4/5（SSA 细化层 lowering 与 native 构建） |
| 路线 | E3（所有权细化层） |
| 语言规范 | 不变更语言语义；落实 [Guide v0.95](../../guide/README.md) 的[循环体内的借用局部](../../guide/10-ownership-borrowing-drop.md#循环体内的借用局部) native 后端 |
| 前置 Spec | [SPEC-1021](1021-loop-borrow-locals-r-loop.md) |
| 前置 ADR | [ADR-0032](../../adr/accepted/0032-ownership-refinement-layer.md)、[ADR-0029](../../adr/accepted/0029-ordinary-borrow-result-continuation.md) |
| 语言语义变更 | 否 |

## 1. Goal

[SPEC-1021](1021-loop-borrow-locals-r-loop.md) 在前端（Phase 3）启用了 Guide v0.95 的“循环体内的借用局部”（R-loop），并与所有权内核影子对照 0 分歧。但原生后端的 `provider/borrow_result` 前置门禁仅对既有的直线 `no-carry` 等旧形状放行，其余 R-loop 形状在 `kovenc build` 时报 `UnsupportedNode`。

本 Spec 让 E3 细化层（`ssa::refine`）直接消费前端已发布、已 validate 的所有权事实，把全部合法 R-loop 程序降为通过原 SSA verifier 的 SSA 与正确运行的 native 代码。

## 2. 前端事实核对结论

开工前已逐例核对 `ownership_loop_borrow_locals.rs` 全部正例及 `for` 含 `break`/`return`/孙借用的前端发布事实：

- `borrow_results().bindings()` 完整记录每个借用局部的 `binding`、`initializer`、`storage`、`origin`、`parent`、`source_loan`、`marker_span`；
- `drop_planner` 经 `borrow_results().ends()` 完整记录每条真实退出边（受限 last-use 的 `AfterStatement`、循环体落尾 `AfterStatement(body)`、以及 `continue`/`break`/`return` 的 `ControlTransfer`）上的 `BorrowBindingEndFact`，且按逆声明顺序（孙借用先于子借用）；
- `for` 单名称 element 子借用的结束事实与 `iteration_cleanup_at(point)`（`EndBinding` → `EndElement` → `FinishProvider` → `EndSource` → `Drop`）按正确层次分离，细化层 `drops(point)` 先执行 `end_result_bindings(point)` 再执行 `iteration_cleanup(point)`。
- 结论：前端事实充分，本 Spec 不新增前端语义或事实结构，后端不重推所有权语义。

## 3. 范围

- **细化层准入与前置门禁（`lang-codegen`）**：
  - 在 `crates/lang-codegen/src/ssa/provider/borrow_result/r_loop.rs` 实现 `is_proven_r_loop_binding`，仅对已有前端完整 `BorrowBindingFact`（`BorrowedStorage` + `Place` 字段路径）与全部终止在所属非 Map 循环内的 `BorrowBindingEndFact` 的 R-loop 借用局部放通 `provider/borrow_result` 的旧整函数循环/控制流拒绝门禁，交由 `ssa::refine` 构建并经原 SSA verifier 校验；
  - 既有 `no-carry`（`no_carry_loops` / `branch_no_carry`）专用路径与 `fresh_list_body_borrows` 保持原门禁与产物不变；
  - 没有前端已证明事实的残余路径继续报 `UnsupportedNode`，不按语法放行。
- **细化层构建与 SSA 构造（`ssa::refine`）**：
  - 每轮在声明处建立借用（`BorrowCall` / `SharedReborrow` / `BorrowBegin`），每条真实退出边（落尾、`continue`、`break`、`return`）在跳转前按前端事实发出 `BorrowEnd`；
  - `for (item in xs)` 子借用与孙借用顺序满足：孙借用 → 子借用 → element loan → 容器 loan（容器 source loan 保留到 provider 结束）；
  - 本轮借用不随所属循环回边或循环头 block parameter 传递；外层本轮借用可跨过内层循环回边；
  - 保留并通过原 SSA verifier。
- **文档同步**：
  - 更新 [Guide 15](../../guide/15-conformance-and-staging.md) 的 v0.95 启用边界（移除“native 暂报 UnsupportedNode”限制句）；
  - 移除 `docs/tutorials/known-limitations.md` 与 `docs/tutorials/known-limitations.json` 中的 `loop-borrow-local` 条目；
  - 同步 [loop-no-carry.md](../../architecture/loop-no-carry.md) 与 [ownership-refinement.md](../../architecture/ownership-refinement.md)。

## 4. 非目标

- 不扩大语言范围：条件建立、闭包捕获、可重绑定、Map 解构、value class 解构分量、element 投影、其他 provider 仍由前端报 L0164，不进入后端；
- 不改既有 `no-carry` 专用证明与独立 receipt 协议；
- 不新增独立于 `ssa::refine` 的循环借用 lowering 路径；
- 与循环无关的嵌套双层 lambda 体内借用（如 `general_lambda_bodies.rs` 中双层 `run({ run({ ... borrow val b = r ... }) })`）不属本 Spec 范围，无循环时同样报 `UnsupportedNode`。

## 5. 验收

- [x] 端到端行为：`crates/lang-cli/tests/loop_borrow_locals_cli.rs` 用 `kovenc run` 覆盖全部 R-loop 核心形状（`while`/`loop`/`for (i in 0..n)`、last-use 后 `bump(&x)`/赋值、`if` 内 `continue`/`break`/`return`、派生借用、外层借用跨内层回边且内层每轮重建、循环体局部 owner、`for (item in xs)` 子/孙借用与循环后 `xs.add(...)`、`String` 与 `class` 两类来源），输出精确匹配；
- [x] SSA 结构测试：`crates/lang-codegen/src/ssa/loop_borrow_locals_tests.rs` 覆盖 `rooted`/`memory` 双入口及 observer 开/关（默认与 `--features loan-observation-test-support`），验证 `BorrowCall`/`BorrowEnd` 在循环体内、各退出边跳转前 `BorrowEnd`、`End` 先于回边、结果不随所属循环回边/block parameter 传递、外层借用跨内层回边、原 SSA verifier 通过；
- [x] 负控：既有 `no-carry` 测试与产物不变；前端 L0164 形状不进入后端；无事实残余路径继续报 `UnsupportedNode`；
- [x] 语料核验：`ownership_loop_borrow_locals.rs` 全部 15 段正例补真实调用 `main()` 后 `check=15/15`、`build=15/15`、`run=14/14`（1 段无限循环未运行）；全仓循环+`borrow val` 语料（65 段单文件合法程序补真实调用 `main()`）`build=64/65`，唯一未构建项为双层嵌套 lambda（已验证去掉 `for` 循环仍报相同 `UnsupportedNode`，属非目标）；
- [x] 本机 macOS 门禁通过（Linux + macOS 双平台 CI 待 PR 触发验收；沙箱内被网络/信号/lldb 限制的 CLI 用例见下方验证记录）。

## 6. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `cargo test -p lang-codegen --lib --jobs 4 -- loop_borrow_locals_tests`（默认与 `--features loan-observation-test-support`） | 通过（4/4） | `rooted`/`memory` 双入口、observer 开/关 SSA 结构与字节一致、原 verifier 通过 |
| `cargo test -p lang-cli --test loop_borrow_locals_cli --jobs 4` | 通过（4/4） | `kovenc run` 覆盖全部 8 类核心形状与 `String`/`class` 两类来源 |
| `ownership_loop_borrow_locals.rs` 15 段正例 + 全仓循环借用语料 | `15/15` + `64/65` | 唯一失败为双层嵌套 lambda（无循环亦报 `UnsupportedNode`，非本 Spec 范围） |
| `cargo test -p lang-codegen --no-fail-fast --jobs 4`（含 `LLVM_SYS_211_PREFIX=/opt/homebrew/opt/llvm@21`） | 通过 | 4167 lib + 2 integration + 4 doc-tests 全绿（同步 5 条旧 pre-1021 负控断言，保留 `no-carry`/`fresh_list_body_borrows` 零命中断言） |
| `cargo test -p lang-frontend --no-fail-fast --jobs 4` | 通过（rc=0） | 全绿 |
| `cargo test -p lang-cli --no-fail-fast --jobs 4` | 非沙箱全绿 | 仅沙箱禁用的 `net_*`、进程组信号 `run_control`/`run_cancellation` 与 `lldb` 调试测试受限，所有权/R-loop 零失败 |
| `cargo clippy --workspace --all-targets --jobs 4 -- -D warnings` | 通过（rc=0） | 0 warning |
| `cargo fmt --all --check` | 通过（rc=0） | 格式一致 |
| `python3 scripts/check_rust_sizes.py --base origin/main` | 通过（rc=0） | `borrow_result/r_loop.rs` 拆分后零新增超限文件 |
| `python3 scripts/check_docs.py` & `bash scripts/check_guide_litmus.sh` | 通过（rc=0） | 归档索引、DAG 与 Guide Litmus 全绿 |
| `python3 scripts/check_known_limitations.py` | 通过（rc=0） | `loop-borrow-local` 已移除，剩余 `collection-map` 1 条复现 |
| `python3 scripts/check_ownership_shadow.py --jobs 4` | 通过（rc=0） | `files=812 functions=2320 agree=2308 out_of_scope=12 divergences_or_errors=0` |
| `python3 scripts/conformance_gate.py --baseline conformance/baseline-aef3f4f8.tsv --jobs 4` | `regression=0` | `probes_cap_passed=196/199 programs_passed=12/13`，3 项 `internal_error` 均为沙箱禁 loopback 的 `net_listener*` |
| Linux + macOS 双平台 CI | 待 PR 触发 | 需在 PR 合入前双宿主 CI 全绿 |

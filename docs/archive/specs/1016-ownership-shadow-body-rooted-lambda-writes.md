# SPEC-1016：所有权影子中 lambda 体内以体内名称为根的写入

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护闭包捕获与 lambda 体投影时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 2（所有权检查）；只改投影的捕获收集与体内写入闸门，不改内核与前端 |
| 语言规范 | 不改变 Guide |
| 批准依据 | 2026-12-14 用户同意门禁之后依次收敛范围外与已知内核更严、区间差异 |
| 前置 Spec | [SPEC-1011](1011-ownership-shadow-captured-field-writes.md)、[SPEC-1015](1015-ownership-shadow-nested-field-writes.md)、[SPEC-1017](1017-ownership-shadow-conflicting-capture-unchecked-body.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

lambda 体内的写入（赋值目标、`&` 实参、用户方法的 Inout receiver）只在 place 本身是 lambda 内声明的名称时放行；体内局部或 lambda 形参的字段写（`{ t -> t.n = t.n + 2 }`、`run({ val c = …; c.n = 4 })`）报告范围外（`general: lambda writes outside its body`）。main 新增语料 `conformance/probes/z33_inout_lambda.ko` 落在这里，随机差分中这一原因有 172 个。

lambda 体从空状态开始投影成独立的内核输入，体内局部与 lambda 形参（按函数类型的形参模式）都建槽。闸门真正要拦的只是对 lambda 外符号的写入。

## 2. 范围

- `reject_body_writes`（`lambda_body.rs`）：place 不是名称时，其根（`written_root`：字段链的根，或 `name[..]` 的名称）在包含该 place 的最内层 lambda 内声明即放行，由体的投影照普通函数判定（`innermost_lambda`）。
- `captures`（`closure.rs`）：根在 lambda 内声明的赋值目标同样交给体内检查，不再报 `lambda writes a captured place`。
- 测试：`general_closure_captures::a_write_rooted_in_the_body_is_judged_by_the_body`（14 例判定、2 例嵌套形状范围外、1 例沿用普通函数的元素闸门）；SPEC-1011 测试中体内局部字段目标的范围外一例移除；`general_lambda_bodies::writes_outside_the_body_stay_out_of_scope` 改用对 lambda 外符号的独占借用。

## 3. 非目标

- 不改内核与前端。对 lambda 外符号的写入仍按捕获规则判定；体内的目标仍受普通函数的各道闸门约束。
- 根在外层 lambda 声明、写在嵌套 lambda 中（`run({ var c = …; onbi(&c, { t -> bump(&c.a) }) })`）仍为范围外。复审发现放行它会区间不同：前端在内层捕获冲突处报 L0135 并不查内层的体，而嵌套 lambda 的体随外层体投影（SPEC-1010），外层的输入分不出内层的捕获失败。这一缺口在 main 上已以其他形状存在（如 `run({ var h = …; ib(&h, { …; eat(q); eat(q); look(h) }) })`），留待以后处理；顶层形状由 SPEC-1017 修复。

## 4. 验收

- [x] 判定测试期望值逐例用 `kovenc check` 的前端诊断核对。撤掉投影改动后，这个测试失败。
- [x] 全仓门禁零分歧，z33 转为一致；随机差分不新增失败，范围外减少。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `cargo test`（`scripts/loan_kernel/phase2_replay`） | 557 passed | 撤掉投影改动后新测试失败 |
| `cargo test -p lang-frontend --lib ownership_checking` | 966 passed | — |
| `cargo test -p lang-cli --test ownership_shadow_cli` | 11 passed | — |
| `cargo clippy -p lang-frontend-kernel -p lang-frontend -p lang-cli --all-targets -D warnings`、`cargo fmt --check`、`check_rust_sizes.py --base origin/main` | 通过 | 内核未改，未重跑内核测试 |
| 全仓门禁 `check_ownership_shadow.py --jobs 4` | functions=2320、agree=2308、out_of_scope=12、divergences=0 | z33 转为一致 |
| 随机差分种子 0–5999 | failures=0；范围外 2036（不变） | 生成器不产生体内局部的字段写 |
| 新上下文复审 | 约 116 个探针；首轮发现嵌套形状区间不同，收窄为最内层 lambda 后复跑全部探针集，只剩 main 既有的嵌套捕获失败（见非目标） | — |

# SPEC-1122：所有权影子随机差分扩展现代 V2 形状覆盖

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护或扩展 `scripts/ownership_shadow_fuzz.py` 生成器对可空提取、Copyable 跟踪槽、嵌套字段链、`when`/短路条件与 `move` 闭包的随机差分覆盖时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 3（所有权内核影子对照） |
| 前置 Spec | [SPEC-0976](0976-ownership-shadow-fuzz-and-argument-names.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

扩展 `scripts/ownership_shadow_fuzz.py` 的随机差分程序生成器，在原有 `Res`、`Holder`、容器与 `if`/`while`/`for` 基础上，覆盖更多现代 V2 所有权投影形状：

- 可空提取与安全成员回退：`var opt: Res? = Res(15)`、`eat(opt ?: Res(k))`、`look(opt ?: v)`、`eat(opt!!)`、`val sn = opt?.n ?: k`、`if (opt != null) { look(opt) }`；
- Copyable 跟踪槽与字段访问：`value class Counter(var count: Int)`、`bumpc(&ctr)`、`bumpi(&ctr.count)`、`ctr.count = k`、`val cv = ctr.count`；
- 多层嵌套字段链：`class Outer(var inner: Holder)`、`look(o.inner.a)`、`o.inner.a = Res(k)`、`o.inner.a = v`；
- 控制流、短路条件与 `move` 闭包：`when { pick(c) -> { ... }; else -> { ... } }`、`if (pick(c) && lookb(v))` / `if (pick(c) || lookb(v))`、`keep(move { eat(v) })`、`keep(move { look(v) })`。

通过扩大随机差分覆盖面，持续检验前端与 `lang-frontend-kernel` 影子对照在组合边界上保持零分歧，并量化当前剩余范围外原因分布（如 `general: lambda moves out of an owned capture`、`general: exclusive borrow of an untracked place`、`general: lambda writes outside its body`）。

## 2. 范围

- `scripts/ownership_shadow_fuzz.py`：
  - `PRELUDE` 新增 `Outer`、`Counter`、`lookb`、`bumpc`、`bumpi`；
  - `statement()` 与 `program()` 新增可空提取、Copyable 跟踪槽、嵌套字段链、`when`、短路 `&&`/`||` 与 `move` 闭包语句/结构；保持种子确定性、失败保留与原有 CLI 契约不变。
- `scripts/tests/test_ownership_shadow_fuzz.py`：
  - 新增 `test_generated_corpus_covers_extended_v2_shapes`，断言 200 个种子生成的语料覆盖全部新增 V2 形状记号。

## 3. 非目标

- 不修改 `crates/lang-frontend-kernel` 判定内核，不触及正式 Phase 3 诊断与 codegen。
- 不修改任何 Rust 源码文件（保持与在途 PR 分支零代码冲突）。

## 4. 验收

- [x] `scripts/tests/test_ownership_shadow_fuzz.py` 全部单元测试通过（5/5），确认种子确定性、失败保留与新增 V2 形状覆盖。
- [x] 200 个种子随机差分在 `kovenc` 影子对照下零分歧、零崩溃、零失败。
- [x] `gen_spec_dag.py`、`check_docs.py` 与 `git diff --check` 全部通过。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `python3 -m unittest -v scripts/tests/test_ownership_shadow_fuzz.py` | 5 passed, 0 failed | 覆盖种子确定性、失败保留与新增形状记号 |
| `python3 scripts/ownership_shadow_fuzz.py --cli /private/tmp/koven-599c-1111-target/debug/kovenc --seed 20261222 --count 200 --jobs 4 --keep /tmp/spec1122-fuzz-failures` | `programs=200 compared_f=131 agree=2801 out_of_scope=47 frontend_unsupported=0 not_compared=22 no_report=0 failures=0` | 2,801 函数对照零分歧；同步量化 3 类范围外原因（28 / 14 / 5） |
| `python3 scripts/gen_spec_dag.py && python3 scripts/check_docs.py && git diff --check` | 通过 | 依赖图、文档门禁与空白检查全部通过 |

# SPEC-0890：已有主体诊断时保留 deferred 成员根因

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 CLI 主体诊断与 final admission 的合并 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2 |
| 语言规范 | 不改（诊断完整性缺陷修复） |
| 路线图 | E5（复审缺陷）、V2 |

## 缺陷

调用实参内的未知成员（如 `pick("ab".nope())`）使调用结果停在 deferred，根因 L0080 只在 final admission 的
遍历中发出。CLI `unit_build` 在主体已有任何诊断时直接返回，不运行 final admission，于是：
同体另有错误时 L0080 被丢弃（只剩 L0084 等）；后续 `is Ok` 只报与根因无关的 L0091。

## 修复

- `lang-cli/unit_build.rs`：主体已有诊断时仍运行 `complete_compilation_unit_types`，报告其合并诊断；
  去掉门新增的 L0165“未完成”级联；门在 poisoned 主体上内部失败时回退为原主体诊断。
- final admission `adapters.rs`：整数操作选择改用已有的 `diagnostic_integer_operation`，错误产物下读取
  恢复表（`retain_ownership_recovery` 已把事实移入恢复表），避免标准源调用被误判缺事实。
- final admission `walk.rs`：失败调用传入的 callee 壳（`recovery`）不再报 `receiver has no such member`，
  因成员本身存在，根因已由实参或调用级诊断给出。
- 不改 F6 内核（`final_admission_kernel`）及其证明。

## 附带修复：SPEC-0885 漏改的 conformance 探针

`p03b_byte_literal_cmp`（`val c: Byte = 3; c == 3`）在 Guide v0.61 下合法，原期望 L0085 变为回归。改由
`V046_PROBE_OVERRIDES` 声明 run_ok `byte-literal`，移出 B 组（应拒）并入 C 组（现行规范调整）；按此前
“扩大 V1 发布集”裁定，冻结分类摘要更新、正常返回发布分母 150/300 → 151/302，相关审计计数同步。

## 非目标

嵌套 `when` 的原生 lowering 缺口（E3）；无实参 `is Ok` 在 deferred subject 上的 L0091 级联本身（根因已同时报出）。

## 验收

- `native_cli deferred_member_diagnostic` 2 项（先失败后通过）：同体有 L0084 时仍报 L0080；`is Ok` 级联时仍报 L0080。
- frontend 测试 `checked_integer_conversion` 中两处“冻结观察”快照原含失败调用 callee 壳的级联 L0080，按新行为更新；
  无主体诊断时 final admission 单独报 L0080 的快照（case 2）保持不变。
- 回归：frontend 全量、lang-cli 全部测试目标（含 native_cli 319、project_cli 43）、lang-lsp 全量 0 失败；
  conformance 门禁 168/173 且无回归；tutorial 39 组；脚本测试仅既有本机环境失败 `test_ci_toolchain_image`；
  workspace clippy/fmt、尺寸门禁通过。codegen 未改、未重跑。

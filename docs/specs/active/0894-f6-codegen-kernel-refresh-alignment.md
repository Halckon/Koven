# SPEC-0894：F6 codegen 内核与 v1 刷新分支语义对齐

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 `lang-codegen-kernel` 的 Map 键、内联可空 niche 与 deinit 门 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4、F6 |
| 语言规范 | 不改 |
| 相关 Spec | [SPEC-0634](../../archive/specs/0634-f6-codegen-inline-nullable-machine-proof.md)、[SPEC-0638](../../archive/specs/0638-f6-codegen-verify-type-rules-machine-proof.md)、[SPEC-0642](../../archive/specs/0642-f6-codegen-deinit-signature-gate-machine-proof.md) |

## 背景

用户于 2026-12-07 授权：v1 刷新分支合入 main 时，#696 把三条 codegen 规则抽进已证明的
`lang-codegen-kernel`，语义停在抽取时的快照；刷新分支此前已扩展这三条规则。本切片扩展内核，
使合并后的生产语义等于刷新分支已交付语义，并保持双轨证明。

## 变更

- **Map 键**（SPEC-0638 内核）：`MapKeyKind` 增加 `OtherMachineInteger`（8/16/32/64 位整数，SPEC-0863）
  与 `StructuralComposite`（非 Map 结果的聚合与 tagged union，SPEC-0865/0868/0821）；新增
  `map_key_requires_member_check`。`verify_types.rs` 的遍历逐节点调用内核分类，组合节点再压入成员。
  Lean 模型同步两个构造子，`mapKey_supported_iff` 不变，新增 `mapKey_memberCheck_iff`；Kani
  `verify_codegen_map_key_kind_exhaustive` 扩为 7 个取值并断言成员检查谓词。
- **内联可空 niche**（SPEC-0634 内核）：内核不变；适配层把 `Unit` 归入 `ScalarOrUninhabited`（SPEC-0778）。
- **deinit 门**（SPEC-0642 内核）：内核不变；适配层只把非 intrinsic 的 `HeapOwner` 作为 `is_heap_owner` 传入，
  intrinsic Box 不承载用户 deinit。
- 编号：v1 线的 0635/0639/0641 与 main F6 撞号，按既有规则顺延为 0891（Copyable 参数 Elvis）、
  0892（泛型 MutableList 字段布局）、0893（Char when），main F6 编号不动。

## 验收

- `lang-codegen-kernel` 单元测试 24 项通过；Lean `lake build` 与 `-DwarningAsError=true` 通过（零 `sorry`）；
  受影响的 7 个 Kani harness 本机 `VERIFICATION SUCCESSFUL`。
- 回归：见合并提交说明。

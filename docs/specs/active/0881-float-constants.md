# SPEC-0881：Float 与 Double 常量

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护浮点 const 值域、求值与物化 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2–4 |
| 语言规范 | [Guide 05 const 类型、值与重新物化](../../guide/05-declarations-callables.md#const-类型值与重新物化) |
| 启用账本 | [v0.58](../../archive/migrations/v0.58-enablement.md) |

`const val` 接受 `Float`/`Double`：值为字面量正确舍入后的 IEEE 754 位模式（`ConstValue::Float(u32)` /
`ConstValue::Double(u64)`，保留 `-0.0` 并维持 `Eq`）；求值只接受字面量、group、常量引用与前缀 `+`/`-`
（取负翻转符号位）。用户于 2026-12-06 授权本片同步修改 F6 常量内核（`constant_value_kernel.rs`、其 Kani
harness 与 `F6ConstantValue.lean`）以及 E3 Refine 的常量物化/子集准入。

## 非目标

不启用编译期浮点二元算术、比较或相等（L0156）；不增加 nullable 浮点常量；不改字面量语法。

`koven.math.PI`/`E` 暂缓。实测在 math.ko 加入两项常量后：标准源随每个编译单元加载，任一 `const val`
都会让整个单元走 `check_constant_typed_unit` 与常量 lowering，而该路径的节点覆盖窄于基础路径——
`native_cli resource_scope_drop::nullable_when_ignores_dead_owner_results_and_preserves_live_effects`
构建失败（`frontend lowering failed with UnsupportedNode`），D10 project scope 审计断言的 Basic 准入模式
也被改变。补齐常量路径属 E3 lowering 工作，不在本片授权内；两条路径等价覆盖后再加入 `PI`/`E`（JDK 期望：
`PI=3.141592653589793 E=2.718281828459045 sqrt(PI)=1.7724538509055159`）。

## 验收

- Phase 2：`type_constants` 值表覆盖 `Double` π、`-0.0`、`Float -2.5f`；`Double?` 仍为 L0155；推导为 enum
  的初始化器仍为 L0155；`multifile_constant_facts` 中 `1.5 * 2.0` 阻止部分发布。
- F6：`verify_integer_bounds_and_constant_domain_exhaustive` 与 Lean 定理 5 覆盖浮点值域与前缀。
- Phase 3/4：`native_cli math::float_constants_materialize_exact_bits_on_both_entries` 双入口输出
  `-0.5 -0.0 -0.0 0.1 -Infinity`，期望值由 OpenJDK 25 生成。

### 本地回执

2026-12-06，macOS arm64：frontend `type_constants` 25、`multifile_constant_facts` 6、`multifile_constant_selection` 5、
`bitwise_constants` 6、`numeric_literals` 8、lib `constant` 27；codegen lib `constant` 270；kovenc 单测 82；
D10 project scope 1（`--features d10-catalog-experiment`）；`native_cli math:: resource_scope_drop::` 16；
Kani 单 harness 与 `lake build`（F6ConstantValue）均通过；workspace clippy `-D warnings`、check_docs 与文档单测通过。
新增值表行与浮点物化测试在实现前编译失败（`ConstValue::Double` 不存在），构成失败先行。

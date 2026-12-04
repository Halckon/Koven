# SPEC-0847：含闭合泛型字段的非泛型 Map 键

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护结构值类中闭合泛型字段的 Map 键准入 · **唯一真源**：本实施片及其验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | Phase 2、4 |
| 前置 Spec | [SPEC-0844](0844-concrete-generic-value-map-key.md)、[SPEC-0600](0600-structural-map-keys.md) |
| 路线图 | [L1](../../roadmap/by-stage.md#p3-语言增量) |
| 语言规范 | [Guide 03 值语义能力](../../guide/03-types-generics.md#值语义能力)、[Guide 12 Map 查询](../../guide/12-collections-destructuring.md) |

复用现有结构键判定。非泛型值类的字段已定型为闭合的 Copyable 泛型值类时，
按实际字段继续 Hashable 检查。Map 的键等值与哈希消费已有的原生布局。
开放类型参数、无法解析的字段模板与现行枚举准入沿原验证规则。

## 验收

冻结父候选的原生构造及旧非泛型键对照通过。增加闭合泛型子字段的 Copyable 及 MoveOnly 外层
在单文件和项目均报 `L0161`。修订后 Mac 的 38 项 Phase 2 测试通过，核对签名、构造、
Hashable 上界及开放模板等拒绝边界。两宿主的 21 项合流原生回归通过。
新增用例让具名 MoveOnly 键交付给 Map，以独立具名值重复借用查找。
改变嵌套 Long 高位或 String 会区分键，并验收等价键覆盖与移除。

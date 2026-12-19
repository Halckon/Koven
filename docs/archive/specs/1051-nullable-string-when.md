# SPEC-1051：可空 String 的多分支 when

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护可空字符串分派、比较与清理时 · **唯一真源**：本次 N02 范围与验证记录

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `main@c073a0695` |
| 所属 Phase | 3、4、5 |
| 路线图 | [N02](../../roadmap/by-stage.md) |
| 规范 | [Guide 06](../../guide/06-blocks-control-flow.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md) |
| 相关合同 | [字符串清理事实](0357-string-when-ownership-facts.md)、[细化层消费](0360-string-when-refinement.md) |

## 目标与边界

复用 `feat/n02-nullable-string-when` 工作树的同基点七文件快照。可空 String 主体仅求值一次。
按源码顺序匹配 null 和无插值字符串字面量，区分 null 与空串，保留分组、多选和最终未命中边。
已存在的可空二分支事实优先。原有窄化证明未覆盖的多分支 `else` 内非空实参仍保留结构化拒绝。

- 对实际求值的字符串候选，前端把临时值清理绑定到比较完成点。null 无候选所有者，
  命中与最终未命中边仍须正确结束主体。借用形参和后续仍需使用的局部不可在比较处释放。
- refinement 复用已有分支和 `StringEqual`。判空根据实体类别读取值或共享借用，
  不引入新的 SSA 操作、运行时表示或语言规则。

## 验收

- 原有编译器对两份多分支正例均 `check` 返回 0、`run` 返回 2，报 `UnsupportedNode`。
- 前端 `basic_unit_ownership` 的 `string_when::` 组核对来源顺序、主体退出边、实际比较清理和原拒例。
- `native_cli` 的 `nullable_subject_join::` 组核对同源单文件和项目运行、借用形参、分支命中与
  未命中、语句位置、局部最后使用、保留后续读取、调用临时值的次数及窄化边界。

## 复核结果

输入为 `c073a0695` 上 `feat/n02-nullable-string-when` 的七文件未提交补丁，
SHA-256 为 `a40d739886fc834cca7549e4da7b54664c32a350c55ce0e91ce89f1587e9c1df`。
合流时复用原有比较与清理通路。审阅发现补丁会使未调用函数中的变量候选触发
`IncompleteOwnership`，从而使正常主程序退出 2。现在在提交清理事实前判定是否属于字面量子集，
其余形状保留原有处理。新增回归验证未调用函数不会影响入口。

macOS arm64 使用 `cargo test --locked --offline -j 3` 定向复验。

| 目标与选集 | 实测 |
|---|---|
| `lang-frontend --test basic_unit_ownership -- string_when::` | 20 项通过，覆盖比较、主体清理与未匹配的候选 |
| `lang-cli --test native_cli -- nullable_subject_join::nullable_string_` | 6 项通过，包含非空窄化仍拒绝的反例 |
| 动态插值产生的堆字符串 | 两种入口实测临时值每次仅求值一次，区分 null、空串、命中与未命中，具名值仍可读取。两次 `leaks --atExit` 均为 0 泄漏、0 字节 |

本地未执行 Linux 或 ASan/LSan，未扩大到任意计算候选与窄化。

# SPEC-1522：排除一个 case 后读取另一个 case 的载荷

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `if (e is E.A) return` 之后能否直接读另一个 case 的载荷时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `3a96c4455` |
| 所属 Phase | 2–4 |
| 路线图 | [N03、N08](../../roadmap/by-stage.md) |
| 规范 | [Guide 06 `when` 穷尽性与 Smart Cast](../../guide/06-blocks-control-flow.md#when-穷尽性与-smart-cast)；实现 v0.103 已启用条文 |

两个 case 的枚举，排除一个并离开后，另一个 case 的载荷可以直接读。此前只有局部 `val` 这样用，形参和循环绑定报 `L0113`。

```kotlin
for (s in steps) {
    if (s is Step.Skip) { continue }
    println("${s.r.n}")
}
```

## 依据

Guide 06 把值形参、局部 `val`、`for` 与解构绑定列为同类稳定 place，条件为假的事实同样建立；流事实唯一确定 case 时可取其载荷。局部 `val` 的行为由 [SPEC-1424](1424-v1-survey-repairs.md) 交付，本片把同一条规则用到其余稳定 place，不改 Guide。

## 目标与边界

- `Borrow` 与 `own` 形参、lambda 形参、`for` 单名称与解构、局部解构绑定，和局部 `val` 一致；`Result<T, E>` 与泛型枚举同样适用。
- 证明只补全载荷读取，整值仍是枚举根类型，之后可以继续穷尽 `when` 或再作 `is` 判断。
- 借用绑定的载荷只读，移出报 `L0133`；`own` 形参可以交出载荷。
- 事实不带入下一轮。`inout` 形参与 `var` 不在范围内。

### 仍不支持

以下写法与局部 `val` 的现状一致，均报 `L0113`，可改用 `when`：

- `if (e is E.A) { … } else { e.n }`，以及 `else if` 链中的排除；
- 三个以上 case 逐个排除到只剩一个；
- `E?` 先判空、再排除 case；
- 枚举方法内的 `if (this is A) { return }`。

排除之后在 lambda 内捕获该绑定并读载荷，原生阶段报 `UnsupportedNode`。

## 验收

- 前端 `excluding_one_case_leaves_the_other_payload_on_every_stable_binding` 核对各类绑定、作用范围与拒绝形状。
- 原生 `excluding_a_case_reads_the_remaining_payload`（两个入口）核对输出、早退与析构次序。
- `lang-frontend` 全部测试目标 4960 过、0 败、31 忽略；`native_cli` 定向过滤 278 过、0 败、4 忽略。
- `leaks --atExit` 抽查 `for`、Map 分量、解构、`own` 形参与 `Result` 共 6 个程序，0 泄漏。

# SPEC-1396：`Unit` 作值

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `Ok(Unit)`、`return Unit` 或把 `Unit` 当实参时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `d303752a4` |
| 所属 Phase | 2–4 |
| 路线图 | [N08](../../roadmap/by-stage.md) |
| 规范 | [Guide 03 `Unit` 值](../../guide/03-types-generics.md#unit-值)；实现 v0.101 已启用条文 |

此前 `Result<Unit, E>` 的成功值只能写成某个 `Unit` 函数的调用，例如 `Ok(done())`。

## 目标与边界

- 裸名 `Unit` 可作局部初值、实参、`Ok(…)` 载荷、容器元素、`==` 操作数、`if` / `when` 分支值与 `Unit?` 的非空值。
- `Unit` 函数中 `return Unit`、`return (Unit)` 与表达式体 `= Unit` 等价于裸 `return`，照常析构局部。
- 用户声明的同名局部、形参、循环绑定或泛型参数照常遮蔽；名称解析先找值，再找类型，最后才是内建值。
- `Int`、`String` 等其他类型名仍报 `L0080`；`Unit()` 报 `L0143`。
- `return g()`（`g` 返回 `Unit`）仍报 `L0087`：条文只放开 `return Unit`。

### 诊断变化

`Unit = 3` 由 `L0080` 改为 `L0165`，`f(&Unit)` 由 `L0080` 改为 `L0122`，与 `3 = 4`、`f(&3)` 相同，即按普通 place 规则诊断。

### 显式边界

- 类字段与 Map 值的类型为 `Unit` 时，原生构建仍报 `UnsupportedNode`；用 `Unit` 函数的返回值构造也一样，与本片无关。

## 验收

`unit_value`（两个原生入口）覆盖上述位置、提前返回时的析构、遮蔽与相邻负例。

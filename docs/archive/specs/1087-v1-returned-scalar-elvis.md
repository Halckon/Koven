# SPEC-1087：显式返回中的可空标量形参回退

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对显式 return 与表达式体的 Elvis 短路行为时 · **唯一真源**：本片范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `main@358a87e98`，复用本地合流 `adfde4315` |
| 所属 Phase | 4、5 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 06](../../guide/06-blocks-control-flow.md)、[Guide 09](../../guide/09-nullability-errors.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md) |

## 范围

沿用 SPEC-1071 的可空标量、形参身份和分支合流证明。函数块末尾的显式返回若直接交付
Elvis 表达式，可空标量形参可在同型回退链中判空。每次判空只读取一次，命中后不执行其余回退。
保留原有算术子表达式、嵌套调用实参、未经证明的写入、移动和内部提前退出限制。
不引入新语义、类型或 ABI。

## 验收

复用旧负例 `blockPair`，先用单文件和项目入口复现，再对照表达式体与显式返回。
核查分组、零值、后续可恢复运算、借用与按值形参、选择性求值及局部资源析构。
原先没有证明的外层位置和实参写入继续返回结构化诊断。

## 实现与复验

[返回值定位](../../../crates/lang-codegen/src/ssa/refine/elvis/position.rs)只取表达式体或函数块
最后一条直接 `return` 的值。[标量合流](../../../crates/lang-codegen/src/ssa/refine/elvis.rs)
从该值沿透明括号和 Elvis 右操作数定位形参，继续核验同型载荷、形参身份、Borrow 或 Value
模式及回退的求值与副作用事实。沿用原有分支、载荷取值和返回清理。

| 验收项 | 本机 macOS arm64 验证 | 结果 |
|---|---|---|
| 基点复现 | [原生测试](../../../crates/lang-cli/tests/native_cli/nullable_elvis.rs) `nullable_elvis::nested_scalar_elvis_` | 三个新正例在单文件构建时报 UnsupportedNode，另四项通过 |
| 同源双入口 | 原 `blockPair` 与带局部 Guard、按值形参和 `checkedDiv` 的组合程序，用 `kovenc check`、`kovenc run` 及相应项目命令对照 | 两版均通过四次检查。四次运行从 UnsupportedNode 转为成功。前者输出 2，后者首选零、次选零及除法得 4，每次均在交付结果前析构一次 |
| 短路及边界 | `cargo test --offline --locked -j2 -p lang-cli --test native_cli nullable_elvis:: -- --test-threads=2` | 33 项通过，无失败或忽略。`false` 与零值均命中。仅双空才执行除法，除零才调用回退，之后析构局部资源。算术、实参、局部初始化、分支内返回及原未证明副作用仍被拒绝 |

[SSA 对照](../../../crates/lang-codegen/src/ssa/control_and_member_unit_retirement_tests.rs)
复用表达式体的分支、源码范围和返回值断言，增加带括号的显式返回输入。合流版 `original_copyable_elvis_returns_the_payload_or_the_fallback_through_refine` 通过。

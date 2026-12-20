# SPEC-1091：枚举的直接比较与 Equatable 上界

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对枚举比较与泛型实参时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `main@358a87e98c80d3ba9fb307a77144d32d4c8d3e9e`，接续 `adfde4315f7e6e3864e4fed8fdf2492f06a7a17a` |
| 所属 Phase | 2，原生验收覆盖 4、5 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md#值语义能力)、[Guide 08](../../guide/08-class-family-members.md) |

## 范围

两类 Copyable 枚举的直接比较已能原生运行，换成 `<T: Equatable>` 后却报 L0161。
对齐同一具体类型在签名与实参中的上界检查。

1. 非泛型枚举直接携带一层非泛型值类。值类的字段可包含 Float、Double，
   与已有整数、Boolean、Char 和整数 Range 一起按声明顺序比较。若同一枚举还有
   子枚举载荷，按下条相同的单层布局限制检查。
2. 闭合泛型枚举的直接载荷具现为非泛型枚举，子枚举只含无载荷变体或整数、Boolean、
   Char 载荷。以 `Result<Long, ParseError>` 为原例，复用实际类型参数，按每个外层枚举
   的比较计划核对全部变体，同一子枚举布局出现多次时保留原拒绝。

不改变直接比较、Hashable、Map 键、ABI 或原生展开限制。直接浮点载荷、MoveOnly 扩展、
未闭合模板和更深的组合不纳入。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 具体类型、泛型签名及调用一致，负例保留诊断位置 | [type_map](../../../crates/lang-frontend/tests/type_map/generic_enum_keys.rs)、`multifile_type_capability_graph` | 修复前两项正例分别报 2、3 处 L0161，负例通过。独审补入混合载荷，首版签名与实参各报一次 L0161。修订后两个目标分别通过 50、15 项，含 11 处 L0161 的位置检查。 |
| 正负零、NaN、活动变体、解析错误偏移、重复子布局 | `native_cli` 的 [value_class_equality](../../../crates/lang-cli/tests/native_cli/value_class_equality.rs) 与 `equality_capability` | 20 项通过，729 项未选用。混合载荷的具体比较与泛型调用均在单文件和项目入口输出 `mixed enum`。 |
| 具现与下游调用 | 单文件和项目 `check`、`run` | 含区间与浮点的混合字段、固定子枚举、两个不同的子枚举、具现解析结果及两类值的 List 成员检查均成功。 |
| 标准库断言调用 | `kovenc test --project` | 同一测试内用 `assertEqualValues` 比较包裹后的枚举、枚举本身和两次解析错误。修复前，后两次调用各报 L0161。修复后 1 项通过。 |
| 不支持的载荷与键类型 | 单文件和项目 `check`、`run` | `Result<ParseError, ParseError>` 及直接浮点载荷的具体比较仍在原生构建时报 `UnsupportedNode`，泛型调用仍报 L0161。Hashable 和 Map 键的四处 L0161 保留。 |

[能力检查](../../../crates/lang-frontend/src/type_checking/compilation_unit/hashability.rs)
按载荷代入后的具体类型判断子枚举是否重复。两个形参代入同一枚举但只存储一次时可以比较。
同一个形参分别用于两个变体时仍拒绝。只在新增的等值组合中校验子枚举展开次数。
旧有可哈希结构含深层或重复枚举的签名和调用继续通过前端检查。

合流到 `27eda7af4` 后，定向复跑泛型枚举键与跨文件能力图 10 项、枚举与可空等值 SSA 3 项、
值类及枚举原生回归 11 项，均通过。独立复核确认同型未存储的参数不增加展开次数，
同层混合载荷可以比较，重复载荷、过深展开及新增布局作为 Map 键仍报 L0161。

本机 macOS arm64、LLVM 21.1.8 定向验收，原生套件使用两个测试线程。未运行本地全量或 Linux 门禁。

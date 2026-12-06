# SPEC-0639：普通泛型 class 的 MutableList 字段布局

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：排查普通泛型 class 的可变列表字段 · **唯一真源**：本切片实现与验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4 |
| 当前基点 | `9c124027283f89b0d5bc1a3dd6e274f7e8b892ab` 的 v1 合流树 |
| 历史基点 | `5018fbf8ec3956622b7ca3275ded1a098915b28f` |
| 路线图 | N01 |
| 语言规范 | [Guide 03](../../guide/03-types-generics.md#名义类型泛型与-interface)、[Guide 12](../../guide/12-collections-destructuring.md) |
| 表示合同 | [ADR-0008](../../adr/accepted/0008-internal-value-and-allocation-abi.md) |

## 交付

普通 class 的 `MutableList<T>` 字段使用前端已发布的具体字段身份与布局。Phase 4 沿既有泛型字段
规则核对元素类型，保留既有容器表示和字段长度的共享读取。接收者字段的独占追加由
[SPEC-0719](0719-inout-mutable-list-field-append.md) 负责。

## 验收

- 当前基点的冻结 macOS CLI 对原始
  [p40](../../../conformance/probes/p40_nested_generic_class.ko) 和纯字段布局对照均在单文件与项目
  通过 check，原生退出 2、1，均报 `UnsupportedNode`。回执 SHA-256 为
  `c53431727ef2b0d5eee44a38950b39ba3692a0d66092c5098991a46bf63ef487`。
- 历史候选的 `generic_mutable_list_field_layout_preserves_lengths` 在 macOS 两入口核对
  `Stack<Int>` 空列表和 `Stack<String>` 两元素列表的长度，stdout 为 `generic list fields\n`。
  原 p40 的诊断由字段布局前移至 `push` 声明，两个入口分别为源码字节 `58..62`、`70..74`。
- 当前合流候选在 macOS arm64 与固定 Linux x86_64 通过同源双入口布局回归。正式双宿主 CI 待验。

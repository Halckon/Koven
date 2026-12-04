# SPEC-0821：Copyable 枚举的 Map 键

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护枚举键的类型准入与哈希表执行时 · **唯一真源**：本片验收，语言语义以 Guide 为准

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2、4、5 |
| 候选基点 | `59f44e235eda492aa812c851ebca3977ada1814c` |
| 前置 Spec | [SPEC-0600](0600-structural-map-keys.md)、[SPEC-0609](0609-map-membership.md)、[SPEC-0618](0618-integer-range-map-keys.md) |
| 路线图 | [L1](../../roadmap/by-stage.md#p3-语言增量) |
| 语言规范 | [Guide 03 值语义能力](../../guide/03-types-generics.md#值语义能力)、[Guide 12 Map 键](../../guide/12-collections-destructuring.md#map--mutablemap-键值容器所有权规范) |

## 合同

签名、构造及 Hashable 上界通过既有能力检查接受非泛型 Copyable 枚举键。检查全部变体。
本片原生载荷范围为八种整数、Boolean、Char、无载荷变体及递归满足条件的非泛型 Copyable 枚举。
Map 键 verifier 对整份 tagged 布局及各变体载荷递归核验。既有整数、Range、String 及结构值类键
继续使用原有哈希和相等算法。

LLVM 哈希从标签起始，相等先比较标签。两者只读取活动变体载荷。零字节载荷直接使用同类型常量；
空变体不产生载荷访存。查询、覆写、删除、扩容及只读移交复用已有槽位和重哈希逻辑。

含拥有型 String 的枚举、泛型枚举、枚举与值类混合内联载荷及一般枚举 `==` 由 L1 后续切片跟踪。

## 验收

- 固定 Linux 基线编译器 `1433facaa9b8218fee5f184816aeb00867e12b1330471c02c462c1d98dcf6699`
  对同一 Copyable 枚举 Map 输入的单文件和项目 check、run 都报唯一 L0161，stdout 为空。
- macOS arm64 候选的 27 项前端类型回归、44 项 Map 后端回归及 7 项原生回归通过。原样输入
  的两入口均通过 check、run，输出精确为 `copy keys\n`。覆盖标签相同和不同、嵌套 payload、
  64 位高位、碰撞、扩容、覆写、删除和只读查询。两项 SPEC-0618 Range 键对照同时通过。
- LLVM 定向红测保存旧空变体中的 alloca、store、GEP 和 load。修订后，哈希与相等 helper 的
  空分支均没有这些操作，非空分支继续读取活动载荷。SSA 拒绝有不支持变体的键。
- 固定 Linux x86_64 的 7 项原生回归通过，包含两项 SPEC-0618 Range 键对照。最终候选与 macOS
  使用完全相同的固定输入，两入口的 check、run 状态与原始输出一致。Linux 编译器 SHA-256 为
  `115cb9b00959caf6079fbc462aa87605a7ae9269a8457410caed973065125618`。
- 正式双宿主 CI 与 Linux sanitizer 待验。

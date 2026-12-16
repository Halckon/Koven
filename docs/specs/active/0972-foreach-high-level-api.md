# SPEC-0972：forEach 与集合高层基础 API（L16，不含 first/last）

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：实现或维护 `koven.algorithms` 的 `isEmpty`/`forEach`/`any` 等成员、Map 扩展 receiver 或集合回调合同时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2（Map/MutableMap 扩展 receiver 准入与查找）；5（可信标准源 `.ko`）；3 回调与 receiver 借用回归；4 复用既有调用、闭包与迭代 lowering |
| 语言规范 | [Guide 12 只读集合算法与高层基础 API](../../guide/12-collections-destructuring.md#只读集合算法与高层基础-api)（含回调合同 1–6）与 [Guide 05 可信扩展声明](../../guide/05-declarations-callables.md#可信扩展声明)的 Map receiver（v0.91，[启用账本](../../archive/migrations/v0.91-enablement.md)） |
| 路线图 | L16，Z7 |
| 前置 | [SPEC-0966](0966-trusted-extensions.md) 可信扩展声明；S1 可变捕获；N04 Borrow 函数形参的 callable view |

## 用户决定（2026-12-14）

[提案 §9](../../proposals/v1-undefined-surfaces.md#9-裁定结果2026-12-14)：G1 是（首批成员如下；`containsKey` 只作 `contains` 的别名）；
G2 是（Borrow 回调、同步非逃逸、元素 Borrow 交付、回调内 `return` 只结束本次回调、不能 `break`/`continue` 外层）；
G3 有条件是、放批次 C（`first`/`last` 不在本片）；F1 a（`koven.algorithms`，显式 import）；F2 只读算法四种 receiver 对齐。

## 范围

**顺序容器与 View**（`Array`/`List`/`MutableList`/`View` 各声明同一签名，共 32 个声明；以 `List<T>` 为例）：

| 成员 | 签名 |
|---|---|
| `isEmpty`、`isNotEmpty` | `borrow fun <T> List<T>.isEmpty(): Boolean` |
| `forEach` | `borrow fun <T> List<T>.forEach(action: (T) -> Unit): Unit` |
| `forEachIndexed` | `borrow fun <T> List<T>.forEachIndexed(action: (Int, T) -> Unit): Unit` |
| `any`、`all`、`none` | `borrow fun <T> List<T>.any(predicate: (T) -> Boolean): Boolean` |
| `count` | `borrow fun <T> List<T>.count(predicate: (T) -> Boolean): Int` |

**Map 与 MutableMap**（各声明同一签名，共 8 个声明）：

| 成员 | 签名 |
|---|---|
| `isEmpty`、`isNotEmpty` | `borrow fun <K : Hashable, V> Map<K, V>.isEmpty(): Boolean` |
| `forEach` | `borrow fun <K : Hashable, V> Map<K, V>.forEach(action: (K, V) -> Unit): Unit` |
| `containsKey` | `borrow fun <K : Hashable, V> Map<K, V>.containsKey(key: K): Boolean`（= `this.contains(key)`） |

**语言基底改动（v0.91 显式写出）**：Guide 05 可信扩展 receiver 集合增加 `Map<K, V>`、`MutableMap<K, V>`，
两者互不匹配；键位置仍受 `Hashable` 准入。回调合同 1–6 写入 Guide 12，S3 与本片共用。

## 设计与实现落点

1. **lang-frontend（前端改动）**：
   - `crates/lang-frontend/src/type_checking/compilation_unit/signatures/trusted_extension.rs`：`is_trusted_extension_receiver`
     接纳 `IntrinsicTypeConstructor::Map`/`MutableMap`（两个类型实参，各自为具体类型或扩展自身类型参数），键类型参数须带
     `Hashable` 上界，否则沿用 L0161；超出集合的可信源声明仍 L0164，用户源码仍 L0176。
   - `crates/lang-frontend/src/type_checking/compilation_unit/bodies/checker/calls/trusted_extension.rs`：`trusted_receiver_matches`
     与 `trusted_extension_receiver_types` 支持双参数 intrinsic receiver 的结构匹配；Map 的内建成员（`size`、`contains`、`get`、
     `put`、`remove`、`requireValue`、`withValue`、`consume` 等）按“成员优先、不回退”先于扩展。
   - `crates/lang-frontend/src/type_checking/trusted_extension.rs`：receiver 模板记录两个元素位置（若当前只容纳单元素）。
2. **lang-std**：新增 `crates/lang-std/koven/algorithms/iteration.ko`（`package koven.algorithms`），40 个 `borrow fun`：
   顺序容器以 `for` 遍历（`forEachIndexed` 自计索引，`any`/`all`/`none` 结果确定即 `return`）；Map 以
   `for ((key, value) in this) { action(key, value) }`、`this.size == 0`、`this.contains(key)` 实现。
3. **lang-cli**：`crates/lang-cli/src/standard_sources.rs` 追加该源并授予可信扩展身份（复用现有授权，不新增第二套），
   `standard_sources/tests.rs` 补身份用例。
4. **lang-codegen**：预期不改；若 Map receiver 的 `this` 在 `unit_lower.rs` 合成 Borrow 参数路径未覆盖双参数 intrinsic，按需补齐并在
   `crates/lang-codegen/src/ssa/trusted_extension_tests.rs` 加一例。

## 实施记录（2026-12-15，分支 `feature/spec-0972-impl`）

- **前端**：`is_trusted_extension_receiver` 接纳双参数 `Map`/`MutableMap`；调用侧 `trusted_receiver_matches` 原本即按构造器与
  实参逐项递归匹配，`trusted_extension.rs` 的 receiver 模板本就记录整个类型，三处中只需改签名准入一处。键的 `Hashable`
  准入沿用既有 Map 类型检查（未带上界时 L0161）。
- **lang-std / lang-cli**：`koven/algorithms/iteration.ko` 40 个 `borrow fun`，按落点第 2 条以 `for`、`this.size`、
  `this.contains(key)` 实现；作为第 13 个常驻内嵌标准源追加在 descriptor 末尾，只授予范围扩展身份（即可信扩展来源），
  不授予 N1a producer 原语。
- **codegen（与落点第 4 条的偏离）**：`unit_lower.rs` 不需改；实际拒绝点在 refine 容器 `for` 的
  `named_container_symbol`，它只接受具名容器根。现对“无 nominal receiver 且 `this` 已解析为符号”（即可信扩展的合成
  Borrow 形参，与 `unit_lower` 读取 `this` 的既有规则相同）放行；nominal 方法 receiver 的 `this` 仍拒绝。
- **原生覆盖边界**：下列三种形状 `check` 通过、`build` 以退出码 2 显式失败（`UnsupportedNode`），同形的普通用户泛型
  函数同样失败，不是本片引入的缺口；已登记 [known-limitations](../../tutorials/known-limitations.md)，各附可运行绕行写法：
  1. Map/MutableMap 成员：泛型 `Map<K, V>` 形参在 `resolve_concrete_type` 不能降级（`map-algorithms`）；
  2. mutating closure 交给泛型函数，含 `forEach { x -> sum = sum + x }`（`generic-mutating-closure`）；
  3. 回调内的 lambda 捕获外层回调形参，如 `forEach { x -> xs.count { y -> y <= x } }`（`nested-capturing-lambda`）。
  后续（E3 标准库调用与泛型布局候选）：三条均已原生交付，对应已知限制条目已删除。

## 验收（先写失败测试）

| 项 | 证据 | 结果 |
|---|---|---|
| 可信源 `Map`/`MutableMap` receiver 扩展可绑定；用户源码同形声明报 L0176；`Map` 扩展不匹配 `MutableMap` receiver；Map 内建成员优先 | `lang-frontend/tests/type_trusted_extension.rs` 新增 4 例（含具体键值逐项匹配、无 `Hashable` 上界 L0161）；原 L0164 反例中的 `Map` 换成 `Rc<Int>`；先失败 3 例后实现 | 通过 |
| 未 import 不可见；四种顺序 receiver 与两种 Map receiver 均可调用 | native_cli `collection_iteration`：未 import 的 `isEmpty` 报 L0165；四种顺序 receiver 两入口原生执行；两种 Map receiver `check` 通过 | 顺序 receiver 通过；Map receiver 仅前端，原生 `build` 显式失败（见上） |
| `forEach` 可变捕获局部 `var` 求和；`forEachIndexed` 索引从 0 起，`View` 为相对偏移 | `forEachIndexed` 的 Array/MutableList/View（相对偏移 `0:2 1:3`）原生执行；可变捕获求和 `check` 通过 | 索引通过；可变捕获求和仅前端，原生显式失败（`generic-mutating-closure`） |
| `any`/`all`/`none` 短路（回调打印观察停止点）；空 receiver 结果分别为 `false`/`true`/`true`；`count` 全量计数 | `any_all_none_stop_once_the_result_is_known`、`sequential_receivers_share_one_contract_in_both_entries`（空 receiver 回调从不调用） | 通过 |
| Map `forEach` 按插入序交付 Borrow 键值（`String` 键值不移出；nullable `V` 收到 `null`）；`containsKey` 与 `contains` 一致 | `shapes_outside_native_coverage_check_cleanly_and_fail_build_explicitly` 的 Map 程序 `check` 通过 | 仅前端；插入序与 `null` 交付的运行时观察**未验证**（原生不能构建） |
| 回调内修改同一容器报 L0135；回调内 `return` 只结束本次回调；回调内 `break` 被拒绝 | `callback_conflicts_breaks_and_missing_imports_are_rejected`：List `add` 与 Map `put` 均 L0135、`break` L0142、MoveOnly 元素移出 L0133；`return_inside_a_callback_ends_only_that_invocation` 原生执行 | 通过；L0135 的消息为闭包捕获不可变（“captured bindings are immutable in v1 closures”），见剩余不确定性 |
| 回调合同 1/2/4/6 其余后果 | `move` 闭包作回调、MoveOnly `Item` 元素只读、回调内共享读取同一容器 `size`（合同 4）原生执行；回调内 `error` 以 134 退出且不继续后续元素（合同 6） | 通过 |
| codegen：可信扩展 `for (element in this)` 降级 | `lang-codegen` `trusted_extension_tests` 新增带 Borrow 回调形参的扩展，SSA 校验与 LLVM 渲染 | 通过 |
| 回归 | 见下节 | 见下节 |

### 回归命令（macOS 本地，`CARGO_TARGET_DIR` 独立，`-j 4`）

| 命令 | 结果 |
|---|---|
| `cargo fmt --all --check` | 通过 |
| `cargo clippy -j 4 -p lang-frontend -p lang-codegen -p lang-cli --all-targets -- -D warnings` | 通过（无 warning） |
| `cargo test -j 4 -p lang-frontend -q` | 4581 通过 / 0 失败（22 ignored，既有） |
| `cargo test -j 4 -p lang-codegen --lib -q -- trusted_extension refine range container_for` | 1070 通过 / 0 失败（60 ignored，既有） |
| `cargo test -j 4 -p lang-cli --bin kovenc -q standard_sources` / `unit_build` | 17 / 3 通过 |
| `cargo test -j 4 -p lang-cli --test native_cli -q` 过滤 `collection_iteration` / `map` / `trusted` / `take` / `drop` / `range` | 7 / 50 / 2 / 3 / 30 / 11 通过 |
| `cargo test -j 4 -p lang-cli --test range_project_cli -q`、`--test test_cli -q` | 50 / 15 通过 |
| `python3 scripts/check_known_limitations.py --cli …/kovenc` | 7 条全部复现，绕行输出一致 |
| `python3 scripts/conformance_gate.py --cli …/kovenc` | probes 181/182（1 条既有 known_unimplemented）、programs 10/10，regression 0 |
| `python3 scripts/check_rust_sizes.py --base origin/main` | 通过（4 个既有超限例外，均非本片文件） |
| `python3 scripts/check_docs.py` | 通过 |

未运行：`lang-codegen` 全量、`lang-cli` 全量、`lang-lsp`、Linux 宿主与 CI。

## 剩余不确定性

- 现有扩展 receiver 匹配已按任意参数个数递归，双参数 Map receiver 无需额外模板改动（原不确定性已消除）。
- `isEmpty` 等须 import `koven.algorithms` 才可见，与 Kotlin（成员，自动可见）不同；这是 F1/G1 的直接结果，不在本片改变。
- 回调内修改同一容器的 L0135 由“闭包捕获不可变”规则产生，主消息不是 receiver 共享借用冲突；结果码与 Guide 一致，
  消息是否需要改为借用冲突措辞未定。
- Map 成员、可变捕获求和与嵌套捕获 lambda 的原生支持属于泛型 Map 形参、泛型 mutating closure 与嵌套捕获的 codegen
  工作，超出本片；在此之前 Map 成员只有前端证据，插入序与 nullable `V` 的运行时交付未经原生观察。
- 同时进行的 SPEC-0980 也在 `standard_sources.rs` 追加常驻源（`transforms.ko`）；合流时 descriptor 计数、
  `EMBEDDED_STANDARD` 长度与身份测试解构需按两源合并调整。

## 非目标

`first`/`last`（批次 C）、`String.isEmpty`（Q-X1 a）、其他 Map 高层成员（`keys`、`values`、`getOrDefault` 等）、顺序容器 `in`、新增诊断码。

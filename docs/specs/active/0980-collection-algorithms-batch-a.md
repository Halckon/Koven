# SPEC-0980：owned 集合算法 S3 批次 A（map / fold / contains / indexOf）

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：实现或维护 `koven.algorithms` 的 `map`、`fold`、`contains`、`indexOf` 时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 5（可信标准源 `.ko`）；2（标准源授权与成员定型回归）；3（回调与 receiver 借用回归）；4 复用既有调用、闭包与 `List(size, init)` lowering |
| 语言规范 | [Guide 12 只读集合算法与高层基础 API](../../guide/12-collections-destructuring.md#只读集合算法与高层基础-api)（v0.91，[启用账本](../../archive/migrations/v0.91-enablement.md)） |
| 路线图 | S3（批次 A），Z7 |
| 前置 | [SPEC-0966](0966-trusted-extensions.md) 可信扩展声明；[SPEC-0967](0967-lambda-result-inference.md) lambda 结果补解（`map` 的 `R`） |

## 用户决定（2026-12-14）

[提案 §9](../../proposals/v1-undefined-surfaces.md#9-裁定结果2026-12-14)：F1 a（`koven.algorithms`，显式 import）；
F2 限定后是（只读算法在 `Array`/`List`/`MutableList`/`View` 四种 receiver 上同签名，原地算法只给 `Array`/`MutableList`，不在本片）；
F3 a、F6 是（不提供 `filter`、`sorted()`、`reversed()`）；F7 限定后是（左先右后、各求值一次）；
F8：`MoveOnly` 累加器的 `fold` 延后，不用未定签名占位（用户确认）。

## 范围

四个成员 × 四种 receiver（共 16 个声明），签名以 `List<T>` 为例，其他 receiver 只换 receiver 类型：

| 成员 | 签名 |
|---|---|
| `map` | `borrow fun <T, R> List<T>.map(transform: (T) -> R): List<R>`（四种 receiver 的结果都是 `List<R>`） |
| `fold` | `borrow fun <T, R : Copyable> List<T>.fold(own initial: R, operation: (own R, T) -> R): R` |
| `contains` | `borrow fun <T : Equatable> List<T>.contains(element: T): Boolean` |
| `indexOf` | `borrow fun <T : Equatable> List<T>.indexOf(element: T): Int`（未找到 `-1`；`View` 为相对偏移） |

语义与回调合同以 Guide 12 为准，本 Spec 不复述。

**`fold` 的 v1 签名（用户 2026-12-15 裁定 B）**：`own initial` 与 `(own R, T) -> R`，本片另限 `R : Copyable`；日后 `MoveOnly` 累加器只需放宽上界，调用与签名形状不变。

**F7 的落点**：方法调用形态已由现行调用规则保证“receiver 先、实参后、各求值一次”。F7 本身针对的 `x in list`/`x !in list` 糖
移出本片，见下。

## 移出本批

- **顺序容器的 `x in list` / `x !in list`（Q-F7）**：现行 Guide 04 只给 Range 与 Map 定义了 `in`；Map 的 `in` 是无需 import 的
  预声明能力，而本片的 `contains` 只在 `import koven.algorithms` 后可见。`x in list` 是否须先 import、是否作为 `contains` 的语法糖还是
  编译器绑定能力，现行 Guide 没有答案，不在本片补齐。v0.91 条文把它列为非目标。

## 用户裁定（2026-12-15）

1. **`x in list` 的可见性**：采用 (b)，与 Map `in` 一样为编译器预声明能力，无需 import，`T : Equatable`。不属于本片；另开 Spec 与 Guide 增量。
2. **`fold` 签名**：采用 (b)，`own initial: R`、`(own R, T) -> R`，本片暂限 `R : Copyable`；日后只放宽上界。
3. **`contains`/`indexOf` 对浮点**：接受按 IEEE 754 `==` 的偏离（`NaN` 永不被包含），Guide 12 已注明与 Kotlin 不同。

## 设计与实现落点

1. **lang-std**：新增 `crates/lang-std/koven/algorithms/transforms.ko`（`package koven.algorithms`），写出 16 个 `borrow fun` 扩展。
   - `map`：`List<R>(this.size) { i -> transform(this[i]) }`，复用预声明 `List(size, initializer)` 的升序初始化；`View` receiver 需要
     元素索引读取，若现行 View 只有 `for` 迭代原语，则以 `for` + 局部 `MutableList<R>` 收集后再交付 `List<R>` 的路径不可用（`MutableList`
     无 `consume()` 转 `List`），须在实现前核对 View 索引原语是否已由编译器绑定；不新增按算法名的 intrinsic。
   - `fold`/`contains`/`indexOf`：`for` 遍历（`indexOf` 用索引计数），`contains`/`indexOf` 首个相等即 `return`。
2. **lang-cli**：`crates/lang-cli/src/standard_sources.rs` 追加该源并按现有范围源授权方式授予可信扩展身份
   （`authorize_range_source` 或同级授权，不新增第二套授权）；既有标准 descriptor 顺序不变；`standard_sources/tests.rs` 补身份用例。
3. **lang-frontend**：receiver 集合已含四种顺序 receiver，原则上无需改准入。需回归：
   `type_checking/compilation_unit/signatures/trusted_extension.rs`（`R : Copyable`、`T : Equatable` 上界在扩展声明上的检查）、
   `.../bodies/checker/calls/trusted_extension.rs`（同名扩展按 receiver 精确选择，`List`/`MutableList` 不互配）与 SPEC-0967 的唯一候选补解
   在“同名四个 receiver 扩展”下仍只剩一个候选。
4. **lang-codegen**：不改；由 native_cli 验证 Borrow 回调、闭包捕获 Borrow 函数形参与 receiver、泛型实例化。
   `crates/lang-codegen/src/ssa/trusted_extension_tests.rs` 可补一例容器 receiver 的直接调用。
5. **文档**：Guide 02 标准源表已注明续增；Architecture 与已知限制页随实现同步。

## 验收（先写失败测试）

| 项 | 证据 | 结果 |
|---|---|---|
| 未 import `koven.algorithms` 时 `xs.map { ... }` 不可见；import 后四种 receiver 均可调用 | `crates/lang-frontend/tests/type_collection_algorithms.rs` `members_are_invisible_until_imported`、`calls_select_the_declaration_for_the_exact_receiver_without_cross_matching` | 通过（前端）；未 import 时沿既有 deferred 路径，不发布 receiver 调用 |
| `listOf(1, 2, 3).map { it * 2 }` 得 `[2, 4, 6]`，`R` 由 lambda 结果得出；`Array`/`MutableList`/`View` 结果均为 `List<R>` | 同上（四种 receiver 以 `List<R>` expected 定型）；先失败（L0140）后修复补解 | 前端通过；**native 未交付**：`map` 构建报 UnsupportedNode（`crates/lang-cli/tests/native_cli/collection_algorithms.rs` `map_and_mutating_callbacks_are_structurally_unsupported_on_native`，已知限制 `collection-map`） |
| `map` 对 `MoveOnly` 元素以 Borrow 交付（`{ it.byteLength() }` 合法，`{ it }` 移出报错），回调按升序各调用一次（打印观察） | `crates/lang-cli/tests/native_cli/collection_algorithms.rs`：`{ it.byteLength() }` check 通过；`{ it }` 报 L0133 | 前端/所有权通过；升序打印观察因 `map` native 未交付而以 `fold` 代测（下行） |
| `xs.fold(0L) { acc, x -> acc + x }` 求和；空 receiver 返回初值；`R` 为 `MoveOnly`（如 `String`）报 L0115 | `crates/lang-cli/tests/native_cli/collection_algorithms.rs` `fold_contains_and_index_of_run_on_every_receiver`、`bounds_reject_move_only_accumulators_and_non_equatable_elements`；`crates/lang-frontend/tests/type_collection_algorithms.rs` `fold_rejects_a_move_only_accumulator_with_l0115` | 通过（native 四种 receiver） |
| `contains`/`indexOf`：命中、未命中（`-1`）、首个匹配即停止、`View` 相对偏移；`T` 不满足 `Equatable`（普通 class）报 L0161 | `crates/lang-cli/tests/native_cli/collection_algorithms.rs` 前两例（含重复元素取首个索引、View 偏移、String 元素、`NaN`）；`crates/lang-frontend/tests/type_collection_algorithms.rs` `contains_and_index_of_require_equatable_elements_with_l0161` | 通过；“停止”以首个索引结果观察（`==` 无副作用，比较次数不可观察） |
| 回调内修改同一容器报 L0135；可变捕获局部 `var` 合法；回调内 `return` 只结束本次回调 | `crates/lang-cli/tests/native_cli/collection_algorithms.rs` `callbacks_cannot_mutate_the_receiver_or_move_borrowed_elements`（L0135）、`fold_visits_in_order_and_callback_return_ends_only_that_call`（升序 + `return`） | L0135 与 `return` 通过；可变捕获前端合法；native 已交付（`crates/lang-cli/tests/native_cli/generic_mutating_callback.rs`，含真实标准库 `fold` 转交） |
| `List` 扩展不匹配 `MutableList` receiver（各自声明生效，不歧义） | `crates/lang-frontend/tests/type_collection_algorithms.rs` `calls_select_the_declaration_for_the_exact_receiver_without_cross_matching` | 通过 |
| 回归：`cargo test -p lang-frontend`、`native_cli` 定向、`range_project_cli`、`kovenc standard_sources`、`check_docs` | 见下“验证记录” | 见下 |

### 实现结论与已知限制

- 标准源 `crates/lang-std/koven/algorithms/transforms.ko`，宿主追加在全部常驻标准源之后，只授予范围扩展身份。
- 前端最小修复：`calls/lambda_result.rs` 的第二段部分解原只取范围扩展 receiver 模板，补上与第一段相同的可信扩展回退；
  否则 `map` 的 `T` 无解、`R` 报 L0140。
- native 缺口与处理：(1) 扩展 receiver `this` 作 `for` 源不支持 → fold/contains/indexOf 以 ranges.ko 同形的私有顶层
  helper 转发，纯 `.ko` 绕开；(2) View 无索引原语 → `View.map` 以同包 `drop` 取元素；(3) 闭包捕获函数值无 concrete ABI
  （`docs/architecture/callable-instance-plans.md`）→ `map` 四种 receiver 在 native 报 UnsupportedNode；(4) 泛型被调方的
  可变捕获回调无 direct-borrowed ABI → native 报 UnsupportedNode。(3)(4) 需新 ABI，超出本片最小修复，记入已知限制页。
- 另见既有缺口（与本片无关，未修）：同一函数内有活跃 `borrow val` 范围绑定时，lambda 体内含调用的二元表达式 native 被拒；
  lambda 内嵌套 lambda（如回调内再调用算法）native 被拒；临时 `listOf(...)` 直接作 `for` 源且循环体更新外层 `var` 时 native 被拒（已知限制页绕行先绑定局部 `val`）。

### 验证记录

2026-12-15，macOS 本机，分支 `feature/spec-0971-impl`（基点 `7b42bf650`），`CARGO_TARGET_DIR` 独立。

| 命令 | 结果 |
|---|---|
| `cargo fmt --all --check` | 通过 |
| `cargo clippy -j 4 -p lang-frontend -p lang-codegen -p lang-cli --all-targets -- -D warnings` | 通过 |
| `cargo test -j 4 -p lang-frontend -q` | 通过（4582 passed，0 failed，22 ignored） |
| `cargo test -p lang-frontend --test type_collection_algorithms` | 5 passed；修复前 `calls_select…` 以 L0140 失败 |
| `cargo test -p lang-cli --test native_cli -q` 过滤 `collection_algorithms`／`lambda_result_inference`／`lambda_tail_inference`／`lambda_return_inference`／`function_reference` | 6／1／3／6／8 passed |
| `cargo test -p lang-cli --test range_project_cli -q` | 50 passed |
| `cargo test -j 4 -p lang-cli --bin kovenc -q standard_sources` | 17 passed |
| `cargo test -p lang-std -q` | 通过 |
| `python3 scripts/conformance_gate.py --cli $CARGO_TARGET_DIR/debug/kovenc` | 通过：programs 10/10，probes 181/182（known_unimplemented 1，regression 0） |
| `python3 scripts/check_known_limitations.py --cli …/kovenc` | 6 条均复现（含新增 `collection-map`、`collection-mutating-callback`） |
| `python3 scripts/check_rust_sizes.py --base origin/main` | 通过（仅报告 4 个既有例外，无新增超限） |
| `python3 scripts/check_docs.py` | 通过 |
| `native_cli` 全量、`cargo test --workspace`、Linux CI | 未运行 |

## 非目标

`filter`、`sorted()`、`reversed()`、原地算法与 `swap`（批次 B）、`MoveOnly` 累加器 `fold`、`x in list`、新增诊断码。

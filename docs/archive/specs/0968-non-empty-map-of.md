# SPEC-0968：非空 mapOf / mutableMapOf（S6）

> **性质**：交付合同和验收账本 · **状态**：done · **读取时机**：维护 Map 预声明构造、`to` 的 expected 流入或 Map 构造 lowering 时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | 2（构造定型）；4/5（Map 构造 lowering，复用 put） |
| 语言规范 | [Guide 12 Map 工厂函数](../../guide/12-collections-destructuring.md#map--mutablemap-键值容器所有权规范)（v0.90，[启用账本](../migrations/v0.90-enablement.md)） |
| 路线图 | S6 |
| 前置 | 空 `mapOf()`/`mutableMapOf()`；标准 `Pair` 与中缀 `to`（v0.51） |

## 用户决定（2026-12-14）

H1–H4 是：预声明构造、不依赖 `vararg`；expected 流入直接写出的 `a to b`，无 expected 时首个完整 `Pair` 定型，不求公共父类型；
先从左到右求值全部实参再按序插入；重复键替换键与值、位置不变、旧键值各析构一次；补 `?` 提前返回时已形成 `Pair` 的精确清理用例。

## 设计

- **Phase 2**（`type_checking/compilation_unit/bodies/checker/map_construction.rs`）：`K`、`V` 依次取自显式类型实参、
  expected `Map`/`MutableMap`，都没有时先无 expected 检查首个实参，取其标准 `Pair` 的两个分量（不是 `Pair` 报 L0084，
  分量为 `Nothing`/无上下文 `null` 报 L0126；首个实参自身已报错时不级联）。随后照旧检查 Hashable 与可存储性，再以
  `Pair<K, V>` 为 expected 逐个检查其余实参（复用构造器 expected-first，因此直接写出的 `a to b` 两侧得到 `K`、`V`）。
  具名或带 mode 标记的实参报 L0120/L0122。`UnitMapConstructionDescriptor` 新增 `entry_type`（非空时为 `Pair<K, V>`），
  空构造行为不变。
- **Phase 3**（`ownership_checking/compilation_unit/contracts/map.rs`）：非空构造的每个实参发布 Value 实参合同，
  形参类型为 `Pair<K, V>`，与 list-form 容器元素相同；因此实参被移入，`?` 提前返回时已形成的临时值走既有清理规划。
- **Phase 4/5**：原生需把每个 `Pair` 拆为键值并对新 Map 依次 `MapPut`。per-family lowering 不支持泛型 value class
  拆解，拆解只在 Refine 层（E3）存在；按“不碰 E2/E3”的约束，本片只让两条路径结构化拒绝：Refine 子集对带 `entry_type`
  的构造不准入，`unit_lower` 与 Refine 构建遇到非空构造报 UnsupportedNode，不会把实参当空 Map 静默丢弃。
  已知限制页登记该缺口与绕行写法（空 `mutableMapOf` 加 `put`）。

## 验收（先写失败测试）

| 项 | 证据 | 结果 |
|---|---|---|
| `mapOf("a" to 1, "b" to 2)` 定型 `Map<String, Int>`，按插入序遍历 | native_cli `non_empty_map_of::first_pair_types_the_map_without_context`（check）；native_cli `non_empty_map_of_native::evaluates_every_pair_before_inserting_and_replaces_duplicates_in_place`（双入口遍历） | 通过（E3 原生） |
| expected `Map<String, Long>` 使 `"a" to 1` 的 1 定型为 Long；expected `V?` 时 `null` 可作值 | `expected_map_type_flows_into_each_pair`、`explicit_type_arguments_and_generic_context_are_accepted`（check） | 通过 |
| 无 expected 时第二个实参类型不同 → 类型错误（不求公共父类型）；`K` 非 Hashable → L0161 | `later_pairs_must_match_the_first_pair_type`（L0084）、`non_hashable_key_is_rejected`、`non_pair_and_untyped_null_first_pair_are_rejected`（非 Pair L0084；无上下文 null 由操作数报 L0083，不级联 L0126） | 通过 |
| `mutableMapOf` 非空形式可继续 put/remove | `expected_map_type_flows_into_each_pair`（check 中 put）；native_cli `non_empty_map_of_native::mutable_non_empty_map_supports_put_and_remove`（双入口） | 通过（E3 原生） |
| 重复键：后者替换键与值、位置不变，旧键值各析构一次（用带 deinit 的 MoveOnly 值观察） | native_cli `non_empty_map_of_native::evaluates_every_pair_before_inserting_and_replaces_duplicates_in_place`（双入口逐行断言实际析构顺序） | 通过（E3 原生） |
| 实参全部先求值再插入（带打印的实参观察顺序） | 同上（先打印全部 `key`/`make`，再 `built`） | 通过（E3 原生） |
| 后一个实参 `?` 提前返回时前面已形成的 `Pair` 精确清理、Map 未构造 | `question_mark_in_a_later_entry_is_accepted`（check）；native_cli `non_empty_map_of_native::question_mark_cleans_only_formed_pairs_and_builds_no_map`（双入口：只析构已形成的 Pair，不出现 `built`） | 通过（E3 原生） |
| Pair 实参按值移入，之后再用报移动后使用 | `pair_arguments_are_moved_into_the_map` | 通过 |
| 原生构建（E3 起取代原“结构化拒绝”项） | native_cli `non_empty_map_of_native::*` 8 项双入口运行；已知限制 `non-empty-map-of` 已删除 | 通过 |
| 回归 | 见下 | 见下 |

回归（2026-12-15，macOS arm64，本工作树独立 target，`-j 4` 顺序执行）：
`cargo fmt --all --check` 通过；`cargo test -p lang-frontend --no-fail-fast` 4555 项通过、0 失败；
`cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --all-targets -- -D warnings` 通过；
`native_cli map` 过滤 50 项通过（含本片 9 项）；`conformance_gate.py --cli <t-0968>/debug/kovenc` 通过
（probes 181/182，1 项为既有 known_unimplemented，regression 0，programs 10/10）；`check_known_limitations.py` 4 项复现；
`check_rust_sizes.py --base origin/main` 通过；`check_docs.py` 通过。未跑：lang-codegen 与 lang-cli 全量（依赖 CI）。

## 剩余不确定性

- 原生交付已由 E3 候选补齐（Refine 层先求值全部 Pair 再逐个 MapPut，复用既有 Pair 布局与 put 路径），
  证据见上表 E3 行；仍待合入 main。
- 旧的文件级 Phase 2 oracle（`type_checking/checker/map.rs`，仅测试用）未同步，仍拒绝带实参的构造。

> **归档记录（2026-12-17）**：PR #908（`1d56d006e`）已合入主干并通过 CI，双入口原生 8 项测试通过且已移除已知限制，归档收口。

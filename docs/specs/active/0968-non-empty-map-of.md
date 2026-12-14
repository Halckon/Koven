# SPEC-0968：非空 mapOf / mutableMapOf（S6）

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 Map 预声明构造、`to` 的 expected 流入或 Map 构造 lowering 时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2（构造定型）；4/5（Map 构造 lowering，复用 put） |
| 语言规范 | [Guide 12 Map 工厂函数](../../guide/12-collections-destructuring.md#map--mutablemap-键值容器所有权规范)（v0.86，[启用账本](../../archive/migrations/v0.86-enablement.md)） |
| 路线图 | S6 |
| 前置 | 空 `mapOf()`/`mutableMapOf()`；标准 `Pair` 与中缀 `to`（v0.51） |

## 用户决定（2026-12-14）

H1–H4 是：预声明构造、不依赖 `vararg`；expected 流入直接写出的 `a to b`，无 expected 时首个完整 `Pair` 定型，不求公共父类型；
先从左到右求值全部实参再按序插入；重复键替换键与值、位置不变、旧键值各析构一次；补 `?` 提前返回时已形成 `Pair` 的精确清理用例。

## 验收（先写失败测试）

| 项 | 证据 | 结果 |
|---|---|---|
| `mapOf("a" to 1, "b" to 2)` 定型 `Map<String, Int>`，按插入序遍历 | frontend + native_cli | 待验 |
| expected `Map<String, Long>` 使 `"a" to 1` 的 1 定型为 Long；expected `V?` 时 `null` 可作值 | frontend + native_cli | 待验 |
| 无 expected 时第二个实参类型不同 → 类型错误（不求公共父类型）；`K` 非 Hashable → L0161 | frontend 负例 | 待验 |
| `mutableMapOf` 非空形式可继续 put/remove | native_cli | 待验 |
| 重复键：后者替换键与值、位置不变，旧键值各析构一次（用带 deinit 的 MoveOnly 值观察） | native_cli | 待验 |
| 实参全部先求值再插入（带打印的实参观察顺序） | native_cli | 待验 |
| 后一个实参 `?` 提前返回时前面已形成的 `Pair` 精确清理、Map 未构造 | native_cli | 待验 |

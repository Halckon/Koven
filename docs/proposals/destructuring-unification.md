# `value class` 解构语义统一候选提案（`val` vs `for`）

> **性质**：非规范候选设计 · **状态**：proposed（未启用） · **读取时机**：评估并裁决局部 `val` 解构与顺序容器 `for` 解构语义统一（Guide v0.74 评审 `D-NEW-2`）时 · **唯一真源**：本文件（不修改现行 Guide；正式启用须形成新 Guide 版本与独立 Spec）

---

## 1. 问题定义：静默语义分裂（Silent Semantic Footgun）

在现行 Guide v0.74 中，对同一个 `value class Point(val x: Int, val y: Int)`，两种解构语法采取了互相静默反转的绑定规则：

| 位置 | 现行规则 | 源码示例 | 绑定结果 | `_` 丢弃 |
|---|---|---|---|---|
| 局部 `val (a, b) = p` | **按字段名匹配**（Guide 11 / 12，`destructuring.rs`） | `val (y, x) = p` | `y == p.y`，`x == p.x` | 禁止（Parser `L0042`） |
| 顺序容器 `for ((a, b) in points)` | **按声明位置匹配**（Guide 12，`iteration.rs`） | `for ((y, x) in points)` | `y == p.x`，`x == p.y` | 允许（`for ((_, y) in points)`） |
| 键值容器 `for ((k, v) in map)` | 固定双元按位置匹配（Guide 12） | `for ((k, v) in map)` | `k == key`，`v == value` | 禁止 |

核心风险：**完全相同的 `(y, x)` 写法在 `val` 与 `for` 中绑定到相反的字段且编译器零报错**。一旦用户习惯其中一种模型并在另一处重排或重命名变量，就会引入隐蔽逻辑缺陷。

---

## 2. 仓库实证摸底（`e289bfd13`）

在修改前静态扫描全仓 `conformance/` 与 `crates/`，发现以下必须直面的工程约束：

1. **大量既有测试依赖 `for ((a, b) in listOfValueClass)` 的按位置匹配与 `_` 跳过**：
   - 如 `for ((_, flag) in xs)`、`for ((value, _) in listOf(Pair(20, 22)))`、`for ((a, b) in pairs)`（`Pair` 字段名为 `first`/`second`），分散在 `lang-frontend/tests/type_iteration_unit.rs`、`multifile_type_checking/iteration.rs`、`final_type_admission/complete.rs`、`lang-codegen/src/native_sequential_for_tests.rs`、`native/unit_owned_null_cleanup_tests.rs`、`lang-cli/tests/fixtures/while-flow-0330/local-destructuring.ko` 等约 20–30 处测试。
2. **既有 V1 验收程序与 Guide v0.46 依赖局部 `val` 的按名匹配**：
   - `conformance/programs/worker_pipeline/main.ko` 使用 `val (sender, receiver) = channel<Int>()`（字段名 `sender`, `receiver`，且与声明顺序一致）；
   - `conformance/programs/query_pipeline/main.ko` 第 80 行 `val (tier, region) = MetricKey("us", 1)` 按名解构，而 `MetricKey` 的声明顺序是 `(val region: String, val tier: Int)`，绑定顺序与声明顺序**相反**（见 §3.1 兼容性反例）；
   - Guide 11/12 明确写出 `val (second, first) = pair` 合法。
3. **`_` 丢弃与按名匹配存在天然张力**：
   - 按位置匹配天然支持 `(_, flag)`（第 0 个位置跳过，第 1 个位置绑定）；
   - 纯按名匹配中，`_` 没有字段名，若直接把 `for` 改成纯按名匹配，**要么删除 `for ((_, flag) in xs)` 的 `_` 能力**（倒退），**要么必须引入重命名/字段级丢弃语法**（如 `val (x = _, y = flag)` 或部分解构 `val (y, ..)`）。

---

## 3. 候选方案对比

### 方案 A：统一为「按字段名匹配」（`for` 对 `value class` 向局部 `val` 看齐）

- **规则**：`value class` 在 `val (...)` 与顺序容器 `for ((...) in xs)` 中统一按主构造器字段名匹配；`Map` 因非 `value class` 保持双元 `(key, value)` 位置匹配。
- **关于 `_` 与部分解构的两种子策略**：
  - **A1（严格完整按名）**：`for` 对 `value class` 也不再允许 `_`（与局部 `val` 完全同构）；
  - **A2（支持部分按名或显式跳过）**：允许 `for ((y, ..) in points)` 或 `val (x = a, y = _)` 语法（需新增 Parser/EBNF 语法与 F5 门禁）。
- **优点**：
  - 彻底保持 Koven v0.46 确立的“按字段名解构不怕字段重排”安全哲学；
  - 无需修改 `worker_pipeline` / `query_pipeline` 及既有 v0.46 `val` 按名测试。
- **缺点**：
  - 破坏约 20–30 处既有 `for ((a, b) in pairs)` / `for ((_, flag) in xs)` 测试；
  - 对通用 `Pair<A, B>` 写 `for ((first, second) in pairs)` 时不能顺手改名为 `k, v`（除非走 A2 引入重命名语法）。

### 方案 B：统一为「按声明位置匹配」（局部 `val` 向 `for` 与 `Map` / `componentN()` 看齐）

- **规则**：`value class` 在 `val (a, b) = p` 与 `for ((a, b) in points)` 中统一按主构造器字段声明顺序匹配（完整字段数量仍由 `L0118` 检查），并与 `Map` 的 `for ((k, v) in m)` 及未来一般 `componentN()` 解构模型完全一致；可选在后续小 Spec 中对称允许 `val (_, b) = p`（仅当不绕过资源/Result 约束时）。
- **优点**：
  - **概念模型最简（最小作用量）**：`val (a, b) = p`、`for ((a, b) in points)`、`for ((k, v) in map)` 与 `componentN()` 全部共享唯一“位置绑定”模型，零分裂；
  - `for ((_, flag) in xs)` 与 `for ((a, b) in pairs)` 全部自然成立且不破坏现有 20–30 处测试；
  - 支持 `val (k, v) = pair`、`val (tx, rx) = channel<Int>()` 等简洁重命名，且对 `val (sender, receiver) = channel<Int>()` 保持 100% 源码兼容。
- **缺点**：
  - 放弃 v0.46 确立的 `val (second, first) = pair` 顺序无关按名绑定；
  - 需更新既有 v0.46 `val` 按名解构专项测试，并调整 Guide 11/12 的“按名匹配”决定（形成新 Guide 版本）。

### 方案 C：显式区分「按位置」与「按名称」两种语法（零歧义）

- **规则**：保留圆括号 `(a, b)` 一律按位置（或花括号 `{ x, y }` / 命名 `(x = a, y = b)` 按名称）。
- **优点**：同时支持重命名、字段顺序无关与 `_` 跳过，完全消除歧义。
- **缺点**：引入新语法形式，需同步调整 Parser、Formatter、LSP、tree-sitter 与 F5 门禁，v1 冻结前成本最高。

### 3.1 兼容性对比与反例

| 方案 | 冻结 V1 程序 | 既有 `for` 测试 | 新语法 | 主要风险 |
|---|---|---|---|---|
| A 统一按名 | 不受影响 | 约 20–30 处 `for ((_, x) in ...)` / `for ((a, b) in pairs)` 需改写或依赖 A2 新语法 | A1 无；A2 需要 | `for` 中 `_` 能力倒退（A1） |
| B 统一按位置 | **query_pipeline 被破坏**（见下） | 不受影响 | 无 | 旧圆括号写法被静默重解释 |
| C 显式区分 | 不受影响（圆括号保留旧含义） | 不受影响 | 需要 | Parser/Formatter/LSP/tree-sitter/F5 成本 |

**方案 B 的反例**：`query_pipeline` 第 80 行 `val (tier, region) = MetricKey("us", 1)`。现行按名规则下 `tier == 1`、`region == "us"`。若把旧圆括号重解释为按位置绑定，`tier` 会绑定第一个字段 `region: String`，`region` 会绑定第二个字段 `tier: Int`：两个局部变量的**类型互换**，后续 `MetricKey(region.clone(), tier)` 与插值 `t${tier}` 不再是原程序的含义。冻结验收程序的源码与 oracle 不得为适配新语义而修改；任何会改变它们含义的方案都必须以这一反例作为否决或迁移依据。

---

## 4. 评审建议与待决问题

- **初审建议（#806–#809 评审汇总，非多人共识）**：v1 保留旧圆括号写法的现有含义（局部 `val` 按名，`for` 按位置），不做静默重解释；若需要在 `val` 中按位置绑定，另行讨论**显式新语法**（方案 C 方向），并走新 Guide 版本与独立 Spec。
- **分项验收**：以下三项各自独立形成验收条目，不与绑定模型的选择捆绑，也不得靠修改冻结程序来证明：
  1. `_` 丢弃（`val` 中是否允许、`for` 中的现行行为）；
  2. `Map` 双元 `(key, value)` 解构（保持固定位置语义）；
  3. MoveOnly 分量的清理（未绑定或 `_` 丢弃的 MoveOnly 分量的 drop 时机与次数）。

- **当前状态**：Batch 1（PR #806）已在 Guide 11 与 Guide 12 双向补加显式警示，先消除文档隐蔽性。
- **待多方评审裁决**：
  1. 在 **方案 A（统一按名，选 A1 还是 A2）**、**方案 B（统一按位置）** 与 **方案 C（语法显式区分）** 之间，哪一项最符合 Koven v1 的“简洁、正交、最小作用量”原则？
  2. 该改动是否应在 **v1 冻结前**落地（形成新 Guide 版本，避免 v1 发布后成为永久兼容性历史包袱），还是留待 v2？

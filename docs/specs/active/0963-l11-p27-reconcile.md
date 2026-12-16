# SPEC-0963：L11 泛型资源轨道核对与 p27_thread 语料勘误

> **性质**：核对与验收账本 · **状态**：in-progress · **读取时机**：核对 L11 状态或 `p27_thread` 期望时 · **唯一真源**：本核对切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2、3（所有权与析构）、验收语料 |
| 语言规范 | [Guide 10 双轨析构](../../guide/10-ownership-borrowing-drop.md)、[Guide 13 受限线程](../../guide/13-program-runtime-standard-library.md) |
| 路线图 | [L11](../../roadmap/by-stage.md)、[V2](../../roadmap/by-stage.md#p5-验收与发布) |
| 前置 Spec | [SPEC-0915](../../archive/specs/0915-thread-frontend.md) |
| 语言语义变更 | 否 |

## 背景

v1 缺口复核发现两项与路线图记载不符：

1. **L11**：路线图记为 todo、Guide needed。Guide 10 双轨析构已规定：尚未实例化的类型参数按资源类型处理，
   在词法作用域结束时析构，不得提前析构。实现也已满足。
2. **`p27_thread`**：语料登记为 `known_unimplemented`（阻塞 T1/N04）。实际原因是探针缺少
   `koven.concurrent` 的显式导入（SPEC-0915 起要求），原源码在前端报 L0080。补上导入后，两种入口均输出 `thread`。

本切片只核对与勘误，不改编译器行为。

## 交付

- `crates/lang-cli/tests/native_cli/resource_scope_drop.rs` 新增
  `unconstrained_generic_values_drop_at_lexical_scope_end`。泛型函数体内未约束 `T` 的 `own` 形参与局部
  覆盖以下情形，双入口精确比对输出：
  - 最后一次使用后不提前析构；
  - 作用域结束时按声明逆序析构；
  - 原样返回后由调用者在其作用域末尾析构；
  - `T` 实例化为 Int、String 时不产生析构输出。
- 路线图 L11 改为 done、Guide enabled。
- `conformance/probes/p27_thread.ko` 前置 `import koven.concurrent.*`；期望改为 `run_ok`
  （`thread\n`，`v046_baseline_exempt`，不改写冻结基线），同步语料 README 与 Oracle 审计计数。

## 非目标与发现

泛型**类**以资源类型作实参，如 `class Holder<T>(val v: T)` 配 `Holder<R>(R(1))`，R 带 `deinit`。
该写法即使在 `main` 中直接构造，也报 `UnsupportedNode`，与泛型函数体无关，属于资源类型复合析构的覆盖缺口，
本切片不处理，交由资源机制所在的 E3 线评估。泛型体内以纯内存 `T`（Int、String）构造 `Holder<T>` 可以运行。

## 验收

| 项 | 命令 | 结果 |
|---|---|---|
| L11 回归 | `cargo test -p lang-cli --test native_cli unconstrained_generic_values` | 1/1（main 上即为绿，属核对，非红转绿） |
| p27 原源码 | `kovenc check p27_thread.ko`（勘误前） | L0080 unresolved name |
| p27 勘误后 | `python3 scripts/conformance_gate.py --probe p27_thread --no-programs` | pass_run 1/1 |
| 全语料 | `python3 scripts/conformance_gate.py`（macOS arm64） | 探针 182/182、程序 10/10，regression 0，known_unimplemented 0 |
| 期望派生 | `python3 scripts/conformance_gate.py --init-expectations` | p27 经 `V046_PROBE_OVERRIDES` 派生为 run_ok；ORACLE_AUDIT 与 README 计数随之刷新 |
| 脚本单测 | `python3 -m unittest discover -s scripts/tests` | 1263 项中仅 `test_ci_toolchain_image` 1 项失败，未改动的 main 上同样失败；审计计数断言按新语料更新 |
| 文档与格式 | `check_docs.py`、`cargo fmt --check` | 通过 |
| 双平台 CI | GitHub Actions | 待跑 |

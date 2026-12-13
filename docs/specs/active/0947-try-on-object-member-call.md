# SPEC-0947：object 成员调用与后缀 `?` 同处一个函数的 Refine 支持

> **性质**：实现合同与验收账本 · **状态**：in-progress · **读取时机**：维护 Refine 临时值登记或 `?` 失败边保守门时 · **唯一真源**：本实现切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4（Unit → typed SSA Refine） |
| 语言规范 | [Guide Result 与后缀 `?`](../../guide/09-nullability-errors.md#resultt-e-与-postfix-)、[Guide 标准库](../../guide/13-program-runtime-standard-library.md) |
| 前置 Spec | [SPEC-0909](0909-propagation-pending-call-loans-and-views.md)、[SPEC-0926](../../archive/specs/0926-file-io.md) |
| 语言语义变更 | 否 |

## 问题与根因

`kovenc check` 接受、`kovenc build` 报 `frontend lowering failed with UnsupportedNode`：

```koven
fun show(): Result<Unit, IoError> { val t = File.readText(path, 64)?; println(t); return Ok(done()) }
```

拒绝点是 `refine/build/result_propagation.rs` 失败边前的保守门：`temporaries` 非空即拒绝。
残留项来自 `object` 接收者表达式（如 `File`、用户 `object R`）：Refine 的 `register_temporary`
把这个 MoveOnly、`Temporary` 类别的无状态单例值登记为待清理临时值，但 frontend drop 规划
（`drop_planner.rs` 的 `is_stateless_object_type`）从不为 object 单例发布 drop 或交付，登记项
便一直留在表中。因此任何同时含 object 成员调用与 `?` 的函数都被拒绝；与标准源 callee、
`IoError` 载荷或调用是否直接作 `?` 操作数无关（`val x = R.read(1); x?`、调用 object 后再对
普通函数用 `?` 同样失败）。原有绕行写法把 object 调用挪到另一个函数，所以能运行。

## 范围

- Refine 临时值登记与 frontend drop 规划对齐：无状态 `object` 单例（无类型实参、无字段）不再
  登记为待清理临时值。该值没有资源，原本也不会被 drop 或交付。
- 由此 `File.readText(...)?`、`File.writeText(...)?` 等 `koven.io` 的 `Result<_, IoError>` object
  成员调用可直接作 `?` 操作数；成功边继续，失败边把原 `IoError` 交还调用方。
- 验收走普通 Unit → Refine 路由，不经 Compatibility 路径。

不涉及：`stdin.readLine`（[SPEC-0942](https://github.com/Halckon/Koven/pull/839) 尚未合入主干，
合入后由同一登记规则覆盖，届时补验收）；有字段的 object；Guide 或语言语义变更；`?` 保守门本身
的其他条件（循环、插值、Result 源借用）。实现中发现 `when` 分支内
`"..." + f(result.error, x) + " " + result.error.operation` 在主干上同样报 `UnsupportedNode`，
与本缺口无关，不在本切片内。

## 验收

| 验收项 | 定向命令（默认配置） | 本地结果 |
|---|---|---|
| object 调用直接 `?`、先存局部再 `?`、object 调用后对普通函数 `?`：普通 Refine 路由、SSA 校验、LLVM | `cargo test -p lang-codegen --lib object_member_call_and_propagation` | macOS 实现前红（`UnsupportedNode`，span 为 `Gate.read(1)?`），实现后 1/1 |
| `File.readText(...)?` / `File.writeText(...)?` 成功与两类错误路径，单文件与无包项目入口 | `cargo test -p lang-cli --test native_cli try_on_file_calls_propagates_io_errors_in_both_entries` | macOS 实现前红，实现后 1/1 |
| 同一程序 `package app` 项目 `app.main` 入口 | `cargo test -p lang-cli --test native_cli try_on_file_calls_propagates_io_errors_in_a_packaged_project` | macOS 实现前红，实现后 1/1 |
| codegen 全量 lib 测试 | `cargo test -p lang-codegen --lib` | macOS 4136 通过、0 失败、79 忽略 |
| native CLI 全量 | `cargo test -p lang-cli --test native_cli` | macOS 421/422；`while_flow::map_with_value_ends_pending_loans_when_an_argument_exits` 在并行负载下超 10 秒被杀，单独重跑 1/1 通过 |
| conformance | `python3 scripts/conformance_gate.py` | 首次 regression=0、internal_error=1（`u01_enum_case_borrow_arg` 单文件模式负载下超时，单独运行正常）；复跑 exit 0：181/182、regression=0、internal_error=0、known_unimplemented=1 |
| 主干合并候选的双平台 CI | GitHub Actions | 待跑 |
| 已知限制页同步 | 合入含 SPEC-0944 的 main 后删除 `try-on-library-call` 条目；`scripts/check_known_limitations.py` | 原限制源码经本分支 `kovenc run` 输出 `err` 并退出 0；其余 3 条照常复现 |

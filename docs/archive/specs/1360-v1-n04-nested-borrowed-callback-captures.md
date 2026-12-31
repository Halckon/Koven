# SPEC-1360：同步回调内的同步回调借用外层绑定与共享捕获

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对嵌套 lambda 直接作 Borrow 实参时内层可以捕获什么时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `6b71f2fe2`（`feature/v1-batch23-closures`） |
| 所属 Phase | 3、4 |
| 路线图 | [N04、S3](../../roadmap/by-stage.md) |
| 规范 | [Guide 07](../../guide/07-calls-lambdas-closures.md)（保持 `v0.99`，不升级版本）、[ADR-0034](../../adr/accepted/0034-refine-closures-and-callable-views.md) |

## 目标与边界

`rows.map { row -> rows.fold(0) { acc, cell -> acc + row + cell } }` 这类两层回调在 Guide 07 下合法，此前原生编译只接受“内层恰好捕获外层唯一形参”一种形状，其余报 `UnsupportedNode`。本片在内外两层都是**直接交给 Borrow 形参的普通 lambda** 时放行：

- 内层不捕获任何值；
- 内层捕获外层自己声明的形参、局部值或循环绑定；
- 内层捕获外层已经共享捕获的同一个值（含 `this`，见 SPEC-1361）。

内层环境保存的是外层所持 loan 的再借用，不取得更外层 owner，也不保存外层环境本身；析构仍由原 owner 负责。

### 改动清单

- `ssa/unit_lower/closure/layout/nested_formal.rs`：`Arguments::admits` 由单一形参改为逐个检查捕获；只接受共享借用，并排除函数值、范围描述符、类型参数、可空值与 `Unit`/`Nothing`/`Any`。
- 构造端、verifier 与 LLVM 均未改动。
- `ssa/guarded_capture_unit_retirement_tests/nested_formal.rs`：原“内层捕获外层的其他绑定须拒绝”改为正例，并继续钉住原意——该捕获必须转借自外层环境，不得用同类型的回调形参代替。

### 显式边界（未纳入本片）

- 三层及以上嵌套、绑定到名字后再传递的内层闭包、`move` 闭包。
- 外层回调写入捕获的 `var`（私有 worker 路线）时的内层回调。
- 内层捕获函数值、`View`、类型参数类型的值或可空值；可空值可能带有外层的非空证明，内层目前无法重建。

## 验收

- `child_callback_reborrows_the_parent_capture`：内层零捕获、只借外层捕获、同时借形参与捕获。
- `child_callback_borrows_parameters_locals_and_outer_containers`：`map`/`fold`/`forEach` 两层组合，借用列表、标量与外层局部。
- `child_callback_does_not_take_over_owner_cleanup`：两层共享的 MoveOnly 值与外层每轮局部各析构一次，次序逐字节固定。
- `deeper_nesting_and_proof_carrying_captures_stay_rejected`：三层嵌套、函数值形参与已收窄可空值仍报 `UnsupportedNode`
  （后由 [SPEC-1569](1569-v1-adjacent-gaps.md) 支持，测试改名为 `deeper_nesting_and_proof_carrying_captures`）。

## 本地实测

macOS arm64，LLVM 21.1.8。三个正例在基点二进制上均报 `UnsupportedNode`。

| 验收项 | 命令与过滤器 | 实测结果 |
|---|---|---|
| 原生双入口 | `cargo test --locked --offline -p lang-cli --test native_cli -- --test-threads 4 nested_borrowed_callbacks` | `4 passed; 0 failed` |
| 相关原生回归 | 同一目标，过滤 `callback closure lambda function_reference collection_algorithms sequential`（四片合并后一次运行） | 连同四片新测试共 `116 passed; 0 failed; 932 filtered out` |
| 相关 SSA 单测 | `cargo test --locked --offline -p lang-codegen --lib -- --test-threads 4 closure capture callable callback lambda known_function nested_formal unit_plan_tests when_join`（四片合并后一次运行） | `509 passed; 0 failed; 8 ignored`（ignored 均为仓库标注的 CI-only 用例，未运行） |
| 静态检查 | `cargo clippy --locked --offline -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings`（四片合并后一次运行） | 退出码 0，无警告 |

## 未运行项

- 全仓 `cargo test`、远端 CI（含 Linux 宿主）、ASan/LSan 与 `/usr/bin/leaks` 检查均未运行。
- 四片在同一工作树中一起验证后分别提交；没有对每个中间提交单独构建或测试。

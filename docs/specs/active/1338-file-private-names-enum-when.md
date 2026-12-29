# SPEC-1338：同包不同文件的同名 `private` 与泛型 enum 值形式 case

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：实现或核对本项规则时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-GUIDE-1338` |
| 所属 Phase | Phase 1–5 |
| 语言规范 | 现行 [Guide v0.104](../../guide/README.md)，[Guide 02](../../guide/02-names-files-packages.md)、[Guide 06](../../guide/06-blocks-control-flow.md) |
| 批准依据 | 2026-12-25 用户裁定：两项均允许；2026-12-28 用户同意启用为 Guide v0.104 |
| 前置 Spec | [SPEC-1335](1335-e5-third-layered-review.md) |
| 前置 ADR | 无 |
| 关联 ADR | 无 |
| 阻塞项 | 无 |
| 影响范围 | frontend 名称解析与类型检查、codegen 符号命名 |
| 语言语义变更 | 是，用户已批准；启用为 Guide v0.104，只接受原先被拒绝的程序 |

## 1. Goal

同一 package 的不同文件可以各有同名的顶层 `private` 声明；泛型 enum 的 `when` 可以直接写 `G.N ->`。

## 2. 其他语言

- Kotlin 允许不同文件的同名 `private` 顶层函数与属性；Swift 实测连同名 `private` 类型也允许。
- Go 没有文件级私有，同包重名实测报错。Rust 的模块按文件划分，天然不冲突。

## 3. 非目标

- `private` 与同包可见的 `public`/`internal` 同名仍是冲突，不引入文件级遮蔽。
- 载荷不可判等时 `G.N ->` 维持 L0107，与非泛型 enum 一致，可改写为 `is G.N ->`；是否放开待用户裁定。
- 不改变普通表达式中 `G.N` 的类型推断；只有 `when` 主体提供类型实参。

## 4. 边界

- 只在至少一个文件能同时看见两个声明时才算冲突。类型、函数、值、`object` 适用同一规则。
- 每个 `private` 声明有独立身份：调用、构造、析构、LLVM 符号、LSP 定位与重命名都不得混用另一文件的同名声明。
- `when` 值条件的类型实参取自主体类型；case 不属于主体 enum 时沿用既有诊断。

## 5. 验收标准

- [x] 两个文件的同名 `private` 函数、类、value class、enum、`object`、常量各自使用自己的声明，输出与析构正确
- [x] `private` 与可见同名声明仍报既有冲突；第三个文件引用它们仍报不可见
- [x] 诊断能区分两个同名同包类型；文件输入顺序不影响结果
- [x] 泛型 enum（含嵌套、可空、MoveOnly 载荷）以 `G.N ->` 分支，穷尽性与 `is G.N ->` 相同


## 6. 验证记录

| 验收项 / 命令 | 结果 | 未运行原因 |
|---|---|---|
| `cargo test -p lang-frontend --tests`（含同包跨文件 `private` 名称与泛型 enum `when` 值形式 case 测试） | 全部集成测试目标通过，0 失败 | 全量由 PR 的 CI 覆盖 |
| `cargo test -p lang-lsp -- file_private_names missing_names`（含 `d00d89001` 隐藏枚举不拼出同名 case 回归） | 5 通过，0 失败 | 全量由 PR 的 CI 覆盖 |
| `cargo test -p lang-cli --test check_cli`、`cargo clippy -p lang-frontend -p lang-codegen -p lang-lsp -p lang-cli --all-targets -- -D warnings` | 20 通过，0 失败；clippy 0 警告通过 | 全量由 PR 的 CI 覆盖 |

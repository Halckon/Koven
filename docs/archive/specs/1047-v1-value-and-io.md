# SPEC-1047：v1 可空标量相等、文件写入与进程入口

> **性质**：实施合同与验收账本 · **状态**：done · **读取时机**：维护可空标量上界、文件错误分类和命令行进程入口时 · **唯一真源**：本次交付范围与证据

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `main@c073a06954da56174d26c2ce40f44c3f9e2bc463` |
| 所属 Phase | 2、4、5、6 |
| 路线图 | [L1、L6、L21](../../roadmap/by-stage.md) |
| 规范 | [Guide 03 值语义能力](../../guide/03-types-generics.md#值语义能力)、[Guide 13 程序与标准库](../../guide/13-program-runtime-standard-library.md) |

## 范围

- L1 让泛型 `Equatable` 上界与已有可空标量相等能力对齐。区分空值与零值，保留原来的
  `Hashable`、`Comparable` 和 Map 键检查。按 Guide 03 拒绝具名对象与视图之间不具备值语义的比较。
- L6 保留底层写入失败原因，按文件与标准流各自的合同生成 `IoError`。清理文件时保留先前的写入失败。
- L21 复用现有浮点插值格式输出 `Result<Unit, Float>` 和 `Result<Unit, Double>` 的错误，
  保持正常返回、错误前缀、退出状态与载体清理。命令行运行时复用项目入口的临时目录冲突处理，
  避免进程号复用使调用失败。

沿用现行 Guide v0.98 与已有 ABI。未启用的标准库成员、通用 lowering 和管线迁移不在本片范围。

## 验收

| 验收项 | 定向证据 | 结果 |
|---|---|---|
| 泛型上界、空值与有效载荷 | `multifile_type_capability_graph` 两项、`native_cli` 等值及相邻九项 | macOS 通过 |
| 文件写入与标准流分类 | 真实 LLVM helper 注入 write/close 故障，`io_file`、`io_stdout`、`io_stderr` 十二项 | macOS 通过 |
| 浮点错误与正常出口 | IR 仅 Err 格式化，标量表与额外 argv 双布局运行 | macOS 通过 |
| 单文件运行目录 | `run_directory` 检查冲突重试和耗尽，`project_command` 检查权限和回收 | macOS 通过 |

## 定向复核

基点的可空标量实例不满足泛型上界，具名对象和视图的分支等值选择却可通过检查。
在 `when` 中沿用相等能力判定，保留 null 和分组 null 的判空。复核时新增的
`when_selectors_must_be_comparable_but_can_still_test_for_null` 在修复前未得到 L0107，
修复后与同目标的对象、视图和标量测试共 3 项通过，CLI 等值组 3 项通过。

macOS arm64 使用 `cargo test --locked --offline -j 3` 按下列目标与过滤器验证。

- `lang-codegen --lib` 的 `llvm::runtime::file::`、`llvm::runtime::stdout_write::` 及
  `process_result_float_reuses_interpolation_formatter_only_on_err` 通过。文件写入区分 ENOENT、
  ENOTDIR 和一般错误，覆盖写入错误、无进展与关闭失败。写入先失败时保留首个错误且只关闭一次。
- `lang-cli --test native_cli` 的 `io_file::`、`io_stdout::` 和 `io_stderr::` 共 12 项通过。
- `lang-cli --bin kovenc --test native_cli` 的 `run_directory::`、`process_result_scalar_`、
  `process_result_unit_success_and_owned_error_preserve_streams`、`float_display::` 及
  `native_command`、`project_command` 的运行目录清理对照共 10 项通过。
  单文件与项目都验证退出值和输出流，单文件新目录与项目入口共用有界重试和权限设置。

只覆盖上述组合。未在本机运行 Linux、完整工作区测试或发布。

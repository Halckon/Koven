# 项目工具与编译器的交付边界

> **性质**：当前实现事实 · **状态**：current · **读取时机**：检查项目工具入口和归档身份时 · **唯一真源**：项目驱动、预览验包器与各自的测试

## `koven` 本地项目入口

[项目工具](../../crates/lang-cli/src/koven.rs)与 `kovenc` 同属 `lang-cli`。构建整个包会生成两个文件，
原来的 `cargo run -p lang-cli` 默认运行 `kovenc`。在两个受支持的 Unix 宿主上，`koven` 通过
`exec` 将原始参数、标准流和进程交给同目录的 `kovenc`，不搜索 PATH。启动失败或发现自身
被误装为编译器时退出 2。帮助、项目选取、源码图、编译与诊断继续由同一份编译器实现提供。
此入口没有新增远程包命令，现行 Preview 仍只安装 `kovenc`。

[进程用例](../../crates/lang-cli/tests/koven_cli.rs)复用本地工作区。即使 PATH 中存在可用的
编译器，缺少同目录编译器也必须报错。项目工具与编译器的原始输出和退出状态按相同输入核对。

## 双工具归档的离线检查

[验包器](../../scripts/check_preview_install.py)的 `verify_dual_tool_candidate` 只检查
`koven.preview.v2` 候选，不解包、执行、安装或激活。两个格式共用路径、文件清单、内容与权限校验。

- v1 只声明 `bin/kovenc`，使用 `binary_sha256`，拒绝双工具字段。
- v2 要求 `bin/koven` 与 `bin/kovenc` 都能执行。清单的 `binaries` 以这两个路径为键，
  每项记录 `source_commit`、`target` 和 `sha256`。两项的源码与目标一致，内容摘要不同。
- v2 还需与 `provenance/build.json` 核对身份，要求同一条 release 构建命令选中两个目标。
  [协议测试](../../scripts/tests/test_preview_install.py)验证缺件、内容损坏、相同二进制与版本错配。

该检查证明输入归档和清单内部一致。实际产物来源、宿主依赖以及双宿主安装验收仍需独立证据。
现有[安装和版本管理](../development/preview-candidate.md)只接受 v1。

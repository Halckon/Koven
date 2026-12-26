# SPEC-1422：按锁准备 Git 源码与只读项目图

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：核对本项范围和验收时 · **唯一真源**：本项交付与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P6-1422` |
| 所属 Phase | Phase 6 |
| 语言规范 | [Guide v0.100](../../guide/README.md)，无语言语义变化 |
| 批准依据 | 2026-12-26 用户确认在 #994 合并后推进 K02 缺失证据、P05 与 Registry，基点 `fd1f24972` |
| 前置 Spec | [SPEC-1419](../../archive/specs/1419-pinned-git-snapshot.md) |
| 关联 ADR | [ADR-0051](../../adr/accepted/0051-locked-source-projects.md) |

## 目标与边界

接入显式解析、定向更新、按锁预取和构建。项目与工作区选择复用同一图。Git 取固定提交或显式解析分支和标签。保留 path 项目和编译器进程合同。

## 验收

- [x] report → textkit → codec 的依赖层、可见性和执行结果一致。缺锁、换选择器、缺缓存、改内容或删除传递边时拒绝错误图。冷缓存按锁补齐，热缓存断网可用，读入口无副作用。
- [ ] 合并候选的适用 CI 和独立门禁核对。

## 本地验证

- [项目工具进程测试](../../../crates/lang-cli/tests/package_driver_cli.rs)覆盖按锁冷启动、移走提供方后原生离线运行、工作区选根、可见性、两源同名分支和两个构建根。伪造仍自洽但缺边的锁、改选择器和缺缓存均被拒绝。
- 定向更新先复现菱形两条边提交冲突。改为按旧图寻找受影响的使用者，按新快照跟踪传递依赖。双向更新、换边和稳定标签不解锁上游均已通过。缺失 path 的项目与工作区保留编译器原始错误和退出码。
- [Git 读取测试](../../../crates/lang-cli/tests/package_git.rs) 17 项通过。覆盖完整提交、普通与带注释标签、大小写、SHA-256 仓库、按锁复用与篡改。HTTPS 请求使用本地代理和真实 Git 对象传输，未联调公网、关联工作树或 reftable。
- `cargo test --locked --offline -p lang-cli` 定向运行项目加载单测 31 项、check_cli 18 项、koven_cli 4 项、project_cli 153 项、source_set_cli 6 项、test_cli 15 项及 workspace_cli 4 项，全部通过。解析器 package_resolve 原 14 项通过。增加同名换路径、同提交换选择器的反例后，定向复跑两项锁检查均通过，Registry 兼容版本约束仍可使用原锁。

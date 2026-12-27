# SPEC-1443：K02 多文件同名来源与整单元边界

> **性质**：实施合同 · **状态**：done · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P3-1443` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 2026-12-27 用户要求持续并行推进 V2 接管计划，基点 `6669b4dde` |
| 前置 Spec | [SPEC-1417](../../archive/specs/1417-k02-independent-equivalence.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

同一项目内以同名且区间相同的声明检验跨文件实参来源、拒绝后的事实和修正后的诊断恢复。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 交换文件顺序及拒绝文件，校验同轮声明身份、跨文件形参标签及单元范围。CLI 与 LSP 对照同一输入并区分实际支持边界。
- [x] [#1000 验收](https://github.com/Halckon/Koven/actions/runs/52119172824) `36b8207cb` 的两端定向测试、Clippy、Linux Preview、F5 与 Kernel 通过。macOS Preview 未取得执行机，消费跳过，汇总未通过。用户明确豁免该项后合入 `45004efc1`，不作双宿主发行证据。

## 定向验证

两端共用[项目模板](../../../scripts/loan_kernel/phase2_replay/tests/k02_cases/project/Transfer.ko.in)。
包 a 与 b 的 Transfer.ko 各自声明 take 并调用对方的 take。函数名、文件名与区间相同，
将第二个实参从 y 换成 x 可在任意一侧制造重复移出。

- [多文件离线回放](../../../scripts/loan_kernel/phase2_replay/tests/k02_cases/multifile.rs)按两种加载顺序，
  各检查通过、仅 a 错、仅 b 错和两边都错。有效单元有四次整值交付和两次形参析构。
  任意文件拒绝时保留四条实参合同，整单元不获执行能力。同坐标替换来源、换序和混入另一轮分析均被检出。
- [项目进程对照](../../../scripts/check_ownership_k02_entries.py)以真实 source-set 初始化 LSP，
  在一次会话内依次引入和修正两份错误。四轮启用 K02 影子的 CLI 项目检查与 LSP 的错误数同为
  1、2、1、0，首次移动在调用文件，形参标签在另一文件。另验证误指向同区间的本文件会失败。
  该对照使用静态项目图和内存编辑，不验证工作区重新发现或生产切换。

在 phase2_replay 运行 `cargo test --locked --test k02_eligibility`，共 20 项通过，对应 Clippy 与格式检查通过。
入口与影子解析的定向单测 11 项通过，`python3 -B scripts/check_ownership_k02_entries.py` 的单文件和项目对照通过。

独立复核后，将回复次序纳入 LSP 发布边界，防止旧错误在清空之后迟到。新增反例先失败，
修复后入口脚本单测 8 项、真实项目及单文件拒绝样本通过。多文件回放在 32 个调用点逐一核对
实际类型、对端形参、选定实参与所有权合同。用同文件的同名类型替换会失败。
复验仅运行 `k02_eligibility multifile` 1 项和对应 Clippy。

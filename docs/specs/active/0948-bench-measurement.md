# SPEC-0948：隔离 Linux 运行峰值采样并定位计时噪声

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：核查用户程序性能读数时 · **唯一真源**：本轮采样修复与验收范围

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 6（开发工具） |
| 基点 | 主干 `5034c770e2608dfb5cdaea9f186006a81da8ed3f` |
| 批准依据 | 用户要求从最新主干继续推进性能基线 |
| 前置 Spec | [SPEC-0929](../../archive/specs/0929-program-performance-baseline.md) |
| 语言语义变更 | 无 |

## 目标和边界

让 Linux 运行峰值能区分小于 Python 采样器的负载，定位双宿主报告的噪声来源。保持 check/build、输出校验、超时、预热和调查线，保留既有证据。暂不启用定时任务或阻断式门禁。

## 验收

1. Linux 对照不同已知内存负载，验证采样器自身的内存不会淹没差异。核对失败、超时、标准流与退出状态。
2. 旧 Linux 回执保留数值并明确运行 RSS 的判读限制。新读数注明采样方式，避免跨方法比较。
3. 从原始回执复算噪声原因、正式轮次与极值，保留既有时间判读。验证双宿主工具测试与文档门禁。

## 实测记录

- Linux/amd64 固定工具链镜像（本机 arm64 仿真）中额外持有 64 MiB 的 Python 父进程直接启动两个触页负载，4 MiB 与 16 MiB 的峰值分别为 98240、98272 KiB。改用独立小进程 fork 并 wait4 后，4 MiB 负载读数低于 12 MiB，两者相差超过 8 MiB。退出码、信号、标准流、超时清理均有回归。启动器通过 `cc -Wall -Wextra -Werror -std=c11`。
- 在 macOS arm64 和上述镜像运行 `python3 -m unittest discover -s scripts/tests -p 'test_bench*.py'`，Linux 27 项通过，macOS 25 项通过、2 项 Linux 专用测试跳过。macOS 以 SPEC-0929 的本地 release 编译器 `2e2f02196` 单侧执行 varint_loop，预热一次、正式一次、热跑两次，输出全部符合预期。
- 复算 SPEC-0929 的 8 份原始回执，416 项统计值未变。旧 Linux 的 26 项运行 RSS 改为不可判读，其他状态保持一致。逐条核对 412 条计时极值的轮次、热跑位置和 CPU。macOS conformance A/B 的 query_pipeline 在 base 第 9 轮 check 墙时约 446 ms，CPU 为 57.918 ms。保留完整样本和噪声线，不据此推断耗时变化方向。

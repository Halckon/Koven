# SPEC-0949：性能采样证据转存与离线核验

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：手动采样后转存或复核证据时 · **唯一真源**：本次证据保留工具的范围和验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | 6（开发工具） |
| 基点 | 主干 `5034c770e2608dfb5cdaea9f186006a81da8ed3f` |
| 批准依据 | 用户要求在主仓继续推进[性能基线](../../proposals/performance-baseline.md) |
| 前置 Spec | [SPEC-0929](../../archive/specs/0929-program-performance-baseline.md) |
| 语言语义变更 | 无 |

## 目标

实测 artifact 约三天过期。把人工核验步骤做成可重复使用的命令，允许在到期前保存一次成功手动作业的原始 ZIP 与身份索引。离线复核从外部固定的摘要和采样器版本出发，不执行包内程序。失败保留原目标，禁止覆盖。仅支持当前两个宿主和两组语料，不增加自动触发、外部存储或性能门禁。

## 验收

1. 限定仓库、工作流、成功 attempt、作业、固定采样器 SHA 和 artifact，核对文件长度和摘要。拒绝错误来源、过期包和覆盖。
2. 比对身份、语料、原始样本、字节输出与摘要统计。保留历史报告及其判读，不根据今天的阈值改写历史。
3. 在 Linux 与 macOS 测试，离线复核首轮八份回执与修复后 Linux 回执，并执行一次真实转存和离线复核。

## 验收记录

- [运行命令](../../../bench/README.md#到期前转存和离线核验)采用固定仓库与工作流，复用已有 Actions 查询、身份验证和目录独占发布逻辑。先在目标的同级临时目录核验再发布，输出原始 ZIP 与索引。离线核验需要从独立受审来源获得 ZIP SHA-256、采样器 SHA 和相同版本的语料。
- 对[Linux runtime A/A 作业](https://github.com/Halckon/Koven/actions/runs/49084993433/job/150988275923)的第 1 次 attempt 实际执行 capture。首次 ZIP 下载失败后未产生目标，重试成功。采样器为 `721eae7e140a1ff5da9c87fd032959d298012120`，两个编译器均来自本页基点。artifact 16663514694 的 12910 字节与维护者主检出目录 `.local-artifacts/perf-evidence/SPEC-0948/` 的原包逐字节一致，SHA-256 为 `b332c72be3651f6b1c8a9426ce36caf4f1eeefe4879b4661189368eef588e667`。
- 从[Linux](../../../bench/baselines/linux-x86_64.json)与 [macOS](../../../bench/baselines/macos-arm64.json)两份基线读取各四个摘要与采样器版本，复核主检出目录 `.local-artifacts/perf-evidence/SPEC-0929/` 的原包。八份合计 1144 个构建循环，另加上述 66 个循环，全部通过。核验范围含程序源码和预期输出身份、轮转、命令退出与标准流、两侧统计值及差值。报告文案与判读规则不做跨版本等价断言。
- macOS arm64、固定工具链 Linux/amd64 容器（本机 arm64 仿真）各运行 `python3 -m unittest discover -s scripts/tests -p 'test_bench*.py'`，各 30 项通过。断网容器另对实际下载包运行 verify 通过。独立复核发现按回执自身推导起始顺序会接受整体重排，现按工作流检查预热轮；复审核实重排、时间戳不一致、12 轮及 21 次热跑均被拒绝。

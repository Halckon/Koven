# SPEC-0809：在 Conformance 主干核验预期 Abort 输出

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：复核普通运行和离线证据中的预期 Abort · **唯一真源**：本片的输出核验范围及验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 6 |
| 基点 | `736d80353503ffa6a0e1d02b987bc7ebd10d7d10` |
| 路线图 | [V2](../../roadmap/by-stage.md#p5-验收与发布) |
| 前置 Spec | [SPEC-0355](../../archive/specs/0355-abort-output.md)、[SPEC-0567](0567-v1-release-evidence.md) |

## 合同

普通 Conformance 运行与 `--verify-evidence` 共用比较器。预期 Abort 的 stderr 由逐字节匹配的消息和一条有效位置组成，
其路径对应本次单文件或项目布局。项目坐标扣除为源码添加的包头，行和 Unicode 标量列须落在原始源码字符范围。
调用比较辅助函数时若省略原始字节，仍校验布局路径、正整数行列和已知的包头偏移。

## 验收

- 同一份小语料分别通过普通 Conformance 运行和离线证据入口。分别追加第三行、去掉坐标、借用另一布局路径、指向项目包头、
  使用越界行和使用越界 Unicode 列。旧基点 12 次均误以退出 0 接受。迁移后各退出 1，原样对照仍退出 0。
- 直接读取 [PR #512 run 46348861809 attempt 1](https://github.com/Halckon/Koven/actions/runs/46348861809/attempts/1) 的两端原始 ZIP，
  从候选 Git blob 取得三项 Abort 的源文与 oracle。两宿主各六条原始观测均保留 `pass_abort`。其余历史项沿用既有证据。
- 主干定向 Python 3 项通过。旧测试桩原先为两种布局硬编码同一个文件名，已改为分别产生实际布局路径。
  含上述错误位置或多余 stderr 的旧回执会在离线复核时被拒绝。完整 Conformance 仍以当前同一候选的双宿主 CI 为准。

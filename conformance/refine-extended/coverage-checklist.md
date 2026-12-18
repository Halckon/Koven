# E3 Refine 扩展语料核销清单

> **性质**：非规范回归索引 · **状态**：in-progress · **读取时机**：核销普通 Unit → Refine 扩展回归时 · **唯一真源**：本页的待核销扩展用例

对账基线：main `dd519fc3`（#917，Guide v0.96）。按语义能力分家族，容器或入口只作标签。与 [E2 清单](../ownership-contracts/coverage-checklist.md) 共用源码，但前端接受、Refine/SSA 和原生通过分别记账。这里不改变 Guide 或 v1.0 门槛。

## 最新本地合流证据

`7f11d831a332321e1bb8737217fb989ce448e74b`（tree `ce148c0bdbcf8eebe3dea4ba2c26c02c2d476634`，
基于 `d01aad7a`）一次定向 4/4：N03 词法递归借用、M09 内层 while/break、CB-02 命中与未命中、
LP-01 实际边两根清理，均为单文件及 Project 原生入口。更早独立 E2 `49f71050` 的 22/22 与独立 E3
`60cef3ff` 证据保留，未在合流上重跑。这是本地候选；未推送、未开 PR、未跑远端 CI，且无 Guide、
oracle 或路线图变更。各条的编号或现行语义基线不等于本批正式验收与归档。

同步 #917 后的实现头 `a7cf79a3c251c514e25142f496a663d232fa7b80` 在 `dd519fc3` 实测
交界用例 3/3：Map 真实槽位直接借用、泛型 receiver 的单文件/Project、owned 形参的
索引越界/仍存活/错误来源保护。未重跑旧 4 项，不修改上游 N09 或 q17；此文档不算新的实现验证。

| ID / 优先级 | 当前证据 | 下一条核销条件 |
|---|---|---|
| N03/z37 · P0 | 固定探针仍列 [known_unimplemented](../known_unimplemented.json)；历史本地 `321e85ee` 已原样双入口通过；本批不包含。 | 由 [#919](https://github.com/Halckon/Koven/pull/919) 单独处理 Copyable nullable 字段与 oracle，不与递归字段借用混核销。 |
| N03 · 递归字段借用 · P0 | [SPEC-0764](../../docs/archive/specs/0764-recursive-class-refine-storage.md) 是自递归字段布局基线，不证明借用；本地 `7f11d831` 原样双入口通过，核对判空读取、提前退出及退出析构顺序。 | 仅具名 Shared 形参 + 直接不可变可空自递归字段的词法借用；正式交付 Spec 出处待确认。[v1 N03](../../docs/roadmap/v1.json) 仍为 partial，不晋级 oracle。 |
| Fold / LP-01 / MP-01 / Q3.2 | [#915](https://github.com/Halckon/Koven/pull/915) 已合入主干 `37750742`；`e747db69` 的改动含 Fold 双调用点回归。 | 不重复验证已合入范围；Fold 使用真实标准库，LP 分文件证据不代表任意同 Unit，MP-01 保留等值键、删除及 Elvis 副作用断言，Q3.2 保留 val/var move 捕获写入负例。 |
| CF-01 / CB-01 / CB-02 · P1 | [SPEC-0288](../../docs/archive/specs/0288-map-native-execution.md) §2.8 是现行同步非逃逸 withValue 回调合同。CB-02 本地 `7f11d831` 双入口覆盖两个不同 Shared 捕获根、命中/未命中、反转选臂、continue/break 与循环后读取。 | 只核销直接 inline 两臂、同步无逃逸；预先绑定、存储、返回、跨层回调与更复杂组合不在本批。具体两臂组合的正式 Spec 出处待确认。 |
| CB-03 · P1 | 零捕获一跳与捕获环境分开；`dd519fc3` 上的本地诊断 `3f5db0e7` 已观察到真实插值 SSA，旧 effect gate 仍拒绝。候选 `25ae188b` 含 CB-03 三项定向通过，实际回调在单文件原生独自输出 `-37`，同批编译器对字节一致源码的真实 Project 构建与运行也通过，stderr 为空。 | [SPEC-1043 草案](../../docs/specs/drafts/v0.96/1043-scoped-owned-int-snapshot-relay.md) 未批准；先裁决 ADR-0034 直达例外，再核同 carrier 交接、原生 stdout 与精确清理。其他 E2/E3 项、存储、返回、逃逸及更多布局不随本片启用。 |
| C4 · P1 | [#918](https://github.com/Halckon/Koven/pull/918) 已合入 `d01aad7a`，范围为已证明的 Result 活动字段投影。 | 不重复验证已合范围；不代表严格 Linux fd 签收。 |
| C9 · P1 | [#918](https://github.com/Halckon/Koven/pull/918) 已合入，含具体 Result Copyable enum 字段和 UDP 借入结果标量字段路径。 | 不扩大到所有字段/容器投影；不与 C4 或 Linux fd 合并签收。 |
| BR-01 / BR-02 / BR-03 / BR-04 · P1 | 递归堆根共享拓宽与 Box 活动载荷已有本地路由证据；索引和 Map 借用返回依赖 E2。E3 BR-01 不等同 E2-BR-01。 | 复用链表/树、Box、错根负例及 E2 同份源码，不重复跑。 |
| SC-01 / ABI-01 / FX-01 · P2 | 扩展覆盖未核销：通用数值、跨文件实例、失败边。 | 分别核对混合宽度、实际目标身份、失败前清理与正常后缀不执行。 |
| SPEC-0333 · 已归档 | [正式 Spec](../../docs/archive/specs/0333-static-map-callers.md) 已归档；[#910](https://github.com/Halckon/Koven/pull/910) 的 12 个原源 × 双入口及 4 个 P24 邻控有 28/28 原生证据。 | 不重复分派或重跑，不代替 MP-01、BR-04 或 C9。 |

NET1 的 Linux fd 验收另见 [SPEC-0971](../../docs/archive/specs/0971-net1-tcp-stream.md)：26 份去重探针 × 双入口的严格 Linux 跟踪未运行。macOS 行为检查、sanitizer 或软件包不能替代逐世代 fd 证据。

每项记负责人、原始源码/选择器、候选 SHA、入口、路由、SSA 和原样行为，按证据分层核销。复用同合同证据，只有相关源码、实际入口或最终合流变化才补定向验证。未运行、失败或取消不能记通过。

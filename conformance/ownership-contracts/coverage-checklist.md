# E2 所有权契约核销清单

> **性质**：非规范回归索引 · **状态**：in-progress · **读取时机**：核销 Unit 所有权回归时 · **唯一真源**：本页的待核销所有权契约

对账基线：main `dd519fc3`（#917，Guide v0.96）。语义依据为 [Guide 10](../../docs/guide/10-ownership-borrowing-drop.md)。[E3 清单](../refine-extended/coverage-checklist.md) 复用同一份源码，另记 Refine 路由与原生行为。这里不替代 [v1 Roadmap](../../docs/roadmap/v1.json) 或 [退役登记](../../docs/architecture/unit-retirement-blockers.md)。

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
| E2-BR-01 / P0 | 默认索引借用返回接通本地拥有根、own 与 Shared 形参；本地 `49f71050` 已验证索引 12/12。不含 receiver / q17。 | 未开 PR；错根 L0162、无见证 L0164、越界 abort 仍受门禁；此有界片的正式交付 Spec 出处待确认。 |
| N09 / P0 | [#917](https://github.com/Halckon/Koven/pull/917) 已单独合入 `dd519fc3`；主干路线图登记 done，`q17_generic_class` 晋级 run_ok。 | 保留上游 N09 与 oracle；本批不重复实现或验证，不以旧的本地报告签收新合流。 |
| BR-04 / P1 | 本地 `49f71050`：Map Project 5/5、前端直接实参 3/3。[SPEC-0288](../../docs/archive/specs/0288-map-native-execution.md) §2.7 定义真实 Map 槽位；本批仅加有界同步 Shared 转借。 | 保留 L0135/L0163/L0164；不与 SPEC-0333 或 C9 混用。有界组合的 CLI 证据在本地，尚未签收。 |
| M09 / P1 | 复用 [SPEC-0331](../../docs/archive/specs/0331-map-borrowed-iteration.md) 的迭代借用来源；`3f0bd642` 保留实际 `when/continue` 与内层 `while/break`，本批重测后者双入口通过。 | 不核销更一般的控制流或 payload 窄化；内层判空组合的正式交付 Spec 出处待确认。 |
| E2-LP-01 / P1 | 在 main `d01aad7a` 上，本地 `b5dd2963` 定向 5/5：同轮两根（先声明 `peer`、再声明 `item`）及同步 Borrow 回调；单文件和分文件 Project 的原探针、仅改 guard 字面量对照均通过。移后读取两入口仍报 L0131，单根回归不变。未推送、未跑 CI。 | 本地只核销此两根片段。更复杂 CFG、跨代际或更多根与一般回调交接不在本批；[SPEC-0943](../../docs/archive/specs/0943-conditional-resource-observation.md) 仅作同源资源循环对照、不授权通用组合，此片正式交付 Spec 出处待确认；不重做已通过的普通 while/List/Range 退出回归。 |
| E2-CF-01 / P1 | 基本跨分支转移已有双入口证据；复杂合流组合未核销。 | 实际选中 owner，未选分支不误清理，已移动值不得复用。 |
| E2-CB-01 / P1 | 普通同步回调与 L0137 逃逸对照可复用；混合世代不因此完成。 | 核对逐臂真实捕获根和 0/1/多次调用；跨轮组合依赖 E2-LP-01，不开启逃逸。 |
| E2-FX-01 / P1 | 无关类型错误的原子性负例已随 BR-01 准备。 | 核对 L0084 和无可消费成功凭据、无可执行产物；分别覆盖同文件及兄弟文件。 |

LP-01 本地证据口径：候选 `b5dd2963d6b392721febd27be6e246cd66d562a2`，基线
`d01aad7a5ebbe6aef1278d27b5174694cfcc11e6`。5 项定向由前端同次重放证明 1 项、
Refine 跨边／额外动作拒绝 1 项、CLI 正例／移后读取／单根邻接回归 3 项组成。两种 CLI
入口都按完整输出核对四种实际边：

- 保留 × 正常落尾、保留 × `continue`：本轮回调借用先结束，边上仅析构本轮 `item` 一次，再析构 `peer`。
- 转移 × 正常落尾、转移 × `continue`：`item` 仅由 `sink` 析构；边上仅析构本轮 `peer`，不补析构已移动的 `item`。

N09 的重叠实现已由 #917 独立合入；以下历史回归不作为 N09 的验收证据。

已核销边界：#911 / #914 的 R-loop Guide 规则与 SPEC-1022 有界原生 lowering 已合入；范围外的形状不随之开启。

每项记录负责人、原样输入或选择器、候选 SHA、实际入口、正反断言和证据。区分待开发、本地已测、PR 未合、已合入、默认未启用；未运行、失败和跳过不算核销。

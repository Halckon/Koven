# SPEC-1327：随机生成覆盖循环携带的外层所有者与只靠 `return` 退出的循环

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `check_generated_lowering.py` 的循环生成域时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-batch24-integration@3bba23250` |
| 所属 Phase | 6（验证；消费现有 Phase 2–5 产物） |
| 路线图 | [V4](../../roadmap/by-stage.md) |
| 规范 | [Guide 06](../../guide/06-blocks-control-flow.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md)（不变） |

## 目标与边界

[SPEC-1350](1350-v1-v4-generated-general-lowering.md) 的生成器只在循环体内新建所有者。本片增加两个必需能力族：

- `carried`：循环前声明的 `var`（含带 `deinit` 的类）在 `for` 体内被重新赋值，循环结束后继续读取。参考解释器核对每次覆盖时旧值的析构次序。
- `endless`：没有 `break`、唯一出口是 `return` 的 `loop`，循环之后没有可达代码。

生成器版本升为 `generated-lowering-v4`，内容哈希随之更新；裁决规则不变。

### 显式边界

- 循环内先移走外层所有者再重新赋值，以及在 `loop` 内返回一个会被重新赋值的外层变量，目前以 `deferred codegen facts` 拒绝。它们属于 E3 的循环所有权降级，生成器不产生。
- 未接入 CI。

V4 剩余的工作是 E3 完成后把上述两种形态加入生成域并复跑一次。

## 验收

- 两个新能力族各有一条手算预期输出的用例，不依赖解释器自证。
- 每个种子必须有这两族的通过案例，否则命令失败。

## 本地实测

macOS arm64，LLVM 21.1.8，debug `kovenc`。

| 验收项 | 实测结果 |
|---|---|
| `python3 -m unittest scripts.tests.test_generated_lowering` | 22 条通过 |
| 种子 1–8 共 1920 案例 | 1879 通过、41 未实现、0 缺陷；含 `carried` 的 542 例、含 `endless` 的 551 例通过；`carried` 的循环上界与条件随机，部分案例运行时未实际重赋 |
| 灵敏度对照（合入 `v3` 修正前的生成器）：未含 SPEC-1322–1325 修复的旧编译器，240 案例 | 命令失败，报出 41 个缺陷 |

Linux、ASan/LSan 未运行。

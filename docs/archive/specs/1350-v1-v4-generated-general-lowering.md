# SPEC-1350：通用 lowering 的随机组合程序与独立输出核验

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `check_generated_lowering.py` 的生成域、裁决分类、已知缺陷清单或规模参数时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-batch23-fuzz@6b71f2fe2` |
| 所属 Phase | 6（验证；消费现有 Phase 2–5 产物） |
| 路线图 | [V4](../../roadmap/by-stage.md)（M4b 的一个有界切片，不关闭 V4） |
| 规范 | [Guide 08](../../guide/08-class-family-members.md)、[Guide 09](../../guide/09-nullability-errors.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md)（不变） |

## 目标与边界

固定种子生成合法的小 Koven 程序，由不读取编译器产物的参考解释器算出预期 stdout（含析构次序），
再用 `kovenc build` 编译、运行并逐字节比对。

[SPEC-0269](0269-generated-resource-programs.md) 的生成器是封闭的四种程序形态，并经私有 codegen exporter
取证；本片需要自由组合的语句树与公开 CLI 路径，因此新建脚本，只复用其 `Failure`、同因缩减协议和
SPEC-0266 的子进程执行器。原框架未改动。

### 改动清单

- `scripts/generated_lowering.py`：共享 JSON IR、源码渲染器、参考解释器、程序合并与结构化缩减候选。
- `scripts/generated_lowering_cases.py`：SHA-256 计数器随机源、按能力族生成案例、`KNOWN_DEFECTS`。
- `scripts/check_generated_lowering.py`：编译运行、裁决、二分隔离、缩减、`report.json`、重放。
- `scripts/tests/test_generated_lowering.py`：手算 golden 校验解释器；版本锁、能力族覆盖、裁决与命令退出码。

### 生成域

- 可空 Elvis：`Int`、`Long`、`Boolean`、`String`、值类、泛型值类、枚举、普通类、`List<Int>`；右侧为字面量、
  构造、调用或 `return`/`break`/`continue`。
- `Result` 构造、`?` 传播与收窄：23 种成功载荷（标量及其可空形式、`String?`、值类、`Wrap<Int>?`、`Wrap<Pt>`、枚举、
  `Unit`、资源类、`List`、`MutableList`、`Map`、`MutableMap`，其中两个可变容器含资源元素），4 种错误载荷。
- `T` 与 `T?` 的混合判等。
- `Unit`、资源类等元素的 `MutableList` 增、插、改、换、删、清空；`inout MutableList` 及其二次转借。
- 带 `deinit` 的局部、`own` 形参、移动、重新赋值，以及在提前返回与四种循环中的析构。

### 裁决

- 退出码 2 且全文精确等于 `UnsupportedNode` 或 `deferred codegen facts` 的文本：计为未实现，不算通过也不算缺陷。
- 其余非零退出、前端拒绝、崩溃、超时、输出不符均为缺陷。
- 有缺陷、案例丢失，或任一必需能力族没有通过案例时命令失败，不能因大量未实现而变绿。
- 高频未实现形态以 3% 概率保留，用于发现日后接线，但不挤占组合覆盖。

### 显式边界

- `KNOWN_DEFECTS` 目前有一项 `elvis-exit-narrowed-read`：`val v = o ?: return x` 之后再读 `o`，前端已收窄为非空，
  降级报 `InvalidModel/MissingFact`。相关 Elvis 降级文件正由其他切片修改，本片只登记。
  生成器避开该形态；命令每次重跑最小复现，修复或改变原因都会使命令失败并要求更新清单。
- 不生成闭包、`Box`/`Rc`、视图、泛型函数、迭代器、`suspend`；不生成含多个资源的 Map（析构次序未定义）。
- 不检查泄漏；释放后读取只靠填充已释放内存使其可能显形，不等于 ASan。
- 未接入 CI。

## 验收

- 同一种子重复生成逐字节相同，生成器版本与内容哈希锁定。
- 默认规模（种子 1、240 案例）0 缺陷，九个必需能力族均有通过案例。
- 对没有 SPEC-1351 修复的编译器，同一默认规模必须报出缺陷。

## 本地实测

macOS arm64，LLVM 21.1.8，debug `kovenc`，并行数 2。

| 验收项 | 命令 | 实测结果 |
|---|---|---|
| 单元测试 | `python3 -m unittest scripts.tests.test_generated_lowering` | `18 passed` |
| 默认规模 | `check_generated_lowering.py --jobs 2` | 240 案例：234 通过、6 未实现、0 缺陷（`87.8s`） |
| 扩大规模 | `--seed 10 --seeds 8 --jobs 2` | 1920 案例：1869 通过、51 未实现、0 缺陷（`643.5s`） |
| 灵敏度对照 | 默认规模，未修复的编译器 | 命令失败：213 通过、6 未实现、21 缺陷，全部是读取 Map 载荷 `.size` 的 `InvalidModel`（`360.3s`，含缩减） |

合入前复审补充：块内建立的非空事实不再泄漏到外层绑定，负种子直接拒绝，生成器版本升为 `generated-lowering-v3`。
种子 1–4 共 960 案例：937 通过、23 未实现、0 缺陷。

## 未运行项

- Linux、ASan/LSan、macOS `leaks`、全仓 `cargo test` 与远端 CI 未在本片运行。
- 默认的并行数 4 未计时。

# SPEC-0970：所有权逐源遍历与类型固定点重放

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对前端检查成本与重放语义时 · **唯一真源**：本次优化及测量范围

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | 2、3（类型与所有权） |
| 主干基点 | `f72ce4a02c2020263fd60a89cc4dde1b5711935a` |
| 前置 Spec | [SPEC-0955](0955-frontend-check.md) |
| 依据 | 用户要求定位并分阶段优化重复遍历与固定点重放 |
| 语言语义变更 | 无 |

## 范围与验收

1. 统计用户程序检查中的逐源表访问、固定点检查轮数与重启。保持标准库、源身份、事实顺序、诊断和准入门不变。
2. 所有权数据流按源读取已排序的引用和调用契约。验证空区间、重复键、首尾边界与多源输入，不按每个源重复扫描全表。
3. 类型检查保留原固定点触发和收敛规则，隔离重放前后的临时类型与诊断，避免复制只读签名。覆盖真正重放及无需重放的路径。
4. 复用现有 13 例基线逐阶段比较，报告同版校准、噪声与结果边界。以直接回归和单文件、项目双入口检查验证行为。

## 定位和实现

- 在隔离副本按 13 个现有程序插桩。共 15 次主体检查，config_parse 与 text_log_summary 各两次。每次覆盖 13 个源，所有权初始化对引用、实参与接收者契约三张表共做 416,156 次逐行筛选。阶段一以规范源顺序二分定位稳定区间，逐行处理 32,012 个命中项，另有边界探测。逐表命中总量与原表长度一致。该计数只覆盖三张表的逐行处理。
- 15 次都预留了重放快照，每次涉及 116–126 项声明，实际重启为零。阶段二只保留类型表长度，重启时用现有 discard_after 同步截断顺序表和反向索引，移动原签名重建主体检查器。保持循环头、写回增量与试探事务原有边界。13 例只能衡量免除预复制的效果，无法衡量重放轮次收益。
- 两阶段分别独立复核了排序前提、重复键、错误路径、类型表追加和回滚。复审发现仅核对写回数不足以证明重放，已补充待定迭代源和已确认迭代集合断言并复审。隔离副本中线性查找超过探测上限，整表克隆改变声明地址，跳过重放无法产生待定迭代源，三种反例均被测试检出。

## 验收

本机固定 release 编译器，依次为主干基点、所有权阶段 `104cbc214c760b1e48bc7bccb44c36b6bde88b86`、类型阶段 `59936cebdcc4a5b0b8a8dd963d90bd9db6b89cfd`。现有 bench_run.py 的 check-only 模式每程序每侧预热一次、正式十轮，逐轮交换先后。先取程序内各侧中位数，再取 13 个程序变化率中位数，反向批次统一以旧版为分母。

| 优化 | check 墙钟 AB / BA | CPU AB / BA | macOS arm64 指令变化 | 指令下降程序 |
|---|---|---|---|---|
| 所有权 | −1.534% / −1.043% | −1.130% / −1.370% | −0.317% | 8/13 |
| 类型 | −2.395% / +2.387% | −1.009% / −0.208% | −0.660% | 11/13 |
| 合计 | +0.522% / +0.509% | −0.342% / −0.760% | −0.792% | 11/13 |

- 同版 AA、BB 墙钟为 −2.994%、+1.137%。八批 104 个墙钟比较有 103 个 noisy。负载较高，无法确认本机耗时改善。另用 macOS time -l 预热后轮换全部六种排列，共 273 条记录含预热，合计指令变化范围 −1.954% 至 +0.696%。独立复算核对三份二进制指纹、输入、顺序及 2,288 条成功检查。指令数只作辅助，不推断用户程序运行时收益。
- cargo test -p lang-frontend --lib --test final_type_admission --test multifile_ownership_checking --test ownership_checking --test multifile_type_checking --test type_checking --test type_callable --test unit_recovery --test unit_recovery_missing_names --test unit_recovery_this --test unit_recovery_this_context --test unit_recovery_nominal_error --test unit_recovery_rejected_headers 共 2,083 项通过，14 项按配置忽略。补强后单独复测重放用例通过。182 个 conformance 探针逐一走单文件和项目 check，三版 364 组退出码及标准输出、错误输出逐字节相同，其中 42 组 compile_fail 另通过诊断预期核对。此项未执行探针程序。
- 单独对 final_type_admission 的 an_indirect_writeback_does_not_borrow_a_local_diagnostic_origin 用例交替运行插桩 debug 版本。双方各预热一次、正式 30 次，均执行两轮主体检查和一次重启。重启区间中位数从 203.48 µs 到 193.69 µs，包括检查器重建。小样本和调试构建只用于确认路径及量级。
- 两个变更 Rust 文件通过 rustfmt 检查，check_rust_sizes.py 相对同步主干通过，四个历史超限文件未增大。

## 同步主干后的 Linux 完整基线

基点和工具均为 `ff721b8b78ccda788239ca4ffc48fd25ddca4d64`，候选为 `0e33bb26aa72396072b68c11eeb5d27c793127d2`。两组分别在同一作业内交替比较，每侧预热一轮、正式十轮，每轮构建后按协议运行，warm_runs 取 20。两组均为首次尝试，已用 bench_evidence.py 校验归档摘要、输入、输出与原始样本重算结果。

| Linux 组别 | 含预热循环数 | check 墙钟变化中位数 | 各程序变化范围 |
|---|---|---|---|
| [conformance 十例](https://github.com/Halckon/Koven/actions/runs/49192694731) | 220 | −0.186% | −1.570% 至 +0.731% |
| [runtime 三例](https://github.com/Halckon/Koven/actions/runs/49192721919) | 66 | −0.011% | −1.043% 至 +0.786% |

13 项 check 墙钟均在调查线内。全部 104 项中 62 项在调查线内，26 项仅描述，16 项构建或运行指标噪声偏高。重复遍历及预复制已减少，本轮没有足够证据确认端到端提速。未做发布级双宿主验收。

原始证据另存于主检出的 `.local-artifacts/perf-evidence/SPEC-0958/`，66 个文件逐项校验，SHA256SUMS 的 SHA-256 为 `d2f59d31d958ac665fc9c1d4f8efe3430532c52b347113723d54f136a90d47e6`。

## 主干更新后的复验

本次开发期间 [PR #867](https://github.com/Halckon/Koven/pull/867) 先以 SPEC-0958 归档了测试发现优化。本合同改用 SPEC-0970，保留早期分支和原始证据目录名，以免破坏历史引用。以下各批独立使用对应基点的工具和相同协议，每批 286 个循环含预热。两列数值为各组 check 墙钟变化率中位数，含高噪声项。

| 基点 → 候选 | conformance | runtime | check 噪声 |
|---|---|---|---|
| `d320b134e` → `39d3c7728` | [−0.255%](https://github.com/Halckon/Koven/actions/runs/49237305364) | [−1.203%](https://github.com/Halckon/Koven/actions/runs/49237291451) | 无 |
| `12388565d` → `f7674e35c` | [−0.234%](https://github.com/Halckon/Koven/actions/runs/49274603363) | [+1.100%](https://github.com/Halckon/Koven/actions/runs/49274594700) | config_parse、rc_graph、varint_loop |
| `72e8b0a51` → `f0d27a07a` | [−0.188%](https://github.com/Halckon/Koven/actions/runs/49350327034) | [−0.094%](https://github.com/Halckon/Koven/actions/runs/49350317970) | 无 |

六份补测回执均校验通过，原始证据目录在首轮目录名后追加连字符及基点前八位。各批其余 check 墙钟均在调查线内，跨批方向有变化。加入项目可见性后独立复核源键、契约顺序和签名前缀不变量。最后一批在原定向套件追加 local_project_visibility，共 2,098 项通过、14 项忽略。后续同步 #867 未改动两个优化文件，表内数据只对应所列提交。

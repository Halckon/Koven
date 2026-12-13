# SPEC-0953：Linux ASan/LSan 覆盖全部 run_ok probe

> **性质**：实现合同与验收账本 · **状态**：in-progress · **读取时机**：维护 V1 run_ok probe 的 sanitizer 门禁、导出器标准源或固定栈登记时 · **唯一真源**：本实现切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4（原生产物的内存安全验收） |
| 语言规范 | 无语义变化 |
| 路线图 | [V3](../../roadmap/by-stage.md) |
| 前置 Spec | [SPEC-0872](0872-v1-run-ok-probe-batches.md)、[SPEC-0925](../../archive/specs/0925-v1-program-sanitizers.md) |
| 语言语义变更 | 否 |

## 背景

SPEC-0872 的门禁按 CI 里手写的探针名清单选择 run_ok probe。主干的 `conformance/expectations.json`
有 156 个 run_ok probe，清单只列 134 个；漏掉的 22 个从未进过 Linux ASan/LSan，新增 probe 也不会自动进入。
本机（macOS，LLVM 21.1.8）逐个试导出这 22 个：15 个直接得到用户 ASan 见证；`p03b_byte_literal_cmp`、
`z16_float_integer_conversion`、`z18_char_code_points`、`z25_float_arith` 的用户访存只在固定栈槽，未登记固定栈
时报 “no compiled user ASan check”；`s02_pair_builtin`、`s03_to_pair` 因导出器未加载 `koven/core/pair.ko`
报 L0080（补上标准源后同样只有固定栈访存），`z07_io_path_join` 因未加载 `koven/io/path.ko` 报 L0148。

## 合同

1. `check_v1_run_ok_probe_sanitizers.py --all-run-ok` 按 oracle 全集选择全部 run_ok probe；与显式清单互斥，
   显式清单保持 SPEC-0872 原语义。CI 步骤改用 `--all-run-ok`，超时由 35 分钟调到 45 分钟。
2. 导出器新增 `Path`（只授权 `koven/io/path.ko`，与 CLI 相同的名称和文本授权）与 `Pair`（`koven/core/pair.ko`，
   与 CLI 相同只做名称授权）两种标准源；`release_probe_sanitizers.STANDARD_PROBE_INPUTS` 把同一字节登记为
   `path.ko`／`pair.ko` 回执输入，逐字节核对候选源码。
3. 上述 4 个 probe 与 s02、s03 共 6 个加入 `FIXED_STACK_PROBES`，沿用既有固定栈见证分类，不放宽见证要求；`--require-user-asan`
   仍要求每个布局都有用户 ASan 见证。

## 非目标

- 不改变任何 probe 的 oracle、源码或运行结果；不改变 SPEC-0872 的 LSan、stderr、退出码合同。
- 发布侧 `verify_v1_probe_sanitizers` 的分母（157 probe／314 布局）与正式归档来源不在本片调整。
- `known_unimplemented` 的 `p27_thread` 不在 run_ok 全集内。

## 验收

| 验收项 | 证据 | 结果 |
|---|---|---|
| 全集选择与 oracle 一致、Pair/Path 回执登记 | `python3 -m unittest scripts.tests.test_v1_run_ok_probe_sanitizers` | 实现前 2 项红（新增），实现后 10/10 通过 |
| 全部 156 个 run_ok probe 的导出、插桩与见证（本机 macOS 试跑，不执行） | `select_all_run_ok` → 导出器 → `batch_asan_command` → `verify_batch_ir` | 312 布局导出成功；新增 22 个 probe 的 44 布局全部有用户 ASan 见证。`z06`、`z10` 依赖 Linux IR 形状的专用判定，在 macOS 上不成立，二者早已在 CI 清单内，以 Linux 结果为准 |
| Linux ASan/LSan 执行（首轮，head 25405d93d） | CI `Linux V1 run_ok probe sanitizers` | 310/312 通过；z06 两布局失败：整理固定栈登记表时误删了以常量登记的 `TEXT_SEGMENTATION_PROBE`，插桩失去固定栈参数。已恢复并加回归单测，用 CI 导出物在本机重新插桩得到用户 ASan 见证 |
| Linux ASan/LSan 执行（修复后） | 同上 | 待 CI |

# SPEC-1046：V2 调用构图与迁移前实验

> **性质**：变更合同与验收账本 · **状态**：done · **读取时机**：核对调用图、影子开销与两类独立实验时 · **唯一真源**：本批实施范围和验证结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 2 离线构图、Phase 3 影子判定与独立对照 |
| 批准依据 | 用户要求按 V2 实施路线持续开发并本地合流 |
| 前置 Spec | SPEC-1083 |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

接续 `902eb16ee`，按[实施路线](../../proposals/v2-kernel-roadmap.md)检验两笔真实修复中的调用目标和求值路径。直接从同一轮名称和类型分析构图。已有所有权与清理事实只可用于核对。分别验证影子开销、标准库内部替换和 ABI 证据缺口。

## 2. 验收

- [x] B04 核对声明、所选调用目标、区间、求值次序和控制流。覆盖隐式接收者转发、安全属性访问及其空值路径，验证接收者只求值一次。删边、调换同签名目标和更改实参必须暴露错误。已验证、未支持和无效输入分开记录。
- [x] A05 在已核验的直线调用上，按同一轮语义分析核对移动和借用冲突的多条诊断、次序、来源与所选形参标签。故意遗漏或交换证据应失败。
- [x] D03 用小函数批量和大图定位成本，在同配置下配对复测。保留判定、错误次序和源码区间，未证实收益的改动不合入。
- [x] E02 对照三类顺序容器的非空可复制元素读取，核对边界与副作用。保留可空和移动专属的区别，维持原有用户接口。
- [x] F02 验证传递模式和类型闭包证据，缺失或不一致的事实不能授予过强的属性。区分离线结论和实际 ABI。
- [x] 独立复核、定向回归和文档检查。记录尚未满足的迁移条件。

## 3. 非目标

不切换生产所有权判定、Refine 消费者、标准源或原生 ABI。不改变 Guide 或发布阶段。M1 的迁移收益、K01 的审批以及 M2 各独立证据仍按路线分别核验。

## 4. 定向证据

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| B04 | [b04](../../../scripts/loan_kernel/phase2_replay/tests/b04.rs)、`general_constants` | 11 + 4 项通过。三段现有 CLI 输入的 12 个顶层函数、12 个方法逐一构图校验。六份传递样例的通用判定为三接受、三拒绝。重复使用异轮图、错目标、错边和重复求值均拒绝。独立复核发现并复现 `Nothing` 转发与限定构造误作正常求值，连同间接调用、短路逻辑和闭包明确列为范围外。 |
| A05 | [call_diagnostics](../../../scripts/loan_kernel/phase2_replay/tests/call_diagnostics.rs)、`whole_calls` | 4 + 62 项通过。直接整根调用覆盖接受、单错、具名连续四错和重载。已复现并修复删除调用或更改模式仍能匹配的缺口。漏错、错序、错误码、主区间、来源、形参标签变异全部检出。条件调用不计直线一致。 |
| D03 | [判定实测](../../../scripts/loan_kernel/phase2_replay/README.md)、`ownership::loop_order`、`kernel_projection::shadow` | 4 + 13 项通过。校验和静音状态逐次独立。17 个函数，三批各十对，全部判定一致，三组配对耗时中位降幅 26%–28%。只读借用消除输入图复制，未证明 CLI 整体提速。 |
| E02 | [隔离副本](../../proposals/v2-stdlib-boundaries.md)、`test_stdlib_get_or_null` | 7 项脚本单测通过。两版 7 份单文件及 1 份双文件项目原生输出一致，15 份诊断 JSON 一致。修复私有声明位置泄漏后复审通过。变异下界只影响三类具体元素读取。单列普通函数 `List<T?>` 两版均报 `UnsupportedNode`。 |
| F02 | [属性证据和 ABI-01](../../proposals/v2-abi-dependencies.md) | AL8 定向 8 项通过。独立复核发现的非布尔传递及逃逸标记已修正并复验。macOS arm64 的代码生成 19 项、内核 4 项通过。复用集成树同名文件项目，按正逆序验证调用目标、实体与值槽，分别从原始 LLVM IR 编译执行并核对输出。调换两个同签名目标仍能运行，输出包标记不符。 |

离线目标使用 `cargo test --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml` 后接各 `--test`。四组和测量样例通过严格 Clippy。B04、A05 修复均经独立复审。该证据不覆盖绑定与槽位的完整映射、路径清理或原生降低保真。

合流树的 `ownership_shadow_cli` 20 项与门禁脚本单测 17 项通过。开发版 `kovenc` 的 SHA-256 前缀为 `929e6708ffcd`。`python3 -B scripts/check_ownership_shadow.py --cli <kovenc> --jobs 3` 覆盖 820 个文件、2,344 个函数，2,339 一致、5 范围外，前端不支持、分歧和执行错误均为零。118 个文件未对照、21 个无报告。新项目的两个 `dispatch` 计入单文件覆盖，入口独立检查时缺少导入，另在项目模式核对三个函数全部一致。

合流检查通过 `cargo fmt --all -- --check`、前端内核、前端、CLI、代码生成四个 crate 的 `cargo clippy --locked --all-targets -- -D warnings`、`cargo check --locked --workspace --all-targets` 及离线 Phase 2 宿主的全目标编译。`python3 -B scripts/check_rust_sizes.py --base origin/main` 保留 5 个既存尺寸例外，无新增超限。另以 `python3 -B scripts/check_docs.py` 和 `git diff --check` 核对归档。以上为 macOS arm64 定向验收，未跑全量测试、Linux 或远程 CI。

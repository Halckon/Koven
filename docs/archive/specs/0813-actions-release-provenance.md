# SPEC-0813：核对同一次 GitHub Actions 的候选归档来源

> **性质**：发布证据合同及验收账本 · **状态**：done · **读取时机**：核对候选包、双宿主运行和 Linux sanitizer 来自同一次 CI 时 · **唯一真源**：本片的来源回执

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | 6 |
| 基点 | `9ffb63d766cabfa755d38098b565d8d33eedc2f5`，联合候选 tree `0f52a94398a6399cf455166ad5b6441948d51da7`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`86839206bf`](https://github.com/Halckon/Koven/commit/86839206bf6b16629a5d39d119d3bffa966ee109) 入库） |
| 前置 Spec | [0805 Preview 离线验收](../../specs/active/0805-preview-offline-verification.md)、[0811 候选离线证据](0811-offline-release-evidence.md)、[0812 Linux 程序归档](0812-linux-program-sanitizer-evidence.md) |
| 路线图 | [V6](../../roadmap/by-stage.md#p5-验收与发布) |

## 使用

在保有候选与实际测试提交 Git 对象的可信本地仓库执行。使用有 Actions 读取权限的 `gh`，并固定待核仓库、运行和 attempt。
候选与测试提交相同时可省略 `--test-commit`。PR 测试合流的第二父须为候选，且 Git tree 须完全相同。

```sh
python3 scripts/check_release_actions.py \
  --repository Halckon/Koven --run-id "$run_id" --attempt "$attempt" \
  --source-commit "$candidate_commit" --test-commit "$test_commit"
```

保留 `--require-v1-capabilities` 可要求双宿主完整能力。保留 `--require-v1-program-sanitizers` 可要求 Linux 程序完整覆盖。
还可启用 [SPEC-0875](0875-v1-run-ok-release-evidence.md) 的 `--require-v1-probe-sanitizers`。预期 Abort 可用 [SPEC-0871](0871-v3-expected-abort-sanitizers.md) 的
`--require-v1-abort-sanitizers`。内容检查可同时启用，Linux 检查使用同一个已对账的 ZIP 和可信摘要。

## 合同

- 核对成功的 `.github/workflows/ci.yml` 单次 attempt、必需的两宿主 Targeted、Preview Producer 和独立 Consumer 作业。
  Targeted 的 checkout 日志须为测试提交，Preview Producer 为候选；每个生产步骤须先于对应上传。消费者须按下载、安装、管理、上传顺序，
  下载动作须记录同一次对应 producer 的 artifact ID 和摘要。
- 当前工作流按测试提交及 `run_attempt` 命名 Conformance 与 Linux sanitizer 归档。核验器读取候选 Git tree
  中的命名合同，新模式只接受所请求 attempt 的名字。历史候选按其原命名继续读取。
- 从成功上传步骤读取七份 artifact 的名称、ID、摘要，并与 GitHub REST 返回的运行身份、摘要和下载 ZIP 大小及字节对账。
  结合 [0805](../../specs/active/0805-preview-offline-verification.md) 核对两端依赖准备与安装，再执行 [0811](0811-offline-release-evidence.md) 身份核验。
- 包内工具和外层实际执行的 bootstrap 均绑定候选 Git blob；parameter-report 文件及管理命令输出绑定候选提交内的教程源与 oracle。
  生产和复核复用同一渲染器；读取历史候选时使用其教程清单，当前 checkout 的案例总量由本地教程工具核对。
  两端声明现代管理步时，额外校验各自的安装后和移除后状态。四项内容检查均启用且通过后，
  [SPEC-0750](../../specs/active/0750-formal-release-lifecycle-gate.md) 要求回执包含两端的生命周期摘要。历史部分验收可沿用旧步骤。
- 通过时输出 `koven.release.actions-evidence.v1`。身份、来源或内容错误退出 1；证据可信且请求的覆盖不足退出 3。
  两种错误的 stdout 均为空。信任边界包含 GitHub HTTPS、可信并经审阅的 CI workflow 及选定候选。
  正式发行还需完整探针与预期 Abort sanitizer 覆盖、双宿主管理生命周期和发行验收。
- 可选 `--stage-dir` 要求四项严格覆盖选项。全部通过后，从本次已对账的两个外层 ZIP 读取
  原始 tar.gz、校验文件和同目录的 `check_preview_install.py`、`preview_manager.py`。
  发布目录前复核归档与 Preview 回执摘要，并把两个脚本的实际交接字节与 Actions 回执中的候选 Git 摘要对账。
  使用宿主的排他重命名一次交付整个目录。并发交付只有一方成功，已存在目录和符号链接路径保持原样。
  证据失败沿原退出码，覆盖不足不会生成待交接包。

## 验收

- 从 [PR #512 run 46348861809 attempt 1](https://github.com/Halckon/Koven/actions/runs/46348861809/attempts/1) 保存的 REST、日志和七原 ZIP
  复放同一入口。候选 `cb7950b8dd75fa6ee996cf1b875cd4304dbd4eb8` 与测试合流 `cc51d607efd7662c88df37d264cd3cb2c4cd8970` 对账，
  来源回执 4501 字节，与既有冻结原结果逐字节一致。
- 仅交换 Linux Conformance 门禁与其上传之后的另一成功步骤标签，其余原输入保持，退出 1 并报告门禁必须先于上传。
- 同时启用两项内容覆盖时，原资料有效但实际仅覆盖 `148/164` 探针和 `2/10` 可运行程序，Linux sanitizer 通过 `2/10` 程序和 `4/20` 布局，退出 3。
- 16 项来源单测和 4 项生产归档/教程回归通过。本轮复用已有真实归档，当前候选的正式 Actions 及发行验收另行执行。

归档下载的本地截止时间纳入既有三次尝试预算。用 #512 同次 attempt 的七份原归档回放，
在 Linux sanitizer ZIP 写出 128 KiB 后注入超时。第二次从空文件下载，验证原 ID、大小及 SHA-256。

在 [CI run 46823012180 的第二次尝试](https://github.com/Halckon/Koven/actions/runs/46823012180/attempts/2)，
API 将继承的 Linux Targeted 作业标成 attempt 2，日志仍含 attempt 1 的上传 ID 和时间。
定向对照验证新候选拒绝裸名及前一轮编号，接受本轮精确名称，并保留旧候选的名字。正式当前候选仍待新 CI。

### 主干 260881ea 的 macOS 预览生产归档

复核 [生产原件 15810733448](https://github.com/Halckon/Koven/actions/runs/47265260004/artifacts/15810733448)
及 [预览包 15810582086](https://github.com/Halckon/Koven/actions/runs/47265260004/artifacts/15810582086)。
包内 manifest、生产回执、各阶段 checkout 都对应 `260881ea` 和源码树 `c97a54a9`。
内层 tar.gz 的 SHA-256 为 `04a362b3160533fb3d9270ecd5f3cf4ee5b5f9d831006be68b80827be2991416`，
与 sidecar 相同。包内 `kovenc` 为 ARM64 Mach-O，包声明最低 macOS 15.0。
生产阶段的未安装二进制 `--help` 退出 0。正式 Conformance 作业取消，
独立预览消费在核对时尚未产档。

### 交接目录验证

- macOS 和固定 Linux 的七项定向测试覆盖双包与两份回执、同名空目录、悬空链接及两次并发交接。
  完整模式不足时退出 3，未创建目标目录。源 ZIP 或 Preview 回执变更时拒绝交接。
- 复放 #512 的原始 REST、日志与七份 ZIP。无交接参数时仍输出 4501 字节的原历史回执。
  完整模式因缺少当次运行的正常返回探针 sanitizer 步骤退出 1，stdout 为空，未创建交接目录。
- 对同批原始 Preview ZIP 单独执行字节复制对照，两端安装包、原校验文件和两份回执均保持原字节。
  该对照只覆盖本地交接操作。正式完整验收和发行仍待新候选。

### 交接脚本预检

- 在上一候选 tree `2a251c1e86dc39c47c7be940ba6547763cb00eb0`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`86839206bf`](https://github.com/Halckon/Koven/commit/86839206bf6b16629a5d39d119d3bffa966ee109) 入库） 上，新增回归观察到缺少脚本的交接仍成功。
  修订后 macOS 的 `PYTHONPATH=scripts python3 -B -m unittest discover -s scripts/tests -p 'test*release*py'` 通过 40 项，
  以 `test_preview_*py` 为模式的 Preview 回归通过 150 项。固定 Linux 镜像也通过 8 项定向交接测试。
  交接回归覆盖从原 ZIP 复制、两端各脚本缺失或摘要有误时退出 1、stdout 为空及目标目录未创建。
- 从 #512 attempt 1 同一份部分验收回执单独重放本地交接。macOS ZIP `15344994061` 和 Linux ZIP `15344734762` 的归档、校验文件和两个脚本均逐字节交付。
  当前 checkout 的安装器拒绝两个历史包。交接目录中的同源安装器均通过完整包和 bootstrap 身份预检，两脚本的 `--help` 均成功。
  原 Actions 回执仍为 4501 字节；本次复放未执行包内编译器或发起新的 CI。

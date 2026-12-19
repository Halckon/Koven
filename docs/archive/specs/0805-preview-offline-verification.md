# SPEC-0805：接通双宿主 Preview 归档离线验收

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：从主干核对两宿主 Preview 包及独立安装回执 · **唯一真源**：本片的迁移范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | 6 |
| 基点 | `ae329ae25ac2f08a2c4b82f64d23bd47a553fb88` |
| 路线图 | [V6](../../roadmap/by-stage.md#p5-验收与发布) |
| 前置 Spec | [SPEC-0272](0272-preview-candidate-package.md)、[SPEC-0345](0345-preview-version-manager.md)、[SPEC-0567](../../specs/active/0567-v1-release-evidence.md) |

## 合同

离线入口校对预期提交与 macOS arm64、Ubuntu x86_64 的归档、checksum 和安装回执，输出可重复的候选 JSON。复核范围包括
共同源码与示例、包完整性、两端依赖准备与实际加载器记录、各 12 条安装后命令、清理和同级哨兵。失败退出 1，stdout 为空。
归档无法解析时，损坏的 tar、截断的 gzip 和无效的 DEFLATE 数据均报告 `preview release: <宿主>: invalid preview archive`。
从实际归档核对各自的消费脚本。直接安装仍校对现场 bootstrap 和包内安装脚本的字节身份。
归档包含 `provenance/build.json` 时，安装预检和离线核验还须核对该记录与 `manifest.json` 的源码、目标、
工具链、构建命令、路径重映射和二进制身份。
Linux 安装与离线复核共享同一个 `ldd` 解析器，每个依赖名称必须唯一。
离线复核逐项核对观测路径与宿主回执的已解析路径。Ubuntu 24.04 的 `/lib`、`/lib64` 加载器别名
以及同目录的数字库版本链接沿归档中实际观察到的规则处理。

现有打包、独立安装和版本管理是输入的生产路径。Actions 作业与归档来源认证、Conformance 和 sanitizer 的联合验收按各自发布合同推进。

## 验收

- 基点直接调用 `check_preview_release.py --help` 因入口缺失退出 2。迁移后的同命令可加载全部依赖并输出两宿主参数。
- 迁移生产文件与已通过验收的 Preview 核验实现逐字节一致，主干 `check_tutorial.run_case` 的 AST 与该实现使用的同名函数一致。
  沿用 [PR #512 run 46348861809 attempt 1](https://github.com/Halckon/Koven/actions/runs/46348861809/attempts/1) 的四份归档回执，
  原件收据 SHA-256 为 `2bfc48f2801cc0030547e21d8e7c0be6fb0547a6d58a095a3327e955dc240d9a`。
  原验收还拒绝 Linux `ldd` 缺失 LLVM、Linux LLVM 路径移至 `/tmp` 和 macOS 缺失 LLVM 加载行的变体。
- Python 3.12 的 Preview 安装、宿主、版本管理和打包协议共 73 项通过。正式远端 CI 和同一候选的全门禁仍待验，V6 保持 partial。

### 候选 `47b3ef0` 补验

- 局部篡改 Linux `ldd` 记录，先写入冲突路径、再写入同名正常依赖。旧离线入口接受，修正后退出 1、stdout 为空并报告重复依赖。
  五项定向验证通过。仅核对两个既有 run 中四份 Linux 安装回执的原始 `ldd` 行，均为 17 个唯一依赖。
- 复用该候选构建树 `c5ffce92` 的 macOS debug 编译器，将其复制到含中文和空格的路径，按正式预览示例
  合同在四个独立项目目录运行 12 条命令，退出状态与两路输出字节逐项一致。当前正式 release 包及双宿主安装待验。

### 候选 `bbd3bb3c` 补验

- 保留 [run 46340044170](https://github.com/Halckon/Koven/actions/runs/46340044170/attempts/1) 和
  [run 46348861809](https://github.com/Halckon/Koven/actions/runs/46348861809/attempts/1) 的原始
  双宿主安装包与回执。离线复放每个宿主各核对 12 条命令，两个 run 均通过。
- 仅替换 run 46348861809 的 Linux 原始加载记录中的 LLVM 路径，指向同一系统目录的其他库。
  基线退出 0 并输出回执，修复后退出 1、stdout 为空并指出发生矛盾的依赖。
  Python 回归同时覆盖同名异目录和数字版本后缀。

### 损坏归档诊断

- 用 #512 attempt 1 的原始 macOS ZIP `15344994061` 和 Linux ZIP `15344734762` 复放两端。
  截断原 gzip，或在可解码的 tar 前缀后接无效 DEFLATE，均以配套 SHA-256 进入读取路径。
  父候选 tree `2543eaf9eb93b78a61710312980f6c7326643570`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`86839206bf`](https://github.com/Halckon/Koven/commit/86839206bf6b16629a5d39d119d3bffa966ee109) 入库） 分别输出 `EOFError` 和 `zlib.error` 的 Python traceback。
  修订后退出 1，stdout 为空，离线入口及其联合门禁子进程均得到单行宿主诊断。
- 两端原包及独立安装回执生成逐字节一致的 3425 字节联合回执。macOS 的 151 项 Preview 回归和 18 项 Actions 来源回归通过，
  固定 Linux 镜像的定向测试覆盖两个宿主输入的三类坏归档。未运行实际安装或新的 CI。

### 构建来源记录一致性

- 用 #512 attempt 1 的两个原包分别改写 `manifest.json`，将实际记录的 `cargo build` 换成 `cargo check`。
  反例重算归档 SHA-256 并更新安装回执引用，保留原始 `provenance/build.json`。父候选 tree
  `7b64c4074ba9718aa4089781689e7e1c05768147`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`86839206bf`](https://github.com/Halckon/Koven/commit/86839206bf6b16629a5d39d119d3bffa966ee109) 入库） 误发回执，修订后两端分别退出 1，stdout 为空，诊断指出 `build_argv` 矛盾。
- 未修改的 run 46340044170 与 run 46348861809 两端原包生成各自原 3425 字节回执。
  macOS 通过 152 项 Preview 回归和 18 项 Actions 来源回归，固定 Linux 镜像通过定向测试。
  定向测试验证源码提交或构建命令矛盾时不执行依赖准备。

### 清理哨兵的路径核验

- 从 #512 attempt 1 读取原始两宿主归档和回执。仅在 macOS 或 Linux 的清理哨兵路径中加入 NUL
  时，父候选 tree `4904a4bba979ffdee91c9dd516d36efa929a5083`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`86839206bf`](https://github.com/Halckon/Koven/commit/86839206bf6b16629a5d39d119d3bffa966ee109) 入库） 仍退出 0 并生成发布回执。
  修订后，两端各自退出 1，stdout 为空，诊断包含对应宿主与无效路径原因。
- 原始两宿主包与回执仍生成逐字节相同的 3425 字节回执。定向 Python 测试覆盖双宿主回执中的 NUL、
  其他不完整回执和 Linux 实际加载路径。验收沿用已留存的归档与命令回执。

## 同次双宿主归档复验

从 [主干 CI 50457319380 attempt 1](https://github.com/Halckon/Koven/actions/runs/50457319380/attempts/1) 下载 `c073a0695` 的两份 Preview 包和两份独立安装记录。
`python3 scripts/check_preview_release.py` 按两宿主原件核查包、示例、实际加载依赖与各 12 条命令，
退出 0，回执 SHA-256 为 `1d22f92d329378611dc7a8112b22bfec8c5df9f49fea305fdc0c94fdac3e7301`。
同提交 Actions 来源与四开关结果见[联合核验](../../specs/active/0567-v1-release-evidence.md#主干-c073a0695-联合核验)。本项覆盖离线验收，正式发布另计。

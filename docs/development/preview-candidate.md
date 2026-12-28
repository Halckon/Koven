# Preview 候选包：构建与独立安装验收

> **性质**：工程交付说明 · **状态**：current / SPEC-0272 双宿主实现验收归档 · **读取时机**：构建或验收有界 release 候选时 · **唯一真源**：脚本和 CI 定义执行行为；验收状态由 Spec 维护

合同及未选范围见 [SPEC-0272](../archive/specs/0272-preview-candidate-package.md)。
本页说明工具使用；双宿主独立 runner 已通过实现验收；工具协议测试仍不能替代真实包执行证据。
候选通过全部验收后仍是 CI artifact，不创建公开 Release/tag。

## 1. 生产候选

在干净的指定提交上准备固定 Rust 工具链、Rust 标准库版权材料及现有 LLVM 21 安装：

```sh
rustup component add rust-docs
python3 scripts/package_preview.py --output /tmp/koven-preview-output
```

输出目录必须是新建且位于 checkout 之外。工具真实构建宿主 release CLI，记录源码提交/tree、
lockfile、目标、工具链和命令，并检查实际加载依赖。原始命令证据保存在输出的 `evidence/`；
包内保留可追溯的版本和材料清单，不复制开发 checkout、编译缓存或私人构建路径。

v2 包包含同次构建的 `bin/koven` 和 `bin/kovenc`、教程唯一真源中的三文件参数报告、四组参数合同、安装验收工具、
依赖说明和实际许可材料。包中保留外部 LLVM 策略；不重定位或捆绑动态 LLVM。
标准库完整版权材料不意味着所有跨平台组件都进入了当前产物，构建输入也不等于全部机器码保留。

## 2. 消费同一运行的包

CI 为 macOS arm64 和 Ubuntu 24.04 x86_64 各安排独立生产/消费 job。 Linux 依赖安装入口在调用共享安装器前核对系统发行版与版本。
消费 job 不 checkout、不 Cargo 构建、不恢复编译缓存，下载对应生产 job 的归档、校验和与 bootstrap：

```sh
python3 check_preview_install.py \
  --archive candidate.tar.gz --sha256 candidate.tar.gz.sha256 \
  --evidence /tmp/koven-preview-evidence --prepare-dependencies
```

归档名以实际产物为准。`--prepare-dependencies` 使用包内说明对应的正常外部安装工具；
已按同一说明准备依赖的本机预检可以省略该参数。
Ubuntu preview 的两个 CI job 都在准备 LLVM 时将 `libc6:amd64` 更新到各自 apt 索引的候选版本，
包括分阶段发布的更新，以减少 runner 镜像滚动期间的差异。本地默认不执行此额外更新；
`libc`、`libm` 和动态加载器的哈希仍须一致。
v2 bootstrap 必须与包内消费脚本同源。消费 v1 还接受固定的 `ce6924add` 安装脚本摘要。归档、完整 manifest、目标/宿主及示例合同通过预检后才执行包内工具。

工具创建自己拥有的中文与空格安装/项目目录，对四组 argv 各执行 build、直接运行产物、run，
逐项比较退出码、stdout/stderr 字节。依赖核验使用实际解析路径、版本和哈希；
macOS 同时核对实际 dyld 加载结果与声明闭包，不允许加载器环境覆盖。
最低系统要求以完整依赖闭包为依据，不从 `kovenc` 单个头部标记推导。

成功只移除本次创建的目录并核验同级哨兵；失败保留本次目录及原始证据。
Ubuntu 24.04 x86_64 的宿主预检对 libxml2 的两个已审阅发行修订
`2.9.14+dfsg-1.3ubuntu3.9` / `2.9.14+dfsg-1.3ubuntu3.10` 提供有界差hash预检；
包自身完整性、path/LLVM/C driver校验不变。包身份、本地文件一致性与ELF需求不完整
时拒绝例外；同hash保持原严格路径。来源URI/实际安装来源未证，不是供应链或通用ABI保证。
策略预检通过仍须完成全部真实命令与清理；新策略的CI验收证据与覆盖边界见
[SPEC-0322](../archive/specs/0322-preview-libxml2-host-compatibility.md)。

另允许两端 Linux x86_64 / 24.04 的单个 `libz.so.1` 在同一规范路径
`/usr/lib/x86_64-linux-gnu/libz.so.1.3` 下存在 SHA256 差异，避免 runner 镜像修订导致
跨宿主误拒绝；保留两端实际哈希证据，不重写 manifest 或 results。此例外仅放宽字节一致性，
不证明两个文件相同、发行包来源可信或 ABI 等价；同名同路径的篡改也可能通过该项比较。
加载名称来自实际依赖闭包，不新增独立 ELF SONAME/符号或包来源认证。
libz 缺失、重复、路径/名称变化或无有效哈希证据不获此例外；`libzstd` 等其它依赖仍严格比较。
libz 与 libxml2 同时变化时，libxml2 原有包/文件/ELF 策略仍必须通过；不扩大其版本集合。
加载器环境/路径检查、候选包完整性及全部真实命令与清理仍必需；预检通过不等于运行验收。

`results.json` 包含命令、输出字节、宿主检查、清理与失败信息。v1 要求完整 12 条命令。v2 另用 koven 离线构建、直接运行产物并用 koven run 核对中文参数，共 15 条。

## 3. 验证与剩余范围

Python 协议测试覆盖校验、成员拒绝、缺项、字节差异、宿主失败和清理证据；
现有教程通过共享 `run_case` 保持命令与 oracle。CI 汇总分别要求四个生产/消费 job 成功，
仅在事件和改动路径明确豁免时允许跳过。已有双宿主门禁及选定 M4a 仍是前置。

本片不交付最低系统通用兼容承诺、签名/公证、浏览器下载隔离、缺失依赖负向安装、
包管理器上架、自动更新或性能排名；这些保留在 M5 后续合同。实际进度和所有未执行项只在 Spec 记录。

## 4. 本地版本管理

候选包附带 `tools/preview_manager.py`，CI artifact 也提供与 bootstrap 同目录的副本。
使用来自可信发布输入的管理器、归档和 checksum；checksum 仅核完整性，不认证发布者。
无需源码 checkout 或 Cargo，但仍须先准备上述外部 LLVM／系统依赖。

```sh
python3 preview_manager.py --root "$HOME/.local/share/koven-preview" install \
  --archive candidate.tar.gz --sha256 candidate.tar.gz.sha256
python3 preview_manager.py --root "$HOME/.local/share/koven-preview" list
python3 preview_manager.py --root "$HOME/.local/share/koven-preview" use SOURCE_COMMIT-TARGET
export PATH="$HOME/.local/share/koven-preview/current/bin:$PATH"
python3 preview_manager.py --root "$HOME/.local/share/koven-preview" deactivate
python3 preview_manager.py --root "$HOME/.local/share/koven-preview" uninstall SOURCE_COMMIT-TARGET
```

把 `SOURCE_COMMIT-TARGET` 替换为 install/list 返回的完整 ID。根目录必须不存在或已由本工具
初始化；不接管现有普通目录。首次初始化失败时，管理器回滚身份可核对的新增条目。清理移除根目录后可用同一路径重试。
具体约定见 [SPEC-0733](../archive/specs/0733-preview-manager-initialization.md)。
install 保留归档名称，与 checksum 中的文件名及摘要对账。
归档、checksum 和解包分别暂存；对应版本的示例命令全部通过后才发布，由用户激活。
同 ID 拒绝覆盖；use 重新检查文件与宿主后原子切换 current，失败保持旧指向。
卸载当前版本前必须停用或切换。卸载先把版本原子移出已安装目录，再清理文件。
若移出失败，版本保留。若随后清理失败，已卸载版本退出列表，`cleanup_warning` 提供残留路径。
其他版本、操作证据和同级文件保留，shell 配置由用户管理。
输出 JSON 记录 ID／当前版本，验证摘要走 stderr；失败退出非零。损坏归档和已安装清单类型错误的
诊断见 [SPEC-0770](../archive/specs/0770-preview-malformed-package-diagnostics.md)。发布成功后的临时清理失败
以成功结果中的 `cleanup_warning` 报告并保留路径，不把已发布版本误报为未安装。安装证据位于根目录的
`evidence-*`，失败材料保留供排查；不是自动更新、签名／公证或对同用户恶意写入的隔离。
此片实现与双宿主验收见 [SPEC-0345](../archive/specs/0345-preview-version-manager.md)，
不代表 M1-S8 三个示范程序的最终联合验收已完成。
两端消费者通过[生命周期脚本](../../scripts/check_preview_lifecycle.py)使用同一候选模拟 v1 单工具安装目录。
分别验证旧版激活、损坏输入和驱动被拒、双工具激活、混合 PATH、回退和卸载，并保留用户文件。
旧版目录复用候选编译器，使用全零提交标识，只验证布局和切换。两端上传激活、回退及卸载后的原始 `list` JSON 以及程序输出。见 [SPEC-0745](../archive/specs/0745-preview-management-lifecycle-evidence.md)。

## 5. 双宿主归档离线验收

从可信 checkout 复核同一候选的两份包、校验和文件与独立安装回执。

```sh
python3 scripts/check_preview_release.py \
  --source-commit "$candidate_commit" --require-dependency-preparation \
  --macos "$macos_archive" "$macos_checksum" "$macos_install_receipt" \
  --linux "$linux_archive" "$linux_checksum" "$linux_install_receipt"
```

启用依赖准备要求时，两份安装回执必须记录成功执行归档内的依赖脚本。已在本机预先准备依赖的安装回执可省略此开关。
核验使用原始加载器记录、安装后命令和清理证据，成功只输出候选 JSON。保存原始 ZIP 的可信来源和作业身份供随后联合验收。
具体合同和离线验收见 [SPEC-0805](../archive/specs/0805-preview-offline-verification.md)。
需要由 GitHub Actions 的上传、下载、checkout 与成功步骤证明同次归档来源时，使用 [SPEC-0813](../archive/specs/0813-actions-release-provenance.md) 的入口。

## 6. 正式候选联合验收

在可读取候选和实际测试提交的可信 checkout 中，用有 Actions 读取权限的 `gh` 核对同一次运行。
PR 实际测试合流须与候选同树。测试与候选提交相同时可省略 `--test-commit`。
若普通主干推送只跑了 Linux，请在 `main` 仍指向该候选时手动触发完整 CI（`workflow_dispatch`），
并核对实际 run 的 `head_sha` 和构建源码等于候选；若已推进，不得静默改用新提交。
定时回归即使为同一 SHA，也不是本联合验收所接受的发布证据。

```sh
python3 scripts/check_release_actions.py \
  --repository Halckon/Koven --run-id "$run_id" --attempt "$run_attempt" \
  --source-commit "$candidate_commit" --test-commit "$tested_commit" \
  --require-v1-capabilities --require-v1-program-sanitizers \
  --require-v1-probe-sanitizers --require-v1-abort-sanitizers
```

四项开关同时启用并通过后，`koven.release.actions-evidence.v1` 回执必须带有 `preview_management_sha256`，
记录每个宿主的版本列表摘要，v1 两份，v2 三份。证据或身份无效退出 1，覆盖不足退出 3。

macOS 和 Linux 的正式验收命令可加 `--stage-dir "$stage_dir"`。输出目录需由本次命令新建，父目录须存在。
验收通过后，`macos/`、`linux/` 分别保存该次核验的原始 tar.gz、同名 SHA-256 文件、
`check_preview_install.py` 和 `preview_manager.py`。选择宿主对应的子目录，使用其中的脚本和归档运行
[独立安装](#2-消费同一运行的包)或[本地版本管理](#4-本地版本管理)命令。
根目录保存 `preview-release.json` 和与 stdout 一致的 `actions-evidence.json`。省略 `--stage-dir` 时只输出回执。
[来源核验](../archive/specs/0813-actions-release-provenance.md) · [正式回执要求](../archive/specs/0750-formal-release-lifecycle-gate.md)

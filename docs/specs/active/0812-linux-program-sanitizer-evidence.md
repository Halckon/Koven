# SPEC-0812：核对 Linux ASan/LSan 的 V1 程序归档

> **性质**：发布证据合同及验收账本 · **状态**：in-progress · **读取时机**：离线复核 Linux ASan/LSan 的原始 V1 程序布局 · **唯一真源**：程序覆盖与 ZIP 绑定

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 6 |
| 基点 | `9ffb63d766cabfa755d38098b565d8d33eedc2f5` |
| 前置 Spec | [0811 正式候选离线证据](0811-offline-release-evidence.md)、[0266 Native sanitizer](../../archive/specs/0266-native-sanitizer-wiring.md) |
| 路线图 | [V3、V6](../../roadmap/by-stage.md#p5-验收与发布) |

## 使用

在 [SPEC-0811](0811-offline-release-evidence.md) 同一候选的身份参数之后启用程序内容核验。
同时要求双宿主完整运行能力时一并保留 `--require-v1-capabilities`。
归档摘要由调用者从可信来源取得，接受裸 SHA-256 或 `sha256:` 前缀。

```sh
python3 scripts/check_release_evidence.py --source-commit "$candidate_commit" \
  --preview-receipt "$release_evidence/preview-release.json" \
  --macos-conformance "$release_evidence/conformance-macos" \
  --linux-conformance "$release_evidence/conformance-linux" \
  --sanitizer-evidence "$release_evidence/native-sanitizers-linux" \
  --require-v1-program-sanitizers \
  --sanitizer-artifact-zip "$artifact_zip" \
  --sanitizer-artifact-sha256 "$trusted_sha256"
```

## 合同

- 从已绑定的候选 Git tree 取得十个程序及其输出 oracle，逐项复核已导出的单文件与项目布局。
  检查源码、项目头、已登记入口、IR witness 与链接输入。每个布局要求 ASan 和 LSan 各退出 0、stdout 精确匹配 oracle、stderr 为空。
- ASan 使用经见证验证的 instrumented IR 目标文件，保留 `detect_leaks=0`、`halt_on_error=1` 和 `exitcode=86`。
  LSan 使用候选原始 IR 与绑定到候选 Git blob 的 worker，保留 `detect_leaks=1` 和 `exitcode=87`。命令路径对应同一个 exporter 根。
- 程序覆盖需要 `compiler-sha.command.json`。其 argv 必须是 `git rev-parse HEAD`，并与 `export-conformance` 记录同一个规范的绝对工作目录。
- 与可信摘要匹配的同一 ZIP 快照须含四项身份文件、checkout 命令、exporter 记录、worker 及已验证布局的同名字节，成员必须为常规文件且唯一。
  完整通过时身份 JSON 增加 `program_sanitizers` 与归档、成员、覆盖摘要。证据无效退出 1，有效但覆盖不足退出 3，失败 stdout 为空。
- 同一次可信 Actions 的来源以及非程序探针、预期 Abort 和 Linux 全矩阵仍有各自的验收。

## 验收

- 旧 0811 命令对同一程序归档参数退出 2。迁移后用 [PR #512 Linux 原始 artifact 15346176537](https://github.com/Halckon/Koven/actions/runs/46348861809/artifacts/15346176537)
  复核 `raii_state_machine` 和 `varint_codec` 共四个布局、八次运行。候选 `cb7950b8dd75fa6ee996cf1b875cd4304dbd4eb8` 的原 ZIP
  SHA-256 为 `b0ed1f69eafd76543097c1357cfc0c0942ae25fdad498c549527222d8f9c2167`，有效覆盖为 2/10 程序、4/20 布局，退出 3。
- 仅向已解包的 LSan 状态追加一个换行，原 ZIP 成员对账以退出 1 拒绝。复用只移除 worker 的 ZIP 及其新摘要，仍以退出 1 拒绝。
  原样的身份模式输出与既有 0811 回执逐字节一致。
- 十程序、二十布局的合成协议夹具同时启用双宿主能力和 Linux 程序覆盖，返回 0；修改单条 LSan stdout 后返回 1。
  以上为历史归档与对照的离线复核。当前本地候选的 rooted exporter 加入原始 `word_count`。
- 固定 Linux x86_64 以同一 exporter 运行 `raii_state_machine`、`varint_codec` 与 `word_count`。
  六个布局的 ASan 与独立 LSan 共十二次执行均退出 0、stdout 匹配、stderr 为空。
  `word_count` 两入口的用户见证位于 `countWords`，本地归档经 155 个成员哈希对账，
  实测覆盖 3/10 程序及 6/20 布局。正式同次 CI 及其余程序的运行待验。

### 主干 260881ea 的原始归档

复核 [GitHub Actions 原件 15809287282](https://github.com/Halckon/Koven/actions/runs/47265260004/artifacts/15809287282)。
原 ZIP 的 SHA-256 为 `9751a324032f0da12fda5d46498db63aa38ddf60fb4d6a6c333f5cd96a1cf9ff`。
归档 checkout 对应完整提交 `260881ead2fe624f974b1b5ba50c328c0be6e472`。
`raii_state_machine` 和 `varint_codec` 各有单文件和项目布局。
四布局的八次 ASan/LSan 运行均退出 0，stdout 与原始 oracle 逐字节一致，stderr 为空。
此正式主干归档的完整程序覆盖为 2/10、布局为 4/20。

### Checkout 命令绑定

- 在候选树 `27c0664eaf7e436ac965486c290bc7df9542a870`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`86839206bf`](https://github.com/Halckon/Koven/commit/86839206bf6b16629a5d39d119d3bffa966ee109) 入库） 上复放 #512 原件。两程序四布局的八次运行
  仍匹配 oracle。联合 Actions 能力和程序模式报告 `148/164` 探针、`2/10` 程序、`4/20` 布局，退出 3。
- 原 ZIP 与解包副本的对照中，父候选对缺失 checkout 命令、近似工作目录、错误 Git 参数或命令字节变化仍报告覆盖不足。
  修订后均退出 1，stdout 为空。参数及目录先于 ZIP 成员核对检查；格式变化或 ZIP 缺失命令文件由成员核对拒绝。
  macOS 的 16 项发布证据 Python 回归通过。本轮仅离线复放既有证据。

### ASan 构建命令的驱动一致性

- 程序证据中的 ASan 插桩、目标文件组装与链接记录使用同一编译驱动。复用 #512 的 Linux 原始归档。
  分别只改 `raii_state_machine-single` 的组装或链接命令所记录的驱动，旧复核仍计入四个有效布局。
  修订后，两项对照分别在组装和链接命令检查中被拒绝。
- 原始 ZIP 与解包记录仍逐字节生成相同的身份回执和程序覆盖诊断，覆盖为 2/10 程序和 4/20 布局。
  验收沿用既有运行回执和本地离线协议测试。

### 核对已登记的程序见证

- 从候选 `0f52a94398a6399cf455166ad5b6441948d51da7` 复用原 `word_count` 的 Linux 两布局记录。
  仅在各布局的元数据把 `countWords` 换成同一份 IR 中同样有 ASan 插桩的 `main`，旧复核仍通过。
  修订后，生产与离线复核使用同一程序方法登记和选择规则，两个布局均拒绝这份见证。
- 正常的两个布局仍与已记录的各 25 个成员摘要逐项相同。普通运行回执覆盖 macOS arm64 和
  Linux x86_64 的单文件及项目入口，各自精确输出原 187 字节。完整同次 CI 证据仍待候选验收。

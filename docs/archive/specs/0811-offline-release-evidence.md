# SPEC-0811：接通正式候选离线证据门禁

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：离线核对双宿主候选与完整 V1 能力 · **唯一真源**：本片的离线证据合同及验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | 6 |
| 基点 | `9ffb63d766cabfa755d38098b565d8d33eedc2f5` |
| 前置 Spec | [0567](../../specs/active/0567-v1-release-evidence.md)、[0805](../../specs/active/0805-preview-offline-verification.md)、[0807](0807-conformance-entry-command-evidence.md)、[0808](0808-conformance-project-transform-evidence.md)、[0809](0809-conformance-abort-oracle.md) |
| 路线图 | [V6](../../roadmap/by-stage.md#p5-验收与发布) |

## 使用

在持有候选和测试提交 Git 对象的可信本地仓库使用。先按 [SPEC-0805](../../specs/active/0805-preview-offline-verification.md) 核验
两宿主 Preview 包和独立消费者回执，保存其 JSON。保留同一次可信 CI 的两宿主 Conformance 产物和 Linux sanitizer 产物。

```sh
python3 scripts/check_release_evidence.py --source-commit "$candidate_commit" \
  --preview-receipt "$release_evidence/preview-release.json" \
  --macos-conformance "$release_evidence/conformance-macos" \
  --linux-conformance "$release_evidence/conformance-linux" \
  --sanitizer-evidence "$release_evidence/native-sanitizers-linux" \
  --require-v1-capabilities
```

## 合同

- 默认身份检查绑定候选提交、Git tree、`Cargo.lock` 与 Preview 回执。Linux sanitizer 的成功 checkout 记录须为候选自身，
  或第二父为候选且 tree 完全相同的测试合流。两份 Conformance 账本须各自对应 `Darwin/arm64`、`Linux/x86_64`，
  记录可唯一解析到该测试提交的 Git 身份，并提供不同的编译器 SHA-256。
- `--require-v1-capabilities` 从候选 Git blob 物化源码、oracle 和基线，复用 Conformance 的完整证据复算及宿主对等门禁。
  两端提交文本可使用不同长度的缩写，前提是已分别唯一解析到同一个完整测试提交。
  复算只接受身份检查时核定的 `results.json` 原始字节。Conformance 的完整验证拒绝账本和逐条原始 `status.json` 中的重复 JSON 字段。
  全部探针和验收程序达标且回归门禁通过才返回成功。
- 成功退出 0，输出 `koven.release.evidence-identity.v1` JSON。证据缺失、身份冲突或复算失败退出 1。
  证据有效且覆盖不足退出 3。两类失败的 stdout 均为空。
- JSON 绑定调用者输入的候选与宿主标识。可信同一 Actions run/attempt、作业及归档的来源核验由正式发布来源门禁负责。
  Linux sanitizer 在默认身份模式提供四项身份文件的摘要。严格程序模式见 [SPEC-0812](0812-linux-program-sanitizer-evidence.md)，其余 V3 覆盖另行验收。

## 验收

- 基点缺少 `check_release_evidence.py`，`--help` 退出 2。迁移后 `--help` 可用，定向 Python 检查覆盖同树合流、
  不同 tree、无关提交、宿主错配、同编译器摘要、候选原始 Git blob、身份后账本字节变化和错误证据结构。
- 从 [PR #512 run 46348861809 attempt 1](https://github.com/Halckon/Koven/actions/runs/46348861809/attempts/1) 冻结的三份原始 ZIP
  重读两宿主运行和 Linux 身份输入，复用已冻结的真实 Preview JSON。候选 `cb7950b8dd75fa6ee996cf1b875cd4304dbd4eb8`、
  同树测试合流 `cc51d607efd7662c88df37d264cd3cb2c4cd8970` 的普通身份 JSON 与既有回执逐字节一致。完整入口退出 3，
  stderr 保留 `probes_cap_passed=148/164 programs_passed=2/10`；仅改一份原始 stdout 的副本后退出 1。
- 本轮执行本机离线检查，正式 V6 发布验证继续依赖指定候选的可信 Actions 来源、Linux V3 覆盖及发行验收。

### Conformance 重复字段对照

- 用 #512 同次两宿主原 ZIP 及固定候选语料复放。仅在 Linux `e01_enum_when_bool_return` 单文件原始状态中加入
  与原 `exit: 0` 矛盾的 `exit: 1`。父候选 `5f880038ac0b04860d9d921d95f7b40519657763` 的 Conformance
  离线比较仍退出 0，严格能力检查仍退出 3。修订后两个入口均退出 1、stdout 为空，诊断定位原始状态和重复字段。
- 仅在 macOS `results.json` 插入与原值冲突的 `schema` 时，旧离线比较仍通过，修订后拒绝。
  未修改的两宿主原件仍报告 `148/164` 探针与 `2/10` 程序。macOS 通过 24 项 Conformance 和 14 项发布证据回归。

### 双宿主提交表示

- #512 同次原始 Conformance、Preview 与 Linux 测试身份归档的发布身份回执逐字节与原件一致。将 macOS 的
  `results.json` 和 `SUMMARY.md` 中的提交改用同一对象的 12 位缩写或全长 Git ID 后，父候选
  `70340f39517dfc7d7c5196099767273581bbdbd0` 的身份核验通过，严格能力入口却误报提交冲突。
  修订后继续复算，并与原件一样退出 3，保留 `148/164` 探针和 `2/10` 程序。声明不同的实际 Git 对象仍退出 1。
- macOS 的 16 项发布证据回归和固定 Linux 的两项定向测试通过。对照覆盖同前缀但不同值、不唯一或无法解析的缩写，
  并验证身份核验后将账本改为同一提交的其他缩写也会被原字节摘要拒绝。

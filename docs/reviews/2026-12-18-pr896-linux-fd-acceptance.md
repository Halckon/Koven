# #896 Linux fd 严格验收（26 个原本 × 双入口）

> **性质**：验收记录，非规范 · **状态**：完成（52/52 通过） · **日期**：2026-12-18 · **基线**：main `d01aad7a5`（含 #896 `de288bb44`） · **读取时机**：核对 #896、[SPEC-0943](../archive/specs/0943-conditional-resource-observation.md)、[SPEC-0935](../archive/specs/0935-enum-payload-consume.md) 与 [SPEC-0927](../archive/specs/0927-net0-socket-owner-adapter.md) 的 Linux 描述符证据时 · **唯一真源**：本页与同名目录下的脚本、逐行结果和语料哈希

日期：2026-12-18（SGT）。结论：**52/52 通过**。每个 socket/accept 描述符代际恰好一次 `close() = 0`，零泄漏，零重复关闭，零 close 失败，无 dup；s3、s4、s5 的关闭次序与源码语义一致；输出全部是成功路径，stderr 为空。

## 输入

- 编译器：main `d01aad7a5`（#918 合并提交，含 #896 `de288bb44`），`cargo build --locked -p lang-cli --bin kovenc`，`kovenc` SHA-256 `8fb40b8533313dc7b45530d8603a24de344b5f309429dc646b518d3ef48dd39b`。
- 语料：SPEC-0943 指定的固定版本 `de181a391` 下 `docs/reviews/2026-12-15-e3-blockers/` 的 27 个 `.ko`，直接 `git show` 取出（blob id 见 [`probes.blob-ids`](2026-12-18-pr896-linux-fd-acceptance/probes.blob-ids)，内容哈希见 [`probes.sha256`](2026-12-18-pr896-linux-fd-acceptance/probes.sha256)）。`pr879-check/a2_when.ko` 与 `pr855-recheck/a2_when.ko` 字节相同（SHA-256 `66cb1686…`），只核身份、不重复执行，余 26 个原本。
- 宿主：Linux 6.18 x86_64，strace 6.8。

## 方法（[`run.sh`](2026-12-18-pr896-linux-fd-acceptance/run.sh)、[`fdgen.py`](2026-12-18-pr896-linux-fd-acceptance/fdgen.py)）

- 单文件：`kovenc build single.ko -o bin`。项目：`src/app/Main.ko` = `package app` + 原文，`project.toml` 同 native_cli 双入口测试，`kovenc build --project project.toml --entry app.main -o bin`。
- 运行：`strace -f -e trace=socket,accept,accept4,close,dup,dup2,dup3,fcntl`。
- 核对（`fdgen.py`）：每次 socket/accept/accept4 成功开一个新代际（同一 fd 号复用时分开计）；每个代际须恰好一次 `close` 返回 0，不得有失败的 close、代际关闭后再 close 同号、dup 复制或 dup2 覆盖。
- 次序：s3/s4/s5 每轮 `run` 的创建顺序为监听器 L（socket）、客户端 C（socket）、服务端 S（accept）。按源码，`run(true)`/`run(false)` 的期望关闭次序为 s3 `C S L`/`S C L`，s4 `C S L`/`S C L`，s5 `L S C`/`S C L`；实测两入口都一致。

## 结果

[`results.txt`](2026-12-18-pr896-linux-fd-acceptance/results.txt) 每行一个程序 × 入口。合计 962 个描述符代际（d0 100 轮占 401 个：201 socket + 200 accept），全部恰好关闭一次。退出码全部 0。

| 程序 | 输出 | 代际 |
|---|---|---|
| d0 | `100` | 401 |
| d1、d2、t1 | `ok` | 3 |
| s1 | `ok` | 14 |
| s2、s6、t2 | `ok` | 4 |
| s3、s4、s5 | `ok`，次序见上 | 6 |
| s8 | `true true ok` | 4 |
| t3 | `ok` | 2 |
| t4 | `ok` | 5 |
| a2_when、x1、x3、x4t | `close ok` | 1 |
| x4、x4w | `close ok after` | 1 |
| x2、x2w | `kept` | 1 |
| a4_cond_close | `closed early end end ok` | 2 |
| v8 | `end end ok` | 2 |
| v11 | 两个回环地址 + `end` ×2 + `ok`（端口每次不同） | 2 |
| y1 | `closed ok` | 2 |

单文件与项目入口结果逐项相同（v11 的端口除外）。

## 最终主干复跑（2026-12-20，main `78c5a6232`）

在 #932、#933 合入后的 main `78c5a6232` 上用同一套脚本与语料复跑，口径不变：

- 编译器：`cargo build --locked -p lang-cli --bin kovenc`，`kovenc` SHA-256 `38ee6392b7d685da5f15483f912ab75c54fe59235db57f2d42ee5b4e687f8d1b`。
- 语料：按 [`probes.blob-ids`](2026-12-18-pr896-linux-fd-acceptance/probes.blob-ids) 从 `de181a391` 取出 27 份，
  [`probes.sha256`](2026-12-18-pr896-linux-fd-acceptance/probes.sha256) 全部一致。
- 宿主：Linux 6.18 x86_64，strace 6.8。

结论：**52/52 通过**，962 个描述符代际各恰好一次 `close() = 0`，零泄漏、零重复关闭、零 close 失败。逐行结果见
[`results-78c5a6232.txt`](2026-12-18-pr896-linux-fd-acceptance/results-78c5a6232.txt)。与 `d01aad7a5` 的
[`results.txt`](2026-12-18-pr896-linux-fd-acceptance/results.txt) 逐项比对，退出码、stdout（v11 的端口除外）、stderr、
代际数、创建种类序列与关闭次序全部相同；s3、s4、s5 的关闭次序仍与源码一致。

## 不在本次范围

macOS `leaks`、双宿主 CI 与 ASan/LSan 不由本次替代；本次只是 #896 PR 描述「合入前仍缺」第 2 项的 Linux 部分。

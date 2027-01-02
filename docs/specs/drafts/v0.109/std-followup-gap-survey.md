# 标准库缺口调研与后续优先级清单（基于 `origin/main` @ `eb62755ab`）

本清单用于规划 `feature/std-followup` 工作树的后续工作，严格排除正在等待 CI 的 PR `#1052`（`integration/std-all` @ `4be5091a7`）已覆盖项，避免冲突与重复开发。

## 1. PR `#1052` 已覆盖项（本分支不重复改动）

- `koven.io.File` / `FileSource` / `FileSink` / `Directory` / `Path`：
  - 文件删除、原子重命名、独占创建（`STD-B1`）
  - 句柄读写/定位与同步（`STD-B2`）
  - 路径规范化与辅助方法（`STD-PATH`）
  - 文件身份/元数据扩展（`STD-ID`）
  - 补充宿主错误原因码（`STD-ERR`）
  - 只读 `FileMapping` 原语（`STD-MAP`，已包含 FIFO 非阻塞打开修复）
  - `readLink` / `createSymbolicLink`（`SYS-OTHER`）
- `koven.io.stdout` / `stderr`：终端检测与 raw mode（`SYS-TERM`）
- `koven.system`：子进程 `Process.status` / `output` / `statusWith` / `outputWith`（`SYS-PROC`，已包含关闭标准流 fd 提升与 `file_actions` 返回值检查）

## 2. 已明确延后的宿主能力

以下能力不在当前 STD 批次实现，保持文档边界：

- `STD-MAP` 的 `SIGBUS` 恢复语义（按未受控宿主行为处理）。
- POSIX 文件权限 / `umask` 管理接口。
- 异步 POSIX 信号处理。

## 3. `origin/main` 现有模块盘点与高优先级缺口（与 `#1052` 正交）

### P1 · `koven.time`（零宿主 ABI 改动，收益高）

现状（`crates/lang-std/koven/time/time.ko`，126 行）：
- 已有：`Duration`（`plus`/`minus`/`compareTo`/`isNegative`/`inWhole*`/`absoluteValue`、数值扩展属性）、`TimeMark`、`markNow`、`measureTime`、`Instant`（`epochSeconds`、`nanosecondsOfSecond`）、`systemNow`、`sleep`。
- 缺口：
  - `Duration` 缺少 `isZero()`、`isPositive()`、`negate()`（取反）及 `ZERO` 常量。
  - `Instant` 缺少 `compareTo(other: Instant)`、`plus(duration: Duration)`、`minus(duration: Duration)`、`durationSince(earlier: Instant)`（注意纳秒进位/借位归一化与负时间戳边界）。
  - 缺少独立的 `koven.time` 边界测试文件（目前仅 `time_and_math_props.rs` 覆盖少量属性测试）。

### P2 · `koven.text`（零宿主 ABI 改动）

现状（`crates/lang-std/koven/text/text.ko`，403 行）：
- 已有：`TextError`、`decodeUtf8`、`ParseError`、`parseInt`、`parseLong`、`StringBuilder`、`buildString`。
- 建议核查并按需补齐：
  - `StringBuilder` 的常见便捷方法（如长度/清空/容量提示）与多字节 UTF-8 回归。
  - 无宿主依赖的文本解析边界（如 `parseInt`/`parseLong` 的 `MIN`/`MAX`、前导符号、空白与溢出用例）。

### P3 · `koven.net` 边界审计（无新功能，只补覆盖）

现状（`crates/lang-std/koven/net/net.ko`，1132 行，NET0–NET3 已较为完整）：
- 已有：TCP/UDP、已连接 UDP、半开区间读写、`SocketAddr.resolve`、`V6Scoped`、每次调用超时（含 `net_timeout` / `net_resolve_timeout_faults` / `*_leaks.rs`）。
- 建议：
  - 检查 `net.ko` 超过 1000 行的可读性（必要时仅做内部注释/文档检查，不轻动已稳定 ABI）。
  - 核对超时、IPv6 scope、区间越界等错误路径的契约一致性。

### P4 · `koven.collections` 与 `koven.algorithms` 盘点

- `collections.ko`（1611 行）已包含 `UnionFind`、`Deque`、`MinHeap`、`MaxHeap`、`BitSet`、`RingBuffer`、`Stack`、`Queue`、`HashSet`、`Counter`、`TreeSet`、`TreeMap`、`Trie`。
- 注意：已有独立工作树 `feature/ds-audit-perf` 负责数据结构审计与性能，本分支不介入。

## 4. 下一步执行顺序

1. 本次已完成缺口调研文档（`std-followup-gap-survey.md`）。
2. 下一步优先落地 **P1 · `koven.time`**：补齐 `Duration` 与 `Instant` 的纯 Koven 运算方法（含进位/借位归一化）及独立原生测试 `time_ops.rs`（零宿主 ABI 改动，可独立提 PR）。
3. 随后视 PR `#1052` 合入进度，决定继续 **P2 · `koven.text`** 或同步 rebase 后跟进 `io` 后续项。

# 标准库缺口调研与后续优先级清单（基于 `origin/main` @ `eb62755ab`）

> **性质**：调研与审计记录 · **状态**：draft · **读取时机**：规划或评审 v0.109 之后与 PR `#1052` 正交的标准库增量时 · **唯一真源**：本页（实现合同以 [Guide 13](../../../guide/13-program-runtime-standard-library.md) 为准）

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

### P1 · `koven.time`（零宿主 ABI 改动，已完成 @ `8f3228e0f`）

现状（`crates/lang-std/koven/time/time.ko`）：
- 已有：`Duration`（`plus`/`minus`/`compareTo`/`isNegative`/`inWhole*`/`absoluteValue`、数值扩展属性）、`TimeMark`、`markNow`、`measureTime`、`Instant`（`epochSeconds`、`nanosecondsOfSecond`）、`systemNow`、`sleep`。
- 已完成：
  - 新增 `Duration.{isZero, isPositive, negate}`。
  - 新增私有 `shiftInstant` 与 `Instant.{compareTo, plus, minus, durationSince}`。
  - 新增独立原生测试 `crates/lang-cli/tests/native_cli/time_ops.rs`（`time_ops` 2/2 通过、`time_and_math_props` 5/5 通过）。

### P2 · `koven.text`（零宿主 ABI 改动，已完成 @ `f02fde605`）

现状（`crates/lang-std/koven/text/text.ko`）：
- 已有：`TextError`、`decodeUtf8`、`ParseError`、`parseInt`、`parseLong`、`StringBuilder`、`buildString`。
- 已完成：
  - 新增 `StringBuilder.{append(Boolean), appendLine(), appendLine(text), isEmpty(), isNotEmpty()}`（未重复定义 `koven.builtin/members.ko` 中已有的 `String.isEmpty()`）。
  - 新增独立原生测试 `crates/lang-cli/tests/native_cli/text_ops.rs`（`text_ops` 2/2 通过、`text_bytes::public_parse_long` 1/1 通过）。

### P3 · `koven.net` 边界审计（无新功能，已审计完成）

现状（`crates/lang-std/koven/net/net.ko`，1132 行，NET0–NET3 已较为完整）：
- 已有：TCP/UDP、已连接 UDP、半开区间读写、`SocketAddr.resolve`、`V6Scoped`、每次调用超时（含 `net_timeout` / `net_resolve_timeout_faults` / `*_leaks.rs`）。
- 审计结论（未发现需要修改稳定 ABI 的缺陷）：
  - **CI 行数门禁**：`scripts/check_rust_sizes.py` 仅检查 `.rs` 文件，`net.ko`（1132 行）不触发行数门禁，暂不拆分以免扰动已稳定模块。
  - **校验顺序一致**：
    - `netResolveAll` / `netTimedResolve`：`netHostRejection(host)` → `netTimedDeadline(timeoutNanos)` → 宿主调用。
    - `TcpListener.bind` / `TcpStream.connect` / `netTimedConnect` / `UdpSocket.bind`：`netScopeRejection(addr.ip)` →（timed 含 `netTimedDeadline`）→ 宿主调用。
    - `ConnectedUdpSocket.connect`：`peer.port == 0` → `netScopeRejection(peer.ip)` → 宿主调用。
    - `netSendDatagramRange` / `netTimedSendDatagram`：`netRangeValid` → `netDatagramRejection`（port 0、scope、family）→（timed 含 `netTimedDeadline`）→ 宿主调用。
    - `netTimedReadRangeInto` / `netTimedWriteRangeOnce` / `netTimedWriteRangeEvery`：`netRangeValid` → 空区间短路返回 `Ok(0)`/`Ok(())` → `netTimedDeadline` → 宿主调用。
    - `netTimedSendConnected`：`netRangeValid` → `netTimedDeadline` → 宿主调用（空区间不短路，允许发送 0 字节数据报）。
    - `netReceiveDatagram` / `netTimedReceiveDatagram`：`buffer.size == 0` →（timed 含 `netTimedDeadline`）→ 宿主调用。
    - `netTimedConnectHost`：`netHostRejection` → `netTimedDeadline` → `netResolveAllTimed` → 每次尝试前检查 `now >= deadline`。
  - **边界细节记录（无行为错误）**：
    1. `TcpStream.connectHost` / `netTimedConnectHost`：在 `addrs.size >= 1` 时默认 `var fd = -6L`（Other）不可达；若 `resolve` 返回无 scope 的 link-local 地址，会在不调用宿主的情况下记录 `fd = -1L`（`InvalidInput`）。
    2. `netTimedConnectHost`：`val attempt = now + share` 因 `now < deadline`、`share <= deadline - now` 且 `deadline` 饱和于 `i64::MAX`，不会溢出。
    3. 非 timed 读写辅助（`netReadInto` / `netWriteOnce` / `netWriteEvery`）将空数组短路交给运行时处理，timed 版本则在 Koven 层提前返回 `Ok(0)`/`Ok(())`。
    4. `netTimedDeadline(timeoutNanos)`：统一在 `timeoutNanos <= 0L` 时返回 `-11L`（`TimedOut`）。
  - **基线验证**：`cargo test -p lang-cli --test native_cli net_values --offline` **3/3 通过**（`net_timeout` 因沙盒禁用 loopback 绑定/连接未在此环境重跑）。

### P4 · `koven.math`（零宿主 ABI 改动，已完成 @ `bdc2a1475`）

- 新增 `clamp(value, minValue, maxValue)`（`Int` / `Long` / `Float` / `Double`），`minValue > maxValue` 时显式 `error("clamp: minValue > maxValue")`，浮点 `NaN` 自然保留。
- 新增 `crates/lang-cli/tests/native_cli/math_ops.rs`（`math_ops` 1/1 通过）。

### P5 · `koven.test`（零宿主 ABI 改动，已完成 @ `a48ed783b`）

- 新增 `assertNotEquals`（`Int` / `String` / `Long` / `Boolean` / `Char`）、`assertTrue(condition)`、`assertFalse(condition)` 及泛型 `assertNotEqualValues<T : Equatable>`。
- 按仓库约定在 `crates/lang-cli/tests/project_cli/test_roots.rs` 补充通过与 `SIGABRT` 失败消息断言（`not_equals_and_default_bool_assertions_cover_pass_and_failure_messages` 1/1 通过）。

### 其余模块审计结论（无待修缺陷，零代码改动）

- **`koven.math.big`（`crates/lang-std/koven/math/big.ko`）**：
  - `math_big` 原生测试 **7/7 通过**。
  - `BigInt.toLongExact()` 使用负累加器避免 `Long.MIN_VALUE` 溢出；`magDivRemLong` 中 `qhat * vNext`、`rhat * 10^8 + u[j+n-2]` 及 `qhat * v[i] + carry` 均 `< 10^16 < i64::MAX`，无溢出风险；`BigInt.parse("-0")` 与 `BigDecimal.parse("-0.00")` 均正确归零且不带负号。
  - **两处语义/契约说明**：
    1. **显式合同统一**：`scale > maxScale()` 时，`BigDecimal.parse` 已统一改为返回 `Err(MathError.InvalidScale)`（原返回 `MathError.LimitExceeded`），与 `fromParts` / `rescale` / `divide` 一致，并补充 100000 / 100001 位小数边界测试。
    2. `BigDecimal` 是 `(negative, limbs, decimals)` `value class`，结构相等 `==` 会区分 `1.0` 与 `1.00`，数值相等需使用 `compareTo`（与 Java `BigDecimal.equals` vs `compareTo` 一致）。
- **`koven.concurrent`（`concurrent.ko`）**：12 行薄包装，导出 `thread` / `Channel` / `channel`，依赖编译器内建原语，无独立逻辑问题。
- **`koven.builtin/members.ko`**：包含 `String.length` / `isEmpty`、`IntRange`/`LongRange.size`、`removeAtOrNull`/`removeFirstOrNull`/`removeLastOrNull`、`tryInsertAt`、`swapOrNull`，边界检查一致。
- **`koven.core`（`display.ko` / `pair.ko` / `result.ko`）与 `koven.prelude`（`prelude.ko`）**：仅包含编译器绑定的核心接口/类型声明与 bootstrap 入口，无缺口。

### P6 · `koven.collections` 与 `koven.algorithms` 盘点

- `collections.ko`（1611 行）已包含 `UnionFind`、`Deque`、`MinHeap`、`MaxHeap`、`BitSet`、`RingBuffer`、`Stack`、`Queue`、`HashSet`、`Counter`、`TreeSet`、`TreeMap`、`Trie`。
- 注意：已有独立工作树 `feature/ds-audit-perf` 负责数据结构审计与性能，本分支不介入。

## 4. 批次状态与后续步骤

1. `c7e5c02b7`：完成缺口调研文档（`std-followup-gap-survey.md`）。
2. `8f3228e0f`：完成 **P1 · `koven.time`**（`Duration`/`Instant` 运算与 `time_ops.rs`）。
3. `f02fde605`：完成 **P2 · `koven.text`**（`StringBuilder` 便捷方法与 `text_ops.rs`）。
4. `868330faa`：完成 **P3 · `koven.net` 边界审计**记录。
5. `bdc2a1475`：完成 **P4 · `koven.math`**（`clamp` 与 `math_ops.rs`）。
6. `a48ed783b`：完成 **P5 · `koven.test`**（`assertNotEquals` / `assertNotEqualValues` / 默认布尔断言与 `test_roots.rs`）。
7. 本次提交：补齐 `koven.math.big`、`koven.concurrent`、`koven.builtin`、`koven.core`、`koven.prelude` 审计记录。
8. 后续待 PR `#1052` 合入 `main` 后，rebase `feature/std-followup` 到最新 `main`，再统一提 PR。

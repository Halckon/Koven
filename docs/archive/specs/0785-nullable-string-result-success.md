# SPEC-0785：Result 可空 String 成功值的传播

> **性质**：交付合同及验收账本 · **状态**：done · **读取时机**：维护 `Result<String?, String>` 的后缀传播 · **唯一真源**：本片范围及验收回执

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `6f8e407fffc4ead97106cdf3a28508b1d9217300` 的 v1 合流候选 |
| 所属 Phase | 2，经既有 Phase 3、4 和原生入口核验 |
| 路线图 | [N08](../../roadmap/by-stage.md#p2-补齐现有-guide-能力) |
| 前置 Spec | [SPEC-0368](../../specs/active/0368-text-byte-foundation.md)、[SPEC-0781](0781-nullable-unit-result-success.md) |
| 语言规范 | [Guide 09](../../guide/09-nullability-errors.md#resultt-e-与-postfix-) |

## 合同

N08 的专用描述符接受内建 `Result<String?, String>` 的成功载荷。
`Ok(null)` 和 `Ok` 的动态自有字符串分别保留可空表示和唯一所有权。
同载体的 `Err` 沿原载体返回。异载体按原错误身份转移动态 `String`，
使用目标载体的 `Err` 返回。两者沿同一个提前返回点清理当前作用域。
本片验证后缀传播，L6 公共 I/O 的类型和入口继续按其合同验收。

## 验收

| 验收项 | 实际结果 |
|---|---|
| 冻结 Mac 基线 | 无后缀的同型载体构造及运行通过。最小 `val payload = produce()?` 和动态组合在两入口报 L0165。30 条基线回执 SHA-256 为 `e825060aa35805e5cd7cf661a6da4ba1b66f86d814ea15dd7d70a030c67d550c`。 |
| Phase 2、3 | 动态组合查询三个已验证描述符，成功类型为 MoveOnly `String?`，错误类型为 `String`。同载体和异载体的临时操作数各在退出点登记一次原作用域 Guard 析构。具名已消费载体的退出点无重复析构。事实回执 SHA-256 为 `8d8fc8c9e1b4ad7d7d3ce62a5ee90144acc0df9113c440ac8aa0bf9c162a7f1c`。 |
| macOS 原生 | `nullable_string_result_propagation_transfers_each_owned_payload_once` 通过。单文件和项目入口核对三态、操作数单次求值、原错误文本、正常继续及各路一次 Guard 析构；30 条 CLI 回执 SHA-256 为 `878d21f2fc1e396f53fa2664143132d5ada888888cb59362c68e046bfc4e40d6`。L0084 和 L0085 保持。 |
| 所有权负例 | 后缀成功后重用源载体、交付成功载荷后再次移动到 `Ok`，两入口的 check、build、run 均报 L0131 并定位首次移动。12 条回执 SHA-256 为 `b9fa79dc279657b5b0120eb20957e0a9e3d88bb9c88d712676a13c861a389481`。 |
| 固定 Linux | 联合候选待验。 |
| 正式 CI | 正式双宿主 CI 待验。 |

## 当前候选验证

当前固定 Linux 的同源样例在基线两入口报 L0165。当前候选双入口原生通过，
动态成功值和错误值分别沿同／异载体保持，退出清理各一次。异错误类型保持 L0084，
具名源载体和成功载荷的重复移动各保持 L0131，两入口均拒绝。

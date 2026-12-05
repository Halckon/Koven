# SPEC-0681：Box.value 的只读前端投影

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：核对内建 Box 载荷的前端事实 · **唯一真源**：本片范围及验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 基点 | `7af9d2a828535a4f8a2a589b580b6a7d88ea18a1`，复用既有 SPEC-0681 实现 |
| 所属 Phase | 2、3 |
| 路线图 | [N07](../../roadmap/by-stage.md#p2-补齐现有-guide-能力)、[L8](../../roadmap/by-stage.md#p3-语言增量) |
| 语言规范 | [Guide 11](../../guide/11-copyability-layout-construction.md) |

## 交付范围

Phase 2 从可信内建 Box 身份识别 `.value`，发布源限定接收者、精确载荷类型及只读 place。
Phase 3 的同步共享调用绑定实际 Box 所有者；临时 Box 在该调用返回时关闭借用并清理。
Copyable 载荷可复制使用。MoveOnly 载荷继续由 Box 持有，移动、写入、Inout 及不符合来源的借用返回受现有诊断约束。
原生载荷地址的复制和同步借用由 [SPEC-0685](0685-box-native-payload.md) 承接。

## 验收

- 上一候选在 macOS arm64 和固定 Linux x86_64 读取同一份原始 `expr_eval`、`p21_box_enum`、`dag_refcount`。
  单文件和项目的 `check` 均退出 0，`run` 均在 Phase 4 首报 `BE:UnsupportedNode`。原始源码和目标 stdout 保留。
- 同形历史对照将原生剩余边界定位为借用 MoveOnly 枚举的判别及活动载荷读取，归 N02/E3。
  叠加 0685 后，两宿主重新验收三个原样输入，仍为 `check` 成功、`run` 在 Phase 4 拒绝。

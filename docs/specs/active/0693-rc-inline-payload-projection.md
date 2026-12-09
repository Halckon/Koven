# SPEC-0693：Rc 内联资源载荷的共享字段读取

> **性质**：阶段 4 交付契约 · **状态**：in-progress · **读取时机**：核对 Rc 内联载荷的共享投影 · **唯一真源**：本片范围和验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 基点 | `daba738598543b0cc73c55497c2d9963d08c7cbd` 上的 SPEC-0692 合流 |
| 所属 Phase | 4 |
| 路线图 | [N07](../../roadmap/by-stage.md#p2-补齐现有-guide-能力) |
| 原始验收 | [dag_refcount](../../../conformance/programs/dag_refcount/main.ko) |
| 现行语义 | [Guide 13](../../guide/13-program-runtime-standard-library.md)、[ADR-0015](../../adr/accepted/0015-shared-owner-runtime-abi.md) |

## 范围与实现

补齐具名 `Rc<T>` 与 Borrow receiver 的 `Rc<T>` 字段经 `.value` 共享读取的缺口。
本片覆盖非泛型 MoveOnly 值类载荷中的资源类字段，读出资源字段内的 String。
现行阶段 3 所有权规则、借用 MoveOnly 枚举分支与旧 `dag_refcount` oracle 沿用原合同。

Refine 以实际 Rc 操作描述符、`BorrowPayload` 和接收者类型确认准入。对 Rc 字段投影直接检查已验
描述符的载荷和字段身份，每层只解析一次其借用来源。具名 owner 经
`SharedPayloadPlace` 建立共享 loan，Borrow receiver 的 Rc 字段经已有
`SharedHeapFieldLoan` 运输原句柄，`SharedPayloadLoan` 保留该父 loan。两路都经
`SharedFieldLoan` 投影到内联资源字段，再读资源类的 String 字段。读取后的子 loan
先于父 loan 结束，载荷析构由既有最后强引用释放路径负责。

## 验收

- [验收源码](../../../crates/lang-codegen/tests/fixtures/readonly_methods/rc_inline_payload.ko) 交替读取
  具名根及两个共享边，四次打印相同的 UTF-8 字节。最后一个强引用离开作用域时打印一次
  资源析构，调用者随后继续打印。
- 在单文件和项目入口遍历 16 层嵌套 Rc 字段，末端准确打印原 UTF-8 字节，随后析构一次。
- SSA 断言具名根确实来自本次 Rc 分配，Borrow 分支确实从接收者参数的 Rc 字段借入，并核验 LLVM。
- 从同一非泛型值类载荷中的 MoveOnly 字段发生移动及 Inout 时，公开 `check` 返回
  `L0132` 与 `L0134`。
- 原程序的 `describeHolder` 借用 MoveOnly 枚举及其活动载荷仍是独立验收前置。

## 历史验收

macOS arm64 的 `lang-cli` 原生 `readonly_methods::` 测试 14/14 通过，
`lang-codegen` 的 `ssa::unit_lower_string_tests::` 测试 12/12 通过，覆盖实际父借用和 LLVM 核验。
具名内联载荷与 Borrow receiver 内联载荷的原样缩减各通过单文件及项目入口，
四次运行的退出码及输出字节均与预期一致。回执 SHA-256 为
`938ab73dd99b56edd6247a9da2cdc5c5a8d97c6457e7835fe53caa2d6aeeb2af`。
固定 Linux x86_64 的直接读取、嵌套读取和禁止 move／inout 的三项定向测试通过。
测试日志 SHA-256 为 `cf7bedb55372a6f4a9bccf49dc2c9e1204991aaa83856918b192921cbece072f`。
原始 `dag_refcount` 在公开单文件入口通过 `check`，原生仍返回 `UnsupportedNode`。
保留字符串拼接及 `describe()` 返回值的 `dag-shared-only` 较长缩减在两个公开入口
仍返回 `UnsupportedNode`，该缩减另有历史 SPEC-0698 的阶段 3 实验。

## 重放验收

以合流源码树 `47568ec8eee876a339c296f255e7ad7588fddaef`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`86839206bf`](https://github.com/Halckon/Koven/commit/86839206bf6b16629a5d39d119d3bffa966ee109) 入库） 为父，仅重放两处阶段 4 准入及定向测试。
本地合流候选的两宿主原生回归各通过 12 项。Rc 投影覆盖具名 owner、Borrow receiver、
16 层嵌套读取、确定性析构、禁止移出和独占借用。macOS 复跑原始 `dag_refcount`，两入口
均通过 `check`，原生降级仍报 `UnsupportedNode`。整程序登记及原始输出 oracle 保留。 macOS 定向 SSA/LLVM 验收核对具名 owner 与父 loan 的确切来源。

# SPEC-0701：Box 拆箱的原生所有权转移

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护内建 Box 原生拆箱 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 基点 | `ccee705cd4487a16032a23cc0b15f27ca74f362c` 上的联合树 `32464cfbe84cb86f7d94c2c81052068a7aa88aa0`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`86839206bf`](https://github.com/Halckon/Koven/commit/86839206bf6b16629a5d39d119d3bffa966ee109) 入库） |
| 所属 Phase | 4 |
| 路线图 | [N07、L8](../../roadmap/by-area.md) |
| 前置 Spec | [SPEC-0685](0685-box-native-payload.md)、[SPEC-0689](0689-box-unbox-ownership.md) |
| 语言规范 | [Guide 11](../../guide/11-copyability-layout-construction.md#内建-box-身份与实参边界)、[ADR-0008](../../adr/accepted/0008-internal-value-and-allocation-abi.md) |

## 交付范围

从已检查的源码调用和按值交付事实恢复真实 receiver，覆盖非空具名 whole-root、own 形参与自有
临时 Box。receiver 只求值一次。SSA 用具体 intrinsic 类型规划认证 Box，核对可用的 owning value
和实际载荷类型。消费后旧载荷 place 失效，外壳不能登记名义 deinit。LLVM 先取出完整载荷，只
释放外壳。MoveOnly 载荷和子 owner 随结果转移到现有值交付及清理路径。

## 验收

- 旧 macOS 候选通过 7 项 `box_unbox` 定向，覆盖同形普通类拒绝、精确载荷、活跃借用、
  消费后 place 失效、外壳析构限制、闭包捕获来源及真正的原生指针释放顺序。
- 旧候选原生释放计数覆盖临时 Copyable Point、具名 Box 交给 own 形参、MoveOnly Guard 转移和
  递归枚举子 Box。早期失败与修订结果各有记录。固定 Linux 修订后通过 32 条公开命令，
  丢弃拆箱载荷后只析构一次。macOS 和 Linux 对同一批公开用例的输出、状态和源码身份相符。
- 当前本地候选在 macOS arm64 与固定 Linux x86_64 各通过八项回归，覆盖上述 SSA 边界及
  非零载荷的原生释放顺序。零大小载荷的 LLVM 降级复用目标尺寸，生成空值并且只释放一次外壳。
  新增回归直接接收 owning Box，验证当前模块无需分配或读零字节内存。零布局的公开源码仍有
  上游降级边界。正式双宿主 CI 待验。由判空证明收窄的可空具名根留待 NullableTake 交接。
  借入 MoveOnly 枚举判别、直接 String 字段打印继续按各自后端边界验收。

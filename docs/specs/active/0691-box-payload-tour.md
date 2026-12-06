# SPEC-0691：Box 载荷读取与共享借用教程

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护 Box 载荷读取的公开教程时 · **唯一真源**：这组教程验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 6 |
| 基点 | `6d8c6ed6d25070d8312aa1b9767922661730921a` 的 v1 合流候选 |
| 路线图 | V5 |
| 前置 Spec | [SPEC-0685](0685-box-native-payload.md) |
| 示例 | [box-payload](../../tutorials/koven-tour.md#box-payload) |

## 交付

示例先从自有 Box 复制 `Reading`，再把含 String 的 `Label` 从另一个 Box 两次借给同步函数。
最后读取独立的 `Reading` 副本。源码只保留在教程的具名代码块，`examples.json` 登记完整的公开
CLI 字节输出。该示例增加一组执行合同。当前总计与其他例子见[教程入口](../../tutorials/README.md)。

## 验收

- 复用 macOS arm64 的 0685 编译器和固定 Linux x86_64 镜像中的 0688 合流编译器。
  两端的单文件和项目各执行 build、直接运行生成产物和 `kovenc run`，共 12 条真实命令。
  项目使用同一教程代码加 `package app` 和标准 manifest。四组模式的 stdout 和 stderr 均
  与教程合同逐字节一致，源码及项目包装哈希一致。仓外回执 SHA-256 为
  `eb007a1305f44b17fd419793c91719aba48d8f1243168da10c68140fb239af22`。
- 当前候选复用固定 Linux x86_64 编译器，单文件与项目各通过三条普通命令。
  与范围示例共用回执 SHA-256 为 `2b9b79d588e99e3502261383341226f20cd90808dd9bb43362d24f9c031b1264`。
- 教程合同自测通过 13 项。正式双宿主 CI 待验。

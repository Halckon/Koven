# koven.concurrent 线程表面

> **性质**：实现事实 · **状态**：current · **读取时机**：修改 `koven.concurrent` 名称、`Thread<T>` 类型身份或 `thread`/`join` 检查时 · **唯一真源**：frontend 名称/类型检查代码与测试

语言规则见 [Guide 13 受限线程](../guide/13-program-runtime-standard-library.md#线程channel-与-move-closure)；
长期决策见 [ADR-0045](../adr/accepted/0045-thread-entry-contract.md)；交付见 [SPEC-0915](../specs/active/0915-thread-frontend.md)。

- **名称**：`Thread` 与 spawn 原语 `concurrentThreadSpawn` 是不进入全局查找的隐藏外部符号。宿主授权的
  `koven/concurrent/concurrent.ko`（按实际 `SourceId`）所在 package 经 exact、wildcard 或同 package 查找导出
  `Thread`（`names/export.rs`）：同 package 内导出优先、同名源码顶层声明报 L0150；其余文件按
  automatic/exact 声明 → exact 导出 → wildcard 查找，exact 冲突报 L0150、wildcard 歧义报 L0151，都在内建
  环境之前。原语只在该源内解析。未授权的同名 package 不获得导出。
- **thread**：授权源以普通泛型签名声明 `thread`；推导与 `Transferable` 上界复用泛型调用路径。unit 调用候选只对
  授权源中的这一声明给第 0 形参加跨线程 effect，L0139 复用既有 capture 检查。
- **Thread<T>**：`IntrinsicTypeConstructor::Thread`，MoveOnly、不可转移、确定不满足 Equatable，资源分类见
  [资源生命周期](resource-deinit.md)。`join()` 由 `thread_join_receivers` 发布按值消费的接收者，最终准入与所有权
  合同复用 `Box.unbox` 的接收者路径。
- **未接通**：线程 lowering、运行时与 channel（ADR-0045 切片 2、3）。使用 `thread` 的程序在原生构建时返回结构化
  不支持错误；未调用的泛型 `thread` 不被实例化，不影响其他程序。

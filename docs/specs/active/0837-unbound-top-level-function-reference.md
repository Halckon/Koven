# SPEC-0837：无接收者的顶层普通函数引用

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护 `::name` 的选择、来源与调用时 · **唯一真源**：本实施验收，语言语义以 Guide 为准

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2、3、4 |
| 前置 Spec | [SPEC-0364](../../archive/specs/0364-refine-closures.md)、[SPEC-0370](../../archive/specs/0370-refine-lambda-bodies.md) |
| 路线图 | [N04](../../roadmap/by-stage.md#p2-补齐现有-guide-能力) |
| 语言规范 | [Guide 07 顶层函数引用](../../guide/07-calls-lambdas-closures.md#顶层函数引用) |

## 实施

名称解析沿用已有引用的 Identifier 绑定。Phase 2 在该绑定直接指向唯一可见、有函数体的
非泛型顶层普通函数时交付目标与完整普通函数类型。Phase 3 将来源接入既有具名函数事实。
Phase 4 复用同一无捕获函数地址、callable view 和调用结束清理路径。通过普通函数值调用时
保留参数模式与间接调用实参合同。

## 验收

- 原 `q03_fn_ref` 与原 `query_pipeline` 的冻结前端回执先在 `::inc` 和 `::isHigh` 报 L0165。
  当前具名函数同步回调与零捕获 lambda 局部间接调用有双入口通过对照。
- 原 q03 单文件和项目要求退出 0、stdout 与原预期相同、stderr 空。原 query 保留所有
  其他捕获和闭包代码，用同一候选观察整程序的原预期或下一实际阻塞。
- 对照唯一目标、名称遮蔽、无隐式重载选择和已启用的参数模式。正式双宿主 CI 与
  sanitizer 随完整候选验收。

## 本地双宿主回执

macOS arm64 与固定 Linux x86_64 各通过 7 项定向原生测试，覆盖局部调用、借出回调、
函数指针工厂返回、`inout`、立即调用、实参提前返回和仍保留的非法目标。原
`q03_fn_ref` 的两个入口输出原预期 `fnref\n`。原 `query_pipeline` 两入口通过
`check`，原生执行报 `UnsupportedNode`。macOS 缩小对照在单独的 Double 插值复现
该错误，前置的泛型聚合和接口委托对照可执行。

正式候选 CI 与 sanitizer 待验。

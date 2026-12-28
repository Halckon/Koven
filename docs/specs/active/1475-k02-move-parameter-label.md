# SPEC-1475：K02 直线整值移出诊断的实参与形参归属

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P3-1475` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 用户批准持续并行推进 V2 接管，主干基点 `45004efc1`，复用已推送的 `8a8bb0ecf` |
| 前置 Spec | [SPEC-1417](../../archive/specs/1417-k02-independent-equivalence.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

对单块直接调用的整根名称实参，以同轮 Phase 2 已选形参核对 L0131 的声明标签，保留跨文件身份。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 核对同型形参和具名实参、缺失或错挂形参、同坐标异源及非调用反例。保留历史移动点顺序和通用影子行为。
- [ ] 核对合并候选的适用 CI 及独立门禁。

## 定向验证

[双文件负控](../../../crates/lang-frontend/src/ownership_checking/kernel_projection/shadow/k02/parameter_tests.rs)
保持诊断码、主位置、历史移动点与错误总数不变。原对照把同型形参错挂判为三条诊断一致。
现按同轮 Phase 2 选中的声明及实参映射确定预期，在筛同源与去重前保留第二个标签的角色和文件身份。
倒序具名与位置调用选中不同形参。更换同型形参、换成同坐标的另一文件、删去、重复、颠倒或改变标签角色均会产生分歧。

独立复审指出共享与独占借入也会引用形参。新增反例复现两处漏报和首条差异序号错误，
现逐条先核历史移动点再核形参，第二条缺失历史来源不能掩盖第一条错挂形参。
原样本扩至五条 L0131，包含一个仅有历史标签的局部整根转移。无映射的局部转移沿用历史位置核对，
不推断是否应有其他标签。成员、函数值、复合实参、多块和闭包不据此声称形参等价。

运行 `cargo test --offline --locked -p lang-frontend --lib ownership_checking::kernel_projection::shadow::`，
通用与 K02 模块 27 项通过。另跑 `--test ownership_k02_shadow_contract`，15 项通过。

前端库和合同目标的 Clippy、格式检查通过。重建 `kovenc`，复用原 `lang-lsp` 对照组，
在[双入口脚本](../../../scripts/check_ownership_k02_entries.py)只运行受影响的拒绝单元与两项跨文件编辑。
单文件关闭、开启、再关闭影子时均为 3 条正式诊断。普通项目为 1/2/1/0，倒序具名项目为
2/2/2/2/2/0/0。形参标签随被调方声明移动并在关闭覆盖后恢复。未切换生产权限或重复执行全量测试。

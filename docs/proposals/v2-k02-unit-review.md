# K02 单元级准入与回退评审

> **性质**：非规范评审方案 · **状态**：未启用 · **读取时机**：决定 K02 是否具备生产试点条件时 · **唯一真源**：本页维护候选范围和窗口 6 的归因，生产权威见 [ADR-0048](../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md)

## 结论

保留旧判定。窗口 6 的两笔修复均不能归入 K02 的可确认节省。
按下述单元边界收窄后，当前接受样本只有四个函数，其中没有一次正式拒绝。
这能检验清理一致性，不能证明诊断切换有收益。建议在出现可明确替代的真实修复后再复核
[K01 与后续阶段](v2-kernel-roadmap.md)，保留 [ADR-0050](../adr/proposed/0050-lang-frontend-kernel-production-takeover.md) 的提案状态。

## 原始清单与候选边界

原七条必测与五条排除继续逐条核对。拒绝单元中 `take` 缺少正式 UnitDrops 的结论不变。
混合、拒绝、缺证或不一致时，保留整个原始产物，不发布部分替换的事实。

| 单元或变异 | 离线判定 | 证据边界 |
|---|---|---|
| 固定 accepted.ko | 四条均可核对 | 逐声明核对身份、状态、交付和清理，保留无剩余义务的初始化记录 |
| rejected.ko | 整份沿用前端 | 三条 L0131 保留原序与来源，验证失败。错误恢复的绑定与实参合同仍可查 |
| 只在最后一个函数产生错误 | 整份沿用前端 | 即使影子漏掉错误行，也不能采用已同意的前缀 |
| 加入字段访问，五行均一致 | 整份沿用前端 | 对照范围宽于拟准入范围 |
| 换轮、缺行、换序、内核异常或结果差异 | 整份沿用前端 | 同一类型检查产物也可多次运行所有权检查，逐行绑定产生该行的分析 |

[离线判定](../../scripts/loan_kernel/phase2_replay/tests/k02_cases/unit_review.rs)限于原有清单和单文件测试。
[进程核验](../../scripts/check_ownership_k02_entries.py)在相同输入上切换 CLI 影子开关，
LSP 维持原检查器。两端与原文定位三方核对。未在生产入口切换或回滚，未从原门禁移除拒绝单元。

## 额外反例的用途

[三步矩阵](../../scripts/loan_kernel/phase2_replay/tests/k02_cases/sequence.rs)检查同型实例交错时的证据。
[双文件样本](../../scripts/loan_kernel/phase2_replay/tests/k02_cases/project/Transfer.ko.in)则保留同名与相同的字节位置，
只改变所属文件与选中声明。两类对照能发现多计、少计和归属错误，均不改变原七条准入分母。
拒绝输入只检查诊断和未发布的事实。不得在移除错误后用重新生成的可执行程序证明原单元已发布清理。

## 窗口 6 的同题成本记录

```sh
python3 -B scripts/v2_m1_k01_audit.py --range ce6924add..6669b4dde \
  --k02-review scripts/loan_kernel/k02-window-6.json --markdown
```

16 笔非合并提交中，自动初筛 2/2。C1 的 `8c780af10` 跨前端和 SSA，涉及容器元素、
字段借用、接收者和析构。C3 的 `bbf5946f6` 仅在 SSA 生产层调整可空字段借用。
[逐笔归因](../../scripts/loan_kernel/k02-window-6.json)均排除，配对数为零，净工时未知。

下一窗口用两个完整提交号绑定 `range`，起点必须是终点的严格祖先，允许经合并提交进入该窗口。
每个入池修复都要保留完整提交号、判断与依据。
只在同一问题有可比改动时填 `scope = matched`，并在 `reason` 中记录可核对的来源。
`legacy_minutes` 与 `candidate_minutes` 分别记录两条路径修复和定向验证的实际人工投入（整数分钟）。
`overhead_minutes` 为窗口内尚未分摊的投影维护、双入口回归与回退演练增量，只扣一次。
任意缺测用 null，不能由代码行数或 CI 墙钟推算。即使有正差额，也只供人工复核。

# RCB-03 · 返回 Result 的同布局 owned capture 选择（窄实施草案）

> **性质**：非规范实施候选 · **状态**：未启用（现行语言合同不变，窄实现待验） · **读取时机**：核对 RCB-03 已批准窄实现边界与待验条件时 · **唯一真源**：已启用 Guide 与现行 Spec；本页仅记录已批准实施边界

状态：窄实施合同已批准（2026-12-27 22:59:39 SGT），编号尚未分配；不是 Guide 改动，也不代表实现验收。

## 范围

复用 [Guide 07](../guide/07-calls-lambdas-closures.md)、[Guide 10](../guide/10-ownership-borrowing-drop.md) 与 [SPEC-1383](../archive/specs/1383-v1-n08-result-function-payload.md)。母体是实际 CHOICE 448 字节原始程序；仅支持直接函数尾 `return Ok(if(c) { move { a.n } } else { move { b.n } })`：Borrow Boolean selector，两个独立 own 形参、同一非泛型资源 class、两臂分别一个 move lambda，唯一 Owned/Move capture，实际同一 Int 字段只读投影，`Result<move () -> Int,String>` 的真实 Ok payload。不按名称、文字或具体值白名单认证。

选中根由实际 formation 移入闭包，再经原构造交付 Result；未选根只在相应正常臂退出前通过现有 Named Drop 清理一次，之后两臂合流无原始根。返回的 concrete closure 可借用调用两次，最终实际 Result/闭包 drop 负责选中根，不得提前 drop、重复 drop 或冻结错误根。必须验证两个实际 thunk 的 concrete environment 与 payload identity，并独立经 SSA verifier/LLVM；不因 FE 清理通过推定 Refine/ABI 支持。

## 真实起点及验收

本地 `c49c69a573254318eb104c44c17aaa6ceaa2b97c` 两源布局 raw e13：S6(88..89) BeforeMerge [None,Some]，S7(98..99) [Some,None]；AfterMerge 两根均失去 owner、无 Drop，ResourceLifetime e13。实际 raw 诊断通过不等于功能支持，日志 SHA-256 `16423f25d953e9e3d32dbdde6d00f8cc70bbb6548569d0293cac0d6326582239`。原始两根复用 L0131 负控实际已过。

1. 两布局真实 BeforeMerge survivor、实际分支 Drop（selected root 禁止 Named Drop）、AfterMerge 与普通 Unit 校验。保留错根/重用负控，不人工移除 deferred 或合成清理行。
2. 实际 SSA 各臂形成相同具体 capture layout 的独立 thunk/源与载荷交付，真实分支身份及仅另一根清理，SSA verifier 和 LLVM 通过；若现有 representation 无法独立认证则保持后端未启用。
3. 原始双入口 check/build/run，stdout 按 fixture 逐字节；原始真实 Project emitted route、同对象链接证据，错误来源/交换 arm/多根/不同 layout 等负控另验证。

不允许一般 CFG、三根及多捕获、不同 layout、隐式擦除、逃逸借用、任意 callback storage 或新 ABI；不推广到任意 Result active payload（独立 RCB02）。目前只有分片 FE 源码候选，尚未编译或实际验收。

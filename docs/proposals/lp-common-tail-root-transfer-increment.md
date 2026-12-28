# LP-X01/X02：两外层不变 owner 共用尾部的两个增量组合

> **性质**：非规范实施候选 · **状态**：未启用（现行语言合同不变，窄实现待验） · **读取时机**：核对 LP-X01/X02 已批准窄实现边界与待验条件时 · **唯一真源**：已启用 Guide 与现行 Spec；本页仅记录已批准实施边界

> 性质：实施草案 · 已获 2026-12-27 22:59 SGT 窄合同批准；未分配 Spec 号，未验收、未启用新语义。

当前 Guide 10 的同步 Shared Borrow 与资源退出语义不变。复用 SPEC-1449/1450、原 lp01_two_invariant_outer_fresh_carrier.ko 及既有观察器。本次仅批准在原 split 合流后的共用尾部，增加一次 older Borrow 后裸 Break，或者一次 younger Borrow 后 guarded Continue。保留 older→Continue、无 Borrow→Break、既有 Return 及单根旧路径原义。

c49c69a573254318eb104c44c17aaa6ceaa2b97c 实际 FE 观测两布局诊断为空，e36 ResourceLifetime deferred；e39/arg38 分别 Shared RootPlace S8/S9，真实 CallReturn(e39) end，suffix AfterStatement31 S9→S8 drops。证据 SHA-256 1346e408a0f76b796ae8e80578adcda5b7fcf49546d886b036fefa7c53d72c34。该测试仅诊断成功，非已支持；原样两源码分别716B SHA-256 7bd2bcfa5829874c9079e2fd95ae8744e691897c37160266cee2f5201c4ad3c2、721B SHA-256 8676dd062768dceb81c0e86879baca1afd0cf36688e8aca482810f1287b0a3ff。

限定两同源同 frame 的不变 preheader root 与每轮一 fresh carrier；唯一实际 direct Borrow Unit call（真实 typed declaration/formal/arg/Shared RootPlace、checked loan、pending removal、唯一正常 CallReturn end），以根真实 rank 而非名字或编号选中。split 实际 carrier identity、guard polarity 与退出真实 CFG 认证；Break 保留两 root 同代，Continue 回到同一 header；fresh carrier 消费或保留各实际退役一次，最终 suffix younger→older。保留原异常诊断及同源身份/唯一性结构；不允许 younger→Break、任一 common Borrow→Return、重复/双 Borrow、额外根/peer、field/element、别名、callback、escape、跨轮借用、其他任意 CFG 或 ABI。两入口精确 stdout、实际物理 SSA/LLVM、L0131 原真负控及未批准形态仍拒凭据。不能因观察器通过即计实现或提交新 Guide。

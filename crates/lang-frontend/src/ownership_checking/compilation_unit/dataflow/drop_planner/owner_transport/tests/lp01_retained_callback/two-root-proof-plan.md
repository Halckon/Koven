# LP-01 两根清理：局部测试计划

非规范，未启用。候选 48d5d16c 的两个源文件已在 37750742 生产树上核对：
正例在单文件及 Project 的 check 均为 deferred；移后读取反例均为 L0131
（11:38–11:42，移动位置 11:26–11:30）。以下是拟验收断言，
不是已取得的 native 证据。既有 singleton 路由、Guide 及正式语料不改变。

## 前端断言

从现有 retained_callback 观察入口读取真实出生、分支、回调和转移记录。
仅接收源限定的同一物理循环帧中，按声明顺序的恰好两个出生 [peer, item]。
核验两者各自声明、scope_depth、独立真实出生及当前代际；
分裂前与回调前后不按名称或类型猜测。证明 peer 不被捕获、无未完成 loan，
在分裂两臂及回调前后相同，不允许别名替代、消费或重绑定。
回调守卫仍要验证精确 formation、共享 EndCallLoan、EndCaptureLoan
与临时环境 Drop 三行的原顺序，不把 peer 纳入回调清理。

分裂输出匹配 retained=item/current generation；transfer 的该根缺席。
在自然 AfterStatement(body) 与物理 ControlTransfer(continue) 上，
各消费同一轮 peer 的真实 Named drop，确认 post-edge 两根都不再活跃，
下一轮的新出生不能替代这一轮的 root。保留 deferred marker 单例检查、
真实源路径与 join 身份检查。不能仅修改 callback 前后的 singleton
guard；split admission、affected/unaffected 的边后状态和普通 rows 都须核验。

## Refine 断言

在两个实际 cleanup block 分别记录经验证的普通清理序列和 carrier 续接点：

| 路径 | item | peer |
|---|---|---|
| retained，自然／continue | 在本边先清理当前 item carrier | 随后清理该轮 Named peer |
| transfer，自然／continue | 只在 sink 消费，边上不得重复析构 | 在本边清理该轮 Named peer |

不可以先批量发射普通 peer 再发 carrier。只在观察到的精确 edge 上，
按 item-before-peer 的可观察顺序插入 carrier 清理；锚点需同时核对
peer drop 的实际作用点、slot 和 birth，而非任意 SSA Drop 的 span。
selector、已有 jump guard、backedge 和 CFG 验证不得放宽。
另用 guard 常量 2 的一行变体令已转移的第 1 轮走物理 continue；
这样覆盖四格而非仅靠原例的三格。

## 正反对照

- 基准：未增 peer 的 same_generation 原样回归不变。
- 两根正例：same_generation_with_peer.ko。拟预期 stdout 下方；
  必须在真实单文件与 Project 出口比较完整字节、空 stderr、exit 0。
- 移后读取：moved_generation_with_peer.ko，保持两入口 L0131、无 executable。
- 错根：只将回调绑定切成 show(peer)，不得获得 item 的 retained receipt；
  同名遮蔽／别名（不改变物理根时另行区分）不得把 peer 当 item。
- 错代际：重绑定 peer 或 peer 被独占借用，不得复用原 peer 出生／清理行。
- 逆序：交换 peer/item 声明顺序作为超出本切片的负控，或在
  verifier 测试中倒置真实序列；不得用逆序输出伪装成功。
  拒绝证据不应声称合法的逆序源码语言错误。

拟预期原始正例：

```text
callback
drop 0
fallthrough
drop 0
peer 0
transfer
drop 1
fallthrough
peer 1
callback
drop 2
jump
drop 2
peer 2
transfer
drop 3
fallthrough
peer 3
done
outside
```

回调中的 drop N 是字段打印；边上的同名行才由 deinit 产生。

## 当前本地基础改动（不启用两根）

Refine 原有 ordinary cleanup 从裸的 `(usize, BlockRef, usize)` 换成一次消费的
`OrdinaryCleanup`；明确记录 `Natural` / `Explicit`、源落点、真实块与起始指令。
`emit_exit_ordinary_cleanup` 将鉴权、正常发射和核验放在一起；carrier 仍按既有
mixed-loop 状态独立核销，不改变旧顺序。对应既有正例为
`project_cli::mixed_loop_cleanup` 中 ordinary+continue 两种 edge-order、break /
return / zero-rounds。基础改动只做了静态检查，没有重跑这些入口。

尚未实现的顺序合同不是把旧 emitter 做两次：前端需要在两个物理 edge 上交付
含各自 birth/root 的带角色顺序序列，确认 peer 无借用、两根各被核销一次；
Refine 在验证 jump/目标或自然出口后，才可从该序列发射 carrier 与普通动作，
不能从已发射 Drop 的 span 推断对应关系。未获得该证据前，旧入口仍然拒绝本
文的两根正例；不能以此改动给两根验收记账。

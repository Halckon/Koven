# String clone 阶段事实与 runtime

> **性质**：当前实现事实快照 · **状态**：current · **读取时机**：修改 String clone 的类型、借用、SSA 或 runtime 链路时 · **唯一真源**：代码及本页链接的验收记录

## String clone intrinsic

单文件 `StringOperationDescriptor` 与 source-qualified `UnitStringOperationDescriptor`
发布 `StringOperationKind::Clone`、receiver expression/type、Borrow receiver 和 Value result。
两条类型检查入口只为已绑定的 builtin String receiver 建立该事实，普通用户同名 member
不获得 intrinsic 身份。下游按 expression identity 查询 descriptor，不重新按 `clone` 拼写识别。
实现位于 `type_checking/string.rs`、`checker/string.rs` 与 compilation-unit 对应子模块。

`tests/string_clone.rs` 在单文件与unit入口对错误实参/类型实参、错误receiver和move后读取
断言原诊断code与完整primary `Span`/source slice；唯一上下文区分相同token的不同位置，
中文/emoji前缀使byte offset与scalar count不同。active exclusive loan与失败overload trial
沿用同一局部oracle；原正向typed/ownership事实及deferred边界断言保持。

## String clone ownership facts

`StringOwnershipEffect` 与 `UnitStringOwnershipEffect` 包装已通过检查的 typed descriptor，
向下游发布 receiver/result 类型和稳定 Clone 身份。单文件 checker 复用调用参数 Borrow
合同与 call-loan 结束路径；unit checker 对 receiver place 或 temporary 建立 Shared loan。
clone 结果进入普通 temporary / binding 的 owner、transfer 和 drop 规划，源不因 clone 移出。
借用源、容器元素与临时源的清理仍使用既有 drop point；实现位于 `ownership_checking/string.rs`
及 checker、compilation-unit/dataflow 的 `string.rs`，完整验收账本见
[SPEC-0236](../archive/specs/0236-explicit-string-clone.md)。

`string_clone::unit_clone_last_use_receiver_drops_once_at_call_return` 在 MemoryDocument/Rooted
两入口保留 class field 与 Rc payload 的两项实际 String effect、receiver loan/root 和唯一
CallReturn drop 断言；这不替代独立 Single loan-end event witness，也不扩大 native 边界。

`CompilationUnitOwnership::string_clone_loan_ends()` 另发布仅覆盖 builtin String.clone 的
独立 planner 正常完成观察。`UnitStringCloneLoanEndFact` 保留原 source-qualified receiver
Shared loan 的完整身份与 CallReturn 点；在 receiver 的实际规划返回成功之后追加，
不从最终 descriptor 集合反推，不包含 planner 未遍历或 receiver 提前退出的调用。已完成的
内层 clone 不因外层 receiver 随后 return 而消失。普通同名方法及 size 不进入此表。
本表不改变 pending loan、drop、所有权或 native 语义；保持本表遍历顺序，但不是动态
执行 trace，不承诺全 CFG 不可达裁剪，也不能与其他 loan-end/drop 表拼出统一动作总序。
错误或任何 deferred 在原始 dataflow 与公开产物两层撤销全表，后续来源失败也不能
泄露前缀观察。
当前独立身份和正常/提前退出见证与原 Single oracle 并存，不计作旧入口退休。
与 Shared receiver normal/prefix 三表的共同非空、提前退出与后来源撤销已有真实组合合同；
两类表仍独立，不据此推断跨表全序。见
[生命周期候选合批验收](../specs/active/0341-shared-lowering-core.md#139-receiver-与-stringclone-生命周期候选合批2026-11-09)。

若[复制结果借给普通调用](../archive/specs/1101-v1-temporary-clone-arguments.md)，外层的实参借用从副本准备好后开始。
后续实参提前返回、离开循环或传播错误时，按当前退出点归还外层借用，再释放副本。
接收者的借用在 clone 返回时已经结束。

## 显式 StringClone

单文件与 unit lowering 消费 typed String descriptor 和 ownership effect，核对 receiver/type/
operation identity，再通过已有 Borrow argument 或显式 shared-field projection 路径生成 `Operation::StringClone { source }`。
该 operation 产生独立 StringOwner；operation verifier 检查 shared-loan 类型，ownership verifier
检查 loan 活性，普通结果 move/drop 路径负责 owner 唯一消费。lowering 不按成员名恢复语义。

LLVM adapter 调用 `llvm/string.rs::clone_owner`：非空来源统一通过集中 allocator 分配 length
字节并 memcpy，结果 capacity 等于 length；空结果使用 canonical null pointer、零 length/
capacity，不分配。literal 来源仍深拷贝，drop 复用原 String provenance。具体合同见
[ADR-0027](../adr/accepted/0027-explicit-string-clone-abi.md)，定向测试与 CI 状态见
[SPEC-0236](../archive/specs/0236-explicit-string-clone.md)。此路径不扩展 String? native ABI。


## 当前 native 边界

已覆盖 owned / Borrow String、静态与动态临时源、owned / Borrow 顺序容器元素、临时容器元素、
具名 class/value-class 字段和 owned Rc 的 String payload。字段路径生成 SharedFieldLoan /
SharedHeapFieldLoan，不按值读出 MoveOnly 字段；投影实参的表达式局部 drop 在调用 loan 结束后执行。
[SPEC-0746](../archive/specs/0746-active-result-string-clone.md) 核对活动枚举字段的声明身份，从其原存储建立共享
借用并在 StringClone 后结束；原载体与复制结果由各自的所有权路径清理。

Borrow 参数 `Rc<String>` 的 payload clone 仍返回确定性的 UnsupportedNode：既有 Rc nullable
view 与普通 Borrow handle slot 的内部边界尚未统一，本切片不改写该 ABI。单文件和 compilation
unit 均有负向回归，不能把该场景表述为可运行。`String?` inline native ABI、安全调用与
既有未封闭 receiver 形状的边界也不由 clone 自动扩展。内建 String 的 Display 转换
沿同一复制路径，Str 仍未启用。

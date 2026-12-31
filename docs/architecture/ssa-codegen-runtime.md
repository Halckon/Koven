# SSA、LLVM 与 Runtime

> **性质**：当前实现事实 · **状态**：current · **读取时机**：修改 unit planning、typed SSA、LLVM、ABI 或 native 产物时 · **唯一真源**：`lang-codegen` 代码与测试 · [Receiver 两阶段借用](receiver-borrows.md)

## Typed SSA 模型

`lang-codegen::ssa` 自有 typed SSA，不把 LLVM 类型当作 frontend 或中间语义。`Program` 包含 module、
function、block、entity、type 和 operation；控制流通过 block parameters 与显式 edge operands 传值。
每个 entity 保留类型、定义位置、ownership 和 source origin；[root 原子置换](root-ownership-primitives.md)记录 replace / swap 的 commit、verifier 与 native 边界。[一级字段 replace](direct-field-replace.md)使用独立 field facts 与交换操作，已有有界本地和双平台验收。完整 `ModelError` 与 Display/Error impl 位于私有 `model/error.rs`，根直接 re-export；ProgramOwner、atomic、typed ID 仍唯一留根。 [SPEC-0932](../archive/specs/0932-refine-result-class-and-field-reborrow.md) 记录整值 Result 传播及父子字段重借的有界候选。

验证分三层执行。私有 `verify/dominance.rs` 按可达块逆后序迭代支配集合。存储构造/投影位于 `verify_operation/storage.rs`，ownership 单指令效果位于 `verify_ownership/operation.rs`：

- 结构/类型验证：ID、block、dominance、operand/result、edge 和 terminator 契约；
- operation 验证：构造、投影、container、nullable、String、Rc、closure、receiver 等专用约束；
- ownership 验证：Value 消费唯一性、loan 生命周期、派生 loan、drop、control-flow 合并及[borrowed closure owned escape](borrowed-closure-escape.md)。闭包形成与实际析构检查同一 capture loan 的唯一活跃持有者。外部派生 loan 存活时拒绝释放父捕获或经父 loan 写入。 `DirectCall`、`BorrowCall` 和 `RangeCall` 的独占实参都核对重复 loan、别名重叠和活跃子借用，接受有直接字段分离证明的实参对。MoveOnly 另核对正常返回的根写回。

E2 native 准备先对完整 source-set（含未达声明）完成最终类型准入，`FinalTypes` 保留诊断/内部身份错误。未经验证的 SSA 不进入 LLVM adapter；adapter 的 instruction lowering 按 operation 家族分布，顶层 `lower_instruction` 只做编译期穷尽分发，家族实现位于私有 `llvm/adapter/instruction/`。SPEC-0341 的[空体标量前缀](../specs/active/0341-shared-lowering-core.md#已批准的-tail-break-独立标量前缀扩展2026-11-13)以独立事实和实际 CFG/资源参数运输证据接入有界 tail-break；另有[已批准的前缀与 counter 条件 break 组合](../specs/active/0341-shared-lowering-core.md#已批准的-scalar-prefix--counter-条件-break-组合2026-11-13)，独立证明 prefix join、实际计数初始化、header 与双出口，独立 Boolean 可按活性裁剪但共享 stop 与资源根必须保留。两者不授权一般前缀。renderer 只用于确定性调试和测试，不是稳定序列化协议。LLVM 模块已移除整模块 dead-code 豁免；仅测试消费的 IR render/smoke 入口限于测试构建，生产 object lowering 保留。SSA carry 以及整个 refine、unit_lower、unit_plan 子树恢复 dead-code 门禁，render 与仅旧路径测试消费的查询接口限制为测试构建；生产 SSA 顶层恢复 dead-code 门禁，仅保留具名模型变体及诊断载荷例外；Unit planner 测试及其五个子模块恢复 dead-code 门禁，未删减原断言或夹具；仅测试构建的 `lower_frontend` 实际子树也恢复 dead-code 门禁，别名目标不在其继承范围；其他历史测试夹具广域豁免仍待独立审计。整数位级执行见[专页](integer-operations.md)。具名 `Nothing` 调用以 `DirectCall` 和 `Unreachable` 显式结束控制流，见[无正常返回 ABI](../archive/specs/0392-compiler-layered-review.md#134-r4-具名-nothing-的普通直接调用)。

顺序容器的 `ContainerLength` 接受 Value 或 active shared Loan；verifier 拒绝 exclusive、失效和错误 target 的 loan。source `.size`与unit String读取见[接入边界](unit-container-storage.md#source-size与unit-string读取)。
结果是 signed i32 Koven `Int`，LLVM header 用 target `size_t`；借用读取按创建不变量转为 i32。list-form 与 runtime-length 创建共用目标位宽的 logical length 上限。
runtime-length 在 `Int` 域拒绝负数再转换，argv 从非负 i32 建立相同边界。目标 `size_t` 高位沿无符号方式检查。普通和常量入口的 `Result<Unit, String>` 使用既有 argv wrapper，并在 Err 报告后回收 carrier。[SPEC-0859](../archive/specs/0859-result-process-entry.md) [内建标量错误](../archive/specs/0846-scalar-result-process-entry.md)在活动 Err 边使用现有 Display 字节。Float 和 Double 错误与插值共用浮点格式化函数，成功边不读取或格式化错误载荷。内建 Result 的 `?` 携带两侧载体与活动字段身份，Err 沿用普通 return 清理，移出拥有字段须核验活动标签。见 [SPEC-0862](../archive/specs/0862-result-propagation-native.md)。
元素 place/replace 的索引只接受 signed i32 `Int`；LLVM 先在逻辑 Int 域拒绝负数和 `index >= length`。
成功边再无损转换为 target index；物理 GEP 不声明 inbounds。物理分配字节数受指针索引位宽的有符号上限约束；ZST 只检查逻辑边界且不形成 GEP。
provider builder 固定 length 快照、零 cursor 的入口运输、guard 真边 element loan 与固定步长回边；真实 `for` lowering 已接入 `lower_frontend`：消费前端 validated sequential iteration provider 与 ownership drop/loan 事实，按 preheader/header/body/continue/exit 展开无分配 CFG；body CFG 重绑定同步维护本层 source loan 的使用与 cleanup 身份，不结束外部 Borrow source。支持 named、borrowed 与 temporary 顺序容器（Array/List/MutableList）、名称/discard/value-class 借用解构及 break/continue/early return/nested 完整 cleanup 闭环，已有对应 native object/link/run 验证，但不代表任意 source/退出组合：single owned local/own source 的单条件 continue 已由0312的独立source presence证明有界支持，单条件return由0314的独立终止路径source proof有界支持；When 与临时顺序容器迭代组合时，已访问且获准的 Refine 专属 When 可确定同一可调用体的路径，Bool 字面值双臂判定与普通路径共用；就地构造的可空元素容器直接作 `for` 来源时也进入 Refine，兼容循环不做元素的可空转换；容器 loan 与析构仍沿各 provider 退出事实。有限资源与provider边界见[顺序迭代事实与provider](finite-sequential-iteration.md)。[外层 guarded Map 运输](map-loop-owner-carry.md)覆盖正常耗尽、有界单条件 break、continue 或 return；continue与owned source的组合由0312独立验收，return与owned source的有界组合由0314独立验收，不继承provider的任意退出组合。

单文件 lowering 在函数参数 bindings 建立后消费 `FunctionEntry` 析构事实；MoveOnly Value 实参
交付后移除其源码 binding；`MutableList.add`另按具体MoveOnly element ValueId移除binding/temporary别名，保留Copyable和无关owner。通用 `when` 条件边显式传递 owned bindings，并只在匹配边消费
`WhenAlternativeMatch` 析构事实。非 nullable subjectless 逗号分支已通过 SSA 和 native 双路径测试；
该证据不扩大 nullable native 支持。MoveOnly enum 的 named owned subject 在主体链无自身 ASAP-drop 时逐条件重绑定 owner；已有主体清理事实且仅静态 case test 时，先读取 tag，再按原点清理 owner，以 tag 完成后续判断。case payload 借用共用 place 校验及调用帧字段账本。[文本基础补片](../archive/specs/0368-text-byte-foundation.md)记录对应阶段的计数与拒绝边界。全分支直接 return 的 statement when 已消费前端正常继续事实，封闭不可能的未匹配尾边；Unit 类型不再被误作必有正常出口。无 payload Copyable enum case condition 另消费 construction/ownership identity 生成 Boolean tag 比较；非 case、payload 或 MoveOnly 条件仍拒绝，UnsupportedNode 定位原 condition expression；需 tag snapshot 时的非 type-test expression 拒绝同样保留精确条件范围。Guide4 单文件 native 和精确剩余边界见[Litmus4 账本](guide-conformance.md#return-控制表达式与-litmus4-的-native-边界)。 MoveOnly 枚举的共享形参或共享 `this` 仅在已证明的 case 边从原贷款建立 `SharedTaggedPayloadLoan`；同步共享实参、嵌套字段读取、String 拼接和插值共用该投影，先结束字段借用、再结束 case 贷款，不结束调用方传入的借用。隐式 `this` 的 String 左操作数借用保持至右侧求值完成；不开放移动载荷、可变借用或未证明的 case 投影。

Unit pointer-like nullable `when` 现消费真实 typed/owned 的 `null/else` descriptor与use witness，
对 owned whole-root/temporary class、Box、Rc建立实际 `NullableBranch` proof，消费提取走 `NullableTake`。
view/owner、来源 generation、pending 槽与分支 cleanup 逐实体绑定。非空臂内直接根替换消费同源赋值及旧根析构事实，RHS 完成后先结束旧 proof 并析构旧值，再重绑。内层提前返回沿原退出清理释放当前 owner。普通 Unit 的可空控制结果消费类型规划的 nullable handle、String niche、布尔/整数 inline layout 或已登记的可空 Map 聚合。继续臂先按原类型完成求值，再在交付边 wrap 非空值或物化对应类型的 null，保留 Nothing? 调用的效果及表达式清理。 [SPEC-0778](../archive/specs/0778-unit-nullable-storage.md) 在局部初始化、表达式体和显式返回时按需物化 Unit，由既有可空适配交付存在位。[SPEC-0784](../archive/specs/0784-result-nullable-unit-construction.md) 复用同一路径，把求值后的裸 Unit 交付给内建 `Result<Unit?, String>` 的成功字段。只有一臂正常交付时，If 的非空表达式类型不替代局部的可空声明；类型规划从已形成的局部登记该声明布局。nullable 当作 When 主体且上下文要求自有可空结果时，允许已核验只会交付 null 的继续臂。普通 Unit 的核验按已发布的 If 语法结果和正常完成事实跳过死臂或终止前缀后的尾值，实际条件求值与清理沿用原有 lowering。
有界 fresh owned HeapOwner `If` 按当前根和真实 null 比较在非空侧建立证明。非空臂的连续直接 root Borrow 前缀按已发布窄化使用确定末次调用，调用后结束证明，后续语句与 return 使用普通 lowering。空值臂可省略或执行普通 lowering，包含 return 与 Abort。 Compatibility 的泛型函数按完整实例键核验当前函数，允许对类型不受特化影响的根建立该证明。
可空 String 多分支 when 的字面量复用 StringEqual。对具名主体，若最终 else 中的共享实参已有同根非空事实，null 未命中边为该实参保留只读视图。后续字面量命中时先结束视图，再执行主体清理。普通 if 与 nullable when 合流前在持有单边外层 When proof 的实际前驱结束该借用，再传递各边当前 owner；当前 when 的局部 proof 仍在各臂退出时清理。可按 owner/loan 列携带其他根的 When proof；Rc、同根嵌套及 If/While proof 仍受限。String? 已支持直接statement-if的owned根借用与可信文本receiver复用父proof loan，以及if/when的owned结果交付；仅String If允许有入口资格的Shared(String)随CFG重绑定。新增类型身份复用niche表示，已有身份不变；结果使用原transfer/wrap，literal/Group Nothing?按typed结果物化并保留原清理顺序。嵌套Nothing? if/when沿显式控制身份及目标表示复用原CFG，独立Nothing?存储与nullable-subject专用路径不扩展；精确身份与范围见[文本补片](../archive/specs/0368-text-byte-foundation.md#string-控制表达式结果交付2026-10-30)。 owned String／普通类的 Elvis 汇合（具名局部、own 形参或调用临时值左侧）在缺值边结束后恢复入口视图、循环帧视图标记与前置实参借用再降低存在边，要求两边出口一致；因此可位于循环体与调用实参中，回退可在最后一次使用处结束另一收窄局部，存在边由前端分支出口析构对齐，见 [SPEC-0964](../archive/specs/0964-elvis-value-delivery.md)。右侧必定离开的 Elvis 同等识别可空句柄、内联可空、可空 Map 与 `MapResult` 四种包装，因此不受同程序其他 Map 查询影响。含 `const val` 的编译单元同样降级调用临时值左侧的 Elvis，具名左侧在这类单元中仍不支持。
原single路径及其三类owner 8alloc/8free、Rc retain/release计数属于历史验收；当前Unit普通SSA/LLVM/native输出
证据不替代原mixed whole的计数/Abort验收，当前范围与待验结果见 [0341检查点](../specs/active/0341-shared-lowering-core.md#50-post054-修复与有限收尾检查点)。

单文件 `!!` lowering 消费 typed assertion 与 ownership plan，owned root/temporary 经
`NullableBranch` proof 和 `NullableTake` 转移，null 边直接 Abort。待交付的 Value 实参复用
linear temporary 携带与重绑定，调用前刷新参数身份。普通和 nullable if 在合流前移交 MoveOnly 结果并
消费 BranchExit drop，避免同一个 owner 同时进入结果槽和来源绑定槽；循环也在每条出口
合流前消费 LoopExit drop。仅已发布 ownership plan 的 assertion 参与类型登记。
class/Box/Rc 已有非空交付、null SIGABRT、error 名称遮蔽和 operand 一次求值的 native 证据；
每类计数验证 1 次分配、1 次释放，Rc 显式 share 另验证 1 次 retain、2 次 release，以及原 owner
释放后别名仍可读取。Box 仅验证 owner 交付与释放，未据此证明 payload projection。
此入口仍拒绝 inline nullable 与非 owned 提取；unit lowering 不由这些单文件证据证明。

编译单元入口也消费 source-qualified assertion descriptor 与 ownership plan，按同一
`NullableBranch/Take` 合同提取 owned class/Box/Rc。待交付实参、借用、调用接收者、闭包
callable、构造字段和容器元素在求值后续 `!!` 时显式携带并重绑定；同一实体只传递一次。
该入口已有跨文件 SSA、pointer operand matrix 的 verified LLVM 与 class/Box/Rc native
正反例证据：显式源码 error 正常调用，null assertion 仍 SIGABRT，非空 operand 只求值一次。
普通 if/Boolean when 的 nullable 结果作为 `!!` operand 已通过 SSA/LLVM 验证；
pending Value/Loan 也在普通 if、Boolean/subjectless when、短路条件和 checked 算术边上传递，
合流仅复用所有入边都保持相同别名关系的参数槽。前序 owned Value、owned root 的借用与
借用参数搭配后续控制流 assertion operand 已通过 SSA/LLVM 验证。前序借用 temporary
同时携带 loan 与 owner，分支合流保留表达式到 owner 的映射，调用返回后消费既有 temporary
drop facts；分支正常出口要求保留入口 temporary 集合，终止出口不产生正常清理。
unit native 计数覆盖前序 Rc Borrow temporary 与七类控制流 operand、两个 flag 输入：14 次调用
共 28 次分配与 28 次释放，并核对 live pointer 身份。它验证调用交付与 owner 释放，不包含
借用 Rc 参数的 payload projection；该路径仍为现有 unsupported 边界。

实现入口：`crates/lang-codegen/src/ssa/model.rs`、`verify*.rs` 和 `render.rs`。 未使用的 value class/class/interface/enum 四类声明与单一 entry 的原正例已改走 strict Unit，锁定仅 entry、无运行时类型或初始化动作；多根实例共享与旧拒绝见证保留。

SSA 使用独立 `Char` 类型与 `Char(u32)` 常量；verifier 只接受 Unicode scalar，并拒绝把它与
UInt32 常量/类型互换。Char 为 Copyable，typed SSA 接受同类型相等和有序比较，整数算术仍按原类型契约验证。LLVM
以 i32 表示 Char，并按无符号 Unicode 标量值比较。普通非空 Char 主体的 `when` 复用同型等值选择器。`char_constant_tests` 覆盖 scalar 边界、错误类型、Copy/call 返回类型、
非恒定参数比较和确定 LLVM 输出。整数检查成员、OrNull 转换和 `getOrNull` 的标量可空结果复用 Elvis 判空与取值。转换覆盖整数之间、浮点到整数及 Int 到 Char。左侧只求值一次，缺失边才执行回退。[顺序集合的备用查询](../archive/specs/1092-v1-nested-get-or-null.md)只在该边计算索引。容器在查询后不再使用时，跳过查询的分支也会释放它。[自有结果](../archive/specs/1561-v1-nullable-owner-delivery.md)的右侧可移走局部，也可位于值位 `if`／`when` 的分支里。[嵌套标量 Elvis](../archive/specs/1071-v1-nested-scalar-elvis.md) 沿同型右链逐段核对读取与求值事实，可空标量形参限于表达式体或[函数块末尾的显式返回](../archive/specs/1087-v1-returned-scalar-elvis.md)直接交付的同型右链，透明括号不影响检查。整数 lowering 复用[前端精确数值解码](names-and-types.md#数值字面量解码)并保留 checked 路径；Float 和 Double 使用独立的 32 位和 64 位 SSA 类型及位模式常量，运算和比较使用 LLVM 浮点指令与 IEEE 谓词；[koven.math](../archive/specs/0879-basic-math.md)的浮点原语映射为同位宽 `FloatArithmetic` 一元/二元运算符，降为 LLVM `fabs`、`sqrt`、`floor`、`ceil`、`roundeven`、`minimum`、`maximum` 内建函数；[`pow` 扩展](../archive/specs/0974-math-pow-extensions.md)的 `mathDoublePow`/`mathFloatPow` 为二元运算符，降为 `llvm.pow`（宿主 libm `pow`/`powf`）。Linux 为动态浮点取余与 `pow` 链接 libm。[浮点局部复合赋值](../archive/specs/0788-floating-local-compound-assignment.md) 在右侧求值前快照目标旧值，只在右侧正常完成后写回原位宽结果。 Float? 和 Double? 使用显式存在标记和原位宽载荷，判空、窄化与提取复用 inline nullable 路径。 可空浮点等值比较仅在两个标记都存在时读取载荷并执行 IEEE 比较。[浮点顺序容器与 Map 值](../archive/specs/0869-floating-container-storage.md)沿用原位宽与既有布局。 [可空 Boolean 与 Char 的等值](../archive/specs/0747-inline-nullable-boolean-char-equality.md)沿同一带标记路径，只在两侧都有值时比较 `i1` 或 `i32` 载荷。混合可空与同型非空的比较复用可空适配。 带标记的 owned NullableBranch 沿非空 LLVM 边填充借用槽，目标 PHI 使用该边的实际前驱。 Nothing? 复用显式存在标记和零大小不可实例化载荷，Value、Borrow 与返回沿相同布局交付，禁止非空证明。 其 !! 在操作数正常完成后直接发出编译器绑定的 Abort。与 `String?` 的[混合比较](../archive/specs/0392-compiler-layered-review.md#477-r4-非字面量-nothing-与-string-混合比较)按源码顺序求值，并读取字符串的存在标记。 Copyable 值类的 Float/Double 字段读取保留声明位宽，自有值走聚合投影，共享参数在复制后结束子 loan。见 [SPEC-0752](../archive/specs/0752-refined-floating-value-field-projection.md)。

单文件 lowering 消费同一分析的 validated constants/materializations，逐 use 核对 descriptor，
Boolean/整数/Char 生成 typed constant，String bytes 进入普通 `StringLiteral` temporary owner；
String 二元运算的常量名也通过该物化入口，复用现有 borrow/drop 事实。声明 initializer 不进入
lowering，未使用的 const/object roots 不产生函数或初始化代码。五类关联命名空间、八种整数
精确宽度、Boolean/Char 和重复 String use 已通过 SSA/LLVM 定向测试；native 冒烟验证了 object
整数、class companion Char 返回与比较、String concat/equality/println/return 的 UTF-8 stdout。
native 验收另覆盖六种 namespace × 十种 scalar/Char 类型、参数化 argv entry 和重复 object 字节。
String 计数夹具动态验证 9 literal + 2 concat owner 共 11 次 drop；两个 concat buffer 各分配/释放
一次，free 逐指针核对 live allocation。literal owner 本身不分配 heap，唯一消费由 SSA verifier
与动态计数共同证明。常量分析错配与非法 Byte 值在 object 落盘前拒绝。跨文件常量已有 crate 内专用标量 lowering 入口：逐 use 核对同一 typed/owned
descriptor 后生成精确 Boolean/整数/Char；unit storage 保留独立 Char 类型。
String use 已生成普通 `StringLiteral` temporary，复用 loan/transfer/drop；String 二元中的
常量 Name/Member 不读取声明 binding。专用 Group Value delivery 的 source 归一到已发布
物化 use，原 call/argument identity 保留。专用短路按 source-qualified 计划消费 Always/Never/Conditional，
校验 operand 与 branch identity；LHS 退出直接传播，动态分支消费对应 BranchExit 并保留 skip
后继。兼容 lowering 迭代直接短路左链，逐节点完成 `AfterExpression` 与非空证明清理。Refine 迭代两侧条件路径及直接左链的布尔值路径，逐节点恢复前驱和资源合流。Refine 消费插值计划及所有权确认的求值前缀，支持内建 String、Boolean、Char、整数与浮点转换和名义 Display 的静态分派；
同步转换的借用先于拼接结束，中间 owner 按退出范围清理。插值中的 [Result 传播](../archive/specs/1053-v1-fallible-expressions.md)在成功边延用已求值的前缀，在失败边交由原退出路径从内到外释放。前序实参借用已传播的临时 String 时，后续实参出错先结束借用再析构。[具名类的共享方法](../archive/specs/1065-v1-method-result-arguments.md)按同一调用和退出点匹配已完成的实参借用，再结束接收者借用。[临时接收者](../archive/specs/1081-v1-temporary-method-propagation.md)在借用结束后按原退出顺序析构。内层调用或拼接正常结束后清除已析构临时值的同槽分组别名，外层传播仅清理尚未交付的实参。顺序遍历与 [Map 遍历](../archive/specs/1074-v1-result-in-map-iteration.md)中的 `?` 均在成功边保留本轮借用。失败边按传播点逐层复用 return 清理。Map 先后结束值和键的借用，再结束遍历和来源借用。与顺序集合嵌套时，双方必须持有同一完整退出计划。浮点文本由模块私有 helper 经宿主 libc 求最短往返数字后排版，见 [SPEC-0877](../archive/specs/0877-float-display.md)。接口上界和 `StaticSelf` 消费具体覆盖或委托路由，显式 `super<I>` 使用前端选定的默认体。 兼容路径的 Char 名称插值及窄化读取见 [R4 验收](../archive/specs/0392-compiler-layered-review.md#506-r4-兼容路径的可空-char-载荷与插值)。
公开 `emit_native_constant_unit_object` 将专用 typed/owned 封闭为const view；新view native
按entry shape、SSA顺序检查，再复用sibling原子发布；[完整交接](pipeline-and-workspace.md#常量-owned-unit-交接)保留专用事实。基础入口
仍只接受基础 capability。跨文件 String concat/println、argv 入口形状、正逆 inputs 与重复
object 字节已有 native 证据；非法 entry、不受支持的插值转换及分析错配在写出前拒绝并保留既有目标。
跨文件 native 矩阵另覆盖六类 namespace 的全部 11 种常量类型，以 import 和绝对路径读取，
验证比较 marker、常量依赖链及含 NUL 的 String 输出。unit equality/not-equal 支持独立 Char，
精确码点另由 SSA payload 检查；普通 Char literal、排序及算术未由该接入扩展。

专用普通同步调用的求值帧记录新建 loan 的 pending 槽位、前缀起点与循环深度；CFG 重绑定后
仍按槽位读取实际 LoanId。return/break/continue 先逆序结束退出帧的新建 loan，再截断 pending
槽并消费 frontend drop；复用传入 loan 不结束，Abort 不展开。Value 前缀在提交前保留具体
实参/常量 use 对应的 temporary，正常提交后移除，避免提前退出缺 owner 或重复清理。
专用共享 Borrow receiver 的求值帧包围普通参数帧，记录实际创建的 receiver loan 槽位。Refine 对普通类临时共享接收者核验实参的显式 return 和同一接收者的无条件退出 drop，沿普通调用 pending loan 路径先结束借用再析构。 [SPEC-0852](../archive/specs/0852-concrete-list-field-call-borrow.md) 核对已有 Shared Place 事实后，将具名自有泛型类的直接列表字段交给现有普通共享调用路径。 [SPEC-0855](../archive/specs/0855-value-class-field-direct-display.md) 按现有 Shared Place 和 Display 方法身份核对非泛型值类的单层字段，沿普通成员调用结束字段借用。
无状态具名单例的共享 receiver 经 typed、ownership 和调用计划核验后，在实参提前退出边复用同一清理，正常续边仍按计划派发。支持普通自有结果，以及由同一 String 入口直接或经已验证转发返回的借用结果。单例本身没有析构义务。参数 return/break/continue 先结束参数 loan，再结束 receiver loan；CFG 后使用重绑定槽，
借用传入对象的既有 loan 不由本次调用结束，Abort 不展开。命名、借用输入和临时 receiver
均有 SSA/LLVM 覆盖，嵌套调用及循环退出按现有 scope 深度处理。

显式 Value receiver 的 MoveOnly owner 在参数求值期间按 receiver expression 登记 temporary，
参数完成并重绑定后才撤销该记录；提前退出沿用 frontend drop，Abort 不展开。Copyable
receiver 不额外登记 owner，Group alias 按同一 ValueId 清除。
Copyable Inout receiver 的 inline writeback owner 与原始 Place 一起跨参数 CFG 传递；非 entry Place
通过 LLVM pointer phi 保留同一存储。return/break/continue 结束 loan 后沿原 drop facts 清理，
Abort 不展开；正常调用后才 Read 并重绑定。函数 entry 仍不接受 Place 参数。普通调用的一级非泛型 class 局部字段在其余实参完成后，按同一投影及独占 loan 事实，对 Copyable 或 MoveOnly 字段建立地址并直接写堆存储。返回时结束调用借用。
MoveOnly inline Inout 的跨块正常写回仍被拒绝，完全 Diverged 路径不需要写回。
常量入口的 named function-value callee pending frame 保留原规则：先移除alias，再按frontend owner事实清理，Abort不展开。 普通 Unit 中直接或分组调用 lambda 字面量时，在实参前形成 callable，按内层 lambda 身份消费 CallReturn 清理。共享捕获的纯内存来源在闭包环境之后、最后使用后清理。 被可写闭包捕获的局部以 `capture_slot.open` 存入函数入口的一个栈槽，槽在 SSA 中是一条独占借用；闭包环境的 `exclusive` 字段保存槽指针，thunk 以 `capture_slot.project` 取得访问，根变量移走或析构时以 `capture_slot.close` 取出当前值，见 [SPEC-1570](../archive/specs/1570-v1-bound-mutating-closures.md)。
lambda Borrow storage仍复用Shared Loan ABI；普通Unit direct declaration call为无receiver及canonical文本String Borrow receiver开放已证root/temporary实参前缀的控制退出，
逐项核真实typed/owned/call route与frame身份；String非空If中的Unit／Copyable及独立owner return允许空调用帧，或先结束文本实参调用loan、取消两帧，再按原ControlTransfer drop退休父proof；独立owner先走原transfer／nullable wrap。已有String If proof且无pending槽时，根的Name/Group返回以NullableTake交付String，或结束view后保留String?；沿每条CFG边同步验证owner/proof配对，循环必须可追溯真实birth。直接Name/Group return也可用原非空使用事实建立proof，排除lambda作用域；Nothing类型的双臂return复用同一入口。实参求值期间移动已借用receiver根由前端L0135拒绝；函数值、普通receiver、field/element实参或借用结果不由此获得新能力，Borrow Unit/Inout callback仍拒绝。 普通整根 class 临时值也支持 [0360 零字段、双出口有界尾调用](../archive/specs/0360-string-when-refinement.md#6-普通临时-owner-与后续实参双出口有界补片)，沿两个精确点结束同一借用，再清理同一 owner。 结尾连续的不可变 `val` 以直接调用（可带一层经核对的透明括号）初始化，且返回同一非空 `Int` 绑定时，也可复用内层调用的这些精确事实；普通括号、绑定与返回仍由常规 builder 构造。
Map callback通用storage与capture见 [Map当前边界](map-native-execution.md)；contains/get/put/remove在后续参数CFG后读取重绑定owner/loan，
MapPut自行收集K/V drop glue，MapRemove收集K并交付owned V，不依赖scope Drop。已证ownership primitive优先于普通prefix gate分派。
常量入口允许外层pending temporary穿过内层loop/while，header、回边和break/false出口携完整owner/loan/pending状态；
内层跳转仅结束本循环内frame与prefix槽，return清理退出frame，Abort不展开；Copyable binding与已求值实参快照分列，owner/loan alias去重。
普通 Unit while 从实际条件出口分支，已生成的 SSA 布尔常量可排除不可能边；基础入口其余 temporary 循环边界保留。普通 `String?` 借用结果可跨判空 while。顺序块及已准入语句分支中的其他 `String` 或 `String?` 结果各消费自己的正常结束点或精确 return 边，回边及退出由 SSA 资源验证覆盖。无载荷使用的自有 String? when 以已核对的 typed／owned 计划生成判空分支，保留 subject 的原清理点。direct nullable while仅将HeapOwner送专用proof，
SharedOwner Rc继续普通while，缺映射不回退。[0332](../archive/specs/0332-rc-nullable-while-regression.md)原有bounded done/archive历史不变；
其§5四Unit payload-reader及体内原owner返回包装债仍OPEN，presence成功或阶段表expected reject不关闭能力债。
隐式具体 MoveOnly Value `this` 在 frontend pending 队列中保留既有 `This(owner)` target，
专用后端保留 current receiver 到实参全部完成再移交。参数 return 先清理后建实参，再清理
receiver，Abort 不展开；CFG 将 receiver 与 pending 槽的 alias 重绑定到同一实体。
隐式调用的 return/正常提交已有常量/literal native 对照，使用双 concat 分配、逐指针释放
与 String drop 计数验证 receiver 字段和前缀实参均正确处理。
条件 StaticSelf 的显式/隐式 Value receiver 同样延迟到参数完成才移交；conditional drop
按 frontend 的 `preceding_drops` 与同 point 的普通事实交错，越界位置拒绝，Copyable 跳过
receiver 析构。该索引计数普通 fact，包含由专用路径处理的 capture fact，不计数 LLVM 指令。
显式 Value receiver 的循环退出另有常量/literal、
Borrow/Value 实参对照，通过动态分配/释放、String drop 计数与循环后输出检查清理和跳转。

String 二元操作的左 view 以 pending 槽位跨越右侧 CFG，运算时读取重绑定后的 owner。 常规 String 借用结果支持在建立前、活动区及结束后拼接。活动区可共享读取任一操作数，受支持的普通调用实参及返回值可消费拼接结果；操作数显式提前返回时按前端的精确退出事实结束借用并析构已完成的临时值；拼接操作数的值 If 与受支持的穷尽值 When 逐臂核对可继续的内建 String 尾值或有退出事实的 return，臂内前置语句沿用同一逐边核验；When 只检查类型化截止前的选择器和分支；普通字符串借用控制中的复合整数、布尔、String 或 Copyable enum 主体沿实际类型校验继续值和退出证据；同根 Copyable 枚举的 case 复用原枚举值适配。临时 MoveOnly 枚举主体沿实际选择、合流及循环出口保留仍有效的 SSA 槽，按前端事实在完整 When 后或实际退出边析构。`StringEqual` 接受 `String?` 的指针 niche 与 Map result 的显式存在字段，只有两侧都存在且长度相同才比较字节。`StringCompare` 只接受两侧非空 String view 与 `< <= > >=`，按 UTF-8 字节字典序（公共前缀逐字节无符号比较，前缀相同则短者在前）产生 Boolean（[SPEC-0962](../archive/specs/0962-comparable-char-float-string.md)）。所有权检查在右操作数求值期间保持左侧具名读取，临时 owner 依原求值与退出点清理。String 字段二元操作消费同轮字段共享借用事实，从原字段位置读取；已窄化的具名 boxed enum 按实际 case 与字段符号借用载荷。经 `Rc.value` 的 String 字段操作数把共享借用落在命名 Rc 句柄上，见 [SPEC-0908](../archive/specs/0908-rc-payload-string-operand.md)。正常结束字段借用后才处理父对象的 `AfterBinaryOperands` 清理。 对 `String?` 字段直接判空时，Refine 从原槽建立短共享借用，使用 `NullableLoanIsNull`，先结束投影链上的借用，再按分析产物清理临时接收者。具名 owned 局部 Result 活动 case 的 `String?` 载荷同样从 case 载荷字段建立短共享借用后判空，不移出载荷，见 [SPEC-0945](../archive/specs/0945-result-nullable-string-payload-test.md)。 借用返回的 `String?` 及其词法子绑定可在所借槽上判空，非空 String 子借用沿活动证明建立。借用结果只延续 `from` 实参所需的共享重借用，活动证明和结果借用先于其来源退役。 非空 If 和 When 臂可从活动 String 证明建立短期 String? 共享重借用，普通调用结束或后续实参提前返回时先结束子借用。 非空 If 臂可将同一个原 String? 槽作为借用返回调用的唯一来源。结果沿活动证明延续源共享重借用，结果和源重借用先于该证明结束。 自有 String? 的非空载荷作 own String 实参时，Refine 使用原整根 Move 事实和活动证明，在求值该实参时执行 NullableTake。待交付载荷和同槽后写入的新 owner 独立清理。 词法借用作为 When 主体时，同一调用已完成的共享观察与绑定的退出事实共同证明后续实参的直接 return 或条件 return 可以准入。 生产 Unit 的 Map.remove 返回 String? 时复用普通 String? 的数据指针 niche，缺失值使用全零 String 布局，命中原样交付 payload。具名 owned String? 的布尔判空在清理前执行 NullableIsNull。SSA 带标记结果保留显式字段合同，借用判空读字段 0，非空边取字段 1 的地址形成共享子借用。 同一借用绑定用作 while 判空条件时，每轮在条件成立边建立 payload 证明，在回边或离开循环体前结束，父结果按词法结束事实清理。
操作数退出向上传播；正常路径仍消费 `AfterBinaryOperands`，控制退出沿用 frontend drop
事实，Abort 不展开。嵌套二元操作只移除自己的 pending 槽，保留外层调用前缀。
Temporary drop 与 transfer 共享精确 origin 校验，清除同一 owner 的全部透明 Group alias，
避免后续 CFG 携带已清理 owner。跨文件 String 动态计数对照验证 11 次 drop、2 次 concat
分配及逐指针释放；pending concat 的 return 与 Abort 分别验证释放和不展开，结合 SSA
verifier 检查 owner 唯一消费。计数注入仅存在于测试 LLVM。

## Compilation-unit planning 与 lowering

`ssa::unit_plan` 从显式 entry 对 validated typed/ownership unit 做 reachability 和单态化，使用稳定的
callable/type instance key。planner 消费 frontend 已选择的 declaration、member、effective interface
implementation 和 delegation route，不重新按名称或 shape 选择；callback 槽与只读完整 call 路由见[实例规划边界](callable-instance-plans.md)。
`unit_plan` 私有子模块分别处理 call routes、recipe preflight/validation、canonical type 与 runtime layout；原 resolver 生产路径保留，[组合边界](../archive/development/ownership-planning-milestone.md#codegen-unit-planner)及[布局验收](../archive/development/unit-runtime-layout-migration.md)记录保全合同。

`ssa::unit_lower` 按 source-qualified facts 生成一个 SSA program。当前路径覆盖：

- 标量、短路、`if`/`when`/loop/control result。[SPEC-0822](../archive/specs/0822-nested-and-concrete-enum-result.md)的一层嵌套载体和具体 Copyable 泛型枚举继续使用现有 Ok 交付与 Err 清理。[SPEC-0824](../archive/specs/0824-result-payload-display-interpolation.md)以普通字段复制和短共享调用格式化活动 Copyable Result 字段。[SPEC-0826](../archive/specs/0826-enum-value-display-interpolation.md)沿同一调用路径处理普通 Copyable 枚举的内联值类字段。[SPEC-0825](../archive/specs/0825-active-result-carrier-return.md)在活动变体的普通 return 边交付原载体。[SPEC-0909](../archive/specs/0909-propagation-pending-call-loans-and-views.md)的 `?` 失败边与 return 一样结束外层调用待定借用和活动视图，成功边恢复两者继续持有。[SPEC-0830](../archive/specs/0830-active-result-error-display.md)在显式 Display 调用期间共享借用活动 Err 的唯一字段，调用后结束借用并保留原载体。[SPEC-0828](../archive/specs/0828-copyable-enum-value-class-field.md)复用值类投影或短字段借用读取完整的 Copyable 枚举字段。内建 Result 后缀传播在匹配的 Ok 边交付完整的[内联可空标量](../archive/specs/0905-nullable-result-success.md)，保留存在状态与标量位。[Copyable Result 的可空 Unit 成功值](../archive/specs/0797-copyable-nullable-unit-result.md)在活动 Ok 中读取完整存在位，保留具名载体与原 Int 错误。[SPEC-0789](../archive/specs/0789-nullable-string-result-error-identity.md) 在已有布局上将同一成功表示用于精确匹配的既有错误类型。[SPEC-0866](../archive/specs/0866-copyable-nominal-result-error.md) 在活动 Err 使用已支持的值类布局交付可复制错误。[SPEC-0740](../archive/specs/0740-copyable-value-class-result-success.md) 在活动 Ok 边复制非泛型 Copyable 值类。[SPEC-0742](../archive/specs/0742-inline-nullable-value-class-result-field.md) 读取完整可空标量字段，[SPEC-0749](../archive/specs/0749-direct-result-value-field-projection.md) 在分组传播的 Ok 边按声明索引直接投影； [SPEC-0751](../archive/specs/0751-active-nominal-payload-display.md) 共享借用具名自有标准 Result 的活动 Err 名义载荷，沿现有 Display 调用交付字符串。
- top-level、instance member、generic callable 与 receiver-first direct call；已选 companion 函数复用具体实例和静态方法选择，缺少后端模板时核对身份及签名后报告 UnsupportedSource。[成员调用](../archive/specs/1052-v1-member-receivers.md)可从接口默认方法调用具体实现，经共享 this 借用直接字段交给 println。共享 Box 形参在原 loan 上建立载荷子借用，复制或同步转借后只结束子借用。
- 普通 val/var 自有局部、own 或共享形参可只读投影 Copyable 值类中的[可空值类或枚举字段](../archive/specs/1076-v1-optional-value-projection.md)，保留存在位，读后归还字段借用。ordinary/value class（具体泛型 value class 限 direct T/已闭合字段，generic This 投影不扩展；容器与普通类的[嵌套模板](../archive/specs/1575-v1-nullable-value-places.md)只查找已发布类型）、enum、Box、[具名 Box 载荷借用](../archive/specs/1063-v1-nullable-box-fields.md)（读取可空字段并从叶到根归还后仍可拆箱）、字段投影、replacement 及[有界字段 Borrow](direct-field-replace.md)；[concrete generic enum](../specs/active/0341-shared-lowering-core.md#35-单源-unit-兼容回退concrete-generic-enum2026-10-19) 限 direct T/已闭合 payload，泛型 callable 模板中的 enum 构造及模板 payload 内嵌套/nullable T 替换仍待迁移；
- 顺序容器构造、element place/read/replace。[SPEC-0727](../archive/specs/0727-result-sequence-success.md) 在活动 Ok 边交付具现有元素布局的容器所有者；
- closure environment、capture 与 callable thunk；
- String owner/operation（含 [StringClone](string-clone.md)、[长度边界](string-length.md)）、Rc retain/release/payload loan。[Rc 内联资源字段读取](../archive/specs/0693-rc-inline-payload-projection.md)沿用实际 owner 或父 loan。[无库缓冲 stdout](../archive/specs/0842-unbuffered-stdout.md)以共享 String loan 启用原生 write-all helper；[stderr](../archive/specs/0878-unbuffered-stderr.md)以独立 SSA 操作复用同一 helper 实现，仅目标描述符为 2。[File](../archive/specs/0926-file-io.md)以单一 `Operation::File` 承载五个句柄原语，`llvm/runtime/file.rs` 读满至 maxBytes+1 判定超限，写入复用该 helper 的描述符参数变体。文件写入保留原始 errno 并复用文件分类，写入失败优先于随后 close 的错误。标准输出和错误流仍分别返回标准流状态。[NET0 socket](../archive/specs/0927-net0-socket-owner-adapter.md)新增 MoveOnly `NetHandle` 类型（物理为 i64 描述符，drop glue 调用 close 并丢弃结果）与单一 `Operation::Net`（tcp_open/adopt/local_addr/close 四形态，只收发标量与 token，仅 close 消费 token）；`llvm/runtime/net.rs` 独占 socket 系统接口与 Linux/macOS sockaddr 布局。[SPEC-1593](../archive/specs/1593-file-sink.md) 以同样方式加入 `FileHandle`（i64 描述符，drop glue 调用 `koven.file.close`），`Operation::File` 增加 sink_open/adopt/sink_write/close，与 `NetHandle` 互不通用。[NET1 TCP 流](../archive/specs/0971-net1-tcp-stream.md)在同一 `Operation::Net` 上追加 tcp_connect、accept、read、write、shutdown_write、peer_addr 六形态，均借用 token（read 独占借用调用方数组，write 共享借用数组并带 Int 偏移），系统调用仍只在 `llvm/runtime/net.rs` 及其 `stream`、`io` 子模块。[NET2 未连接 UDP](../archive/specs/0992-net2-udp-datagram.md)再追加 UdpOpen、SendTo、ReceiveFrom 三形态：UdpOpen 只收地址标量；SendTo 共享借用 token 与数组并带目标地址标量；ReceiveFrom 共享借用 token、以两个互不相同的 Exclusive loan 独占借用调用方数组与 20 字节来源数组。`udp_open` 与 `tcp_open` 共用 `define_open`，数据报分支不设 `SO_REUSEADDR`、不 listen，IPv6 设仅 IPv6，macOS 另设 `FD_CLOEXEC` 与 `SO_SNDBUF = 65535`；`UdpSocket` 在绑定时保存地址族，四个 `sendTo` 重载都在区间、端口、scope 检查后及时限判定前拒绝不同族的目标。`llvm/runtime/net/datagram.rs` 的 `send_to` 用 getsockname 复核地址族，一次 sendto 只在 EINTR 时重试，EMSGSIZE 映射为内部状态 -10（标准源归 InvalidInput），短发送为 Other；`receive_from` 用一次 `recvmsg` 并读 `MSG_TRUNC`，先验证计数再解码来源，来源不可表示时返回状态码而不写部分地址。[NET3 已连接 UDP 与区间读写](../archive/specs/1031-net3-udp-connect-range-write.md)（Guide v0.94 启用，见 [v0.94 启用账本](../archive/migrations/v0.94-enablement.md)）再追加 WriteRange、ReadRange、SendToRange、UdpConnect、Send 五形态：区间形态带两个 Int 端点，helper 先按数组真实长度复查 `0 ≤ start ≤ end ≤ length`（越界返回 InvalidInput、不调用宿主），区间变体与原 helper 由同一生成函数产出；`udp_connect` 是 `define_open` 的第三种 socket 种类，只把 bind 换成 connect；`llvm/runtime/net/connected.rs` 的 `send` 一次 send 只在 EINTR 时重试、EMSGSIZE 为内部状态 -10、短发送为 Other；已连接接收复用 ReceiveFrom。[NET3 主机名解析](../archive/specs/1032-net3-host-resolution.md)（Guide v0.94 启用）再追加不取 token 的 Resolve 形态：共享借用 String 主机名、独占借用 64 × 19 字节地址数组，结果 Long。`llvm/runtime/net/resolve.rs` 一次 `getaddrinfo`（`AF_UNSPEC`、`SOCK_STREAM`、flags 0、服务参数 NULL），按链表顺序只取无 scope 的 IPv4/IPv6、逐字节去重、至多 64 条，成功路径恰好一次 `freeaddrinfo`；`struct addrinfo` 偏移取自构建时 `libc` 结构体，EAI 码按目标系统分表，NONAME/NODATA/ADDRFAMILY 映射为内部状态 -12（标准源公开为 `HostNotFound`），AGAIN/FAIL/MEMORY/SYSTEM 为 -13..-16（公开为 Other）。`TcpStream.connectHost` 在标准源内对解析结果逐个调用 tcp_connect，循环只携带标量。[NET3 带 scope 的 IPv6](../archive/specs/1033-net3-scoped-ipv6.md)（Guide v0.94 启用）不新增形态：六个端点原语（tcp_open、tcp_connect、udp_open、udp_connect、send_to、send_to_range）的末位端点字由 Int 加宽为 Long（`scope << 32 | family << 16 | port`），`encode_endpoint` 把 scope 写入 `sin6_scope_id`；local_addr/peer_addr 的地址数组扩为 23 字节、ReceiveFrom 的来源数组扩为 24 字节（`[19..23)` 为网络序 scope，截断标志在 `[23]`），`emit_raw_address` 如实写出非零 scope 而不再返回 Unsupported；resolve 条目仍为 19 字节并跳过带 scope 的结果。scope 的合法性（非零、只用于 `fe80::/10`）只在标准源检查；ENODEV/ENXIO 并入 AddressNotAvailable。[NET3 socket 超时运行时](../archive/specs/1034-net3-timeouts-runtime.md)（Guide v0.97 启用公开超时接口）再追加 Deadline、TcpConnectTimed、AcceptTimed、ReadTimed、WriteTimed、ReceiveFromTimed 六形态：Deadline 取 Long 纳秒时长、读 `CLOCK_MONOTONIC` 饱和相加；其余五形态的 loan 与操作数同各自的无时限（区间）形态，末尾多一个 Long 绝对截止时间；合流 scope 后 TcpConnectTimed 的端点字同样为 Long 并经同一 `encode_endpoint`，ReceiveFromTimed 用 24 字节来源数组。`llvm/runtime/net/deadline.rs` 的等待循环先比较时钟（到期即内部状态 -11、不调用 `poll`），剩余时间向上取整为毫秒、截到 `INT_MAX`，`poll` 超时或 EINTR 都重读时钟；就绪后以 `MSG_DONTWAIT` 做一次 recv/recvmsg；带时限的 send 另在那一次 send 前后用 `fcntl` 临时打开 `O_NONBLOCK`，并在成功、EAGAIN 与失败的每条路径上恢复原标志（XNU 的 send 不理会 `MSG_DONTWAIT`，两宿主走同一路径，`MSG_DONTWAIT` 仍保留）；EAGAIN 回到等待。带时限 connect 用非阻塞描述符、`poll(POLLOUT)` 与 `SO_ERROR`，超时在运行时内关闭描述符；监听器创建时即设 `O_NONBLOCK`，无时限 accept 走不带截止时间的同一等待循环，macOS 清除 accept 描述符继承的 `O_NONBLOCK`，`SO_NOSIGPIPE` 则设在监听器上由 accept 描述符继承（对端已重置的描述符不接受 setsockopt），accept 之后只补 `FD_CLOEXEC`。标准源以 `netTimed*` 私有入口承载语义，-11 映射为 `NetErrorKind.TimedOut`「timed out」；七个带 `timeout: koven.time.Duration` 的公开重载（connect、accept、read、write、writeAll、receiveFrom、已连接 UDP 的 receive）只以 `inWholeNanoseconds` 转调这些入口，不新增 SSA 形态。[NET3 剩余超时重载](../archive/specs/1044-net3-remaining-timeouts.md)（Guide v0.98 启用八个公开重载）再追加 SendToTimed、SendTimed 两形态：loan 与操作数同 SendToRange／Send，末尾多一个 Long 截止时间；`send_to_timed`／`send_timed` 由 `define_send_to`／`define_send` 的带时限变体产出，输入检查先于时限，就绪后的一次发送与 `write_timed` 共用 `deadline.rs` 的 `emit_nonblocking_send`；`define_address_query` 与 `emit_raw_address` 移入 `runtime/net/address.rs`。区间读写与 `connectHost` 的带时限重载只在标准源接线（`connectHost` 一个截止时间覆盖整次调用、按剩余地址平分），不新增形态。[NET3 主机名解析超时](../archive/specs/1045-net3-resolve-timeout.md)（Guide v0.100 启用带时限 `resolve` 与 `connectHost` 的解析时限）再追加 ResolveTimed 形态：借用同 Resolve，末尾多一个 Long 截止时间；`net/resolve_timed.rs` 每次起一个 detach 的工作线程跑 `getaddrinfo`，与调用方经引用计数共享块与一对管道交接，调用方以同一等待循环等到截止时间，到期放弃（工作线程跑完后自行释放），进程级放弃计数达 64 时返回内部状态 -17；`resolve.rs` 拆出 `resolve_rejected` 与 `resolve_finish` 由两种解析共用。
- 具名根与 this 的普通类字段作为 `?.` 接收者时按投影事实借用，读完或判空汇合后从叶到根结束借用。临时构造或普通调用返回的父对象根据投影根及唯一清理事实在读取后释放，透明分组不延长其生命周期。Elvis 左侧的普通调用可在借用单个具名类实参后交付 Copyable 可空结果。pointer-like nullable handle；触及 nullable 且落在迁移子集内的函数改由[所有权细化层](ownership-refinement.md)lowering；
- source-qualified drop、loan、Value delivery 和 multi-file entry。

lowerer 只接受它能证明的 concrete layout 和 runtime recipe。缺少 frontend fact、身份不一致或不支持的
concrete 表示返回带 source origin 的 typed error，而不是生成猜测性 IR。借用 wrapper 核对外层 return-origin 后透过 Group 使用真实 Call；unit 保留 source-qualified 身份，以完整参数帧建立 owner.field 来源 loan 并延续到结果 loan 终止。SPEC-0290 的有界回归（历史证据从 [Archive](../archive/README.md) 按需追溯）不扩大复杂 CFG 或投影支持。 借用结果仍存活时移动源的原拒绝消费者已走 strict Unit，固定完整 L0135、原冲突来源和 Unit 追加的参数标签；其余 Legacy wrapper 与校验顺序见证保留。

普通 `lower_owned_unit_with_entry` 消费[封闭 view](pipeline-and-workspace.md#普通-owned-unit-交接)，直接进入原私有 driver/planner，不再建立交接 index。
旧 lower/planner adapter 保留原签名与受限可见性，各经一次 factory；私有 driver 只读取同链 types/ownership facts。
两种 view 错误仍映射原 lowering kind 与 None span；[中立支撑](lowering-support.md)保留原错误路径，不新增公开 SSA/planner API。
常量 lowering 独立校验身份后共享原 driver；公开常量 native 仍消费专用 capability，不转换为普通 view。

实现入口：`crates/lang-codegen/src/ssa/unit_plan.rs`、`unit_lower.rs` 及对应子模块；构造/Rc与String表达式lowering分列私有 `lower_frontend/{construction,string}.rs`。完整 refine call 求值/cleanup 位于私有 `refine/build/expression/call.rs`；既有 cfg(test) 的 `lower_frontend/control/merge.rs` 承载 exit-role/columns 汇合，根私有 MergeSlot 绑定保留 map_frames 间接消费者，不改生产路由或准入。

## LLVM 与 ABI 边界

`lang-codegen::llvm` 是 LLVM 细节的唯一边界。type map 将已验证 SSA type 映射为 target type；layout
预检在构造 LLVM 复合类型前检查 size、alignment、stride 和算术溢出。根位置和枚举载荷位置在函数入口分配栈槽，仍在原指令处写入当前值。模块生成后由 `require_entry_slots` 拒绝位于非入口块的 `alloca`。

当前 ABI 要点：

- Borrow/Inout 以 pointer-like loan operand 传递，Value 按具体表示传递；instance receiver 位于显式
  argument 之前，整值替换见[细化层的 Inout 整值替换](ownership-refinement.md#inout-整值替换)。
- ordinary class、Box、Rc 和 String 使用明确的 owner/runtime 表示；value class 和 enum 使用 concrete
  aggregate/tagged 表示。Unit 规划沿资源枚举各 case、Box 和 Rc（含可空句柄）的具体载荷登记隐藏 deinit；具体类的静态接口关系不改变字段布局及析构实例身份。运行时跳过 null，只清理活动 tag 对应的载荷；Rc 仅在最后一个强引用释放时清理载荷。 Rc 的调用借用与可空证明均指向句柄槽；owned Rc? 在直接判空或取反的非空 If 臂可转交同一证明。空臂提前退出且后续有非空使用时，合流可保留唯一正常前驱的活跃证明槽；写入或消费 owner 时先结束证明。具名自有 String? 的共享非空读取复用该合流，见 [SPEC-0839](../archive/specs/0839-owned-nullable-string-continuation.md)。共享借入的 Rc? 从父 loan 指向的原始句柄槽判空，非空边建立同槽的共享子 loan；短路及正常分支合流只保留仍可用的非空证明。独占借入的 Rc? 和 String? 也从原槽建立共享子证明，其中 String? 使用原有指针 niche；RHS 上的共享读取完成后，替换或转交 inout 前先结束该证明。短路和布尔值合流按各边实际失效情况清理。以共享借入的 Rc? 或 String? 参数及具名 borrow val 作主体的 nullable when 也从原 loan 槽判空，分支内经已验证的 Observe 事实转交非空子 loan；String 的拼接、等值比较、println 和 clone 由各自的只读操作消费活动证明。若 String 运算左操作数取自非空证明，所有权检查在右操作数求值期间保持该读取，拒绝同槽的修改和独占转交。具名 nullable 绑定的子证明先于其词法 loan 结束；从非空证明建立的直接或调用返回子借用先于证明结束。借用返回调用的来源实参先建立共享子 loan；后续实参提前 return 时，按前端已求值的来源结束事实释放调用借用，再结束证明并按转移点清理资源。同一调用更早的 Rc 共享临时实参可沿该转移点清理；正常调用按 CallReturn 释放该临时 owner。载荷子借用和非空子 loan 均由 verifier 追踪父来源。多层 Rc 及字段投影按访问顺序建立共享 loan，读取、retain 或调用完成后按逆序结束。临时 Rc 的载荷复制、字段链和共享实参复用已有 payload place，沿前端清理点先结束借用，再释放句柄。接收者终止的边只执行已验证的前缀；正常 `share()` 路径先 retain，再结束临时接收者的所有权。短路两条正常边按前端条件清理事实交付同一可空 SSA 句柄槽，未形成句柄的边交付 null。HeapOwner payload 已接受 tagged union；Box 延迟定义 payload；可空指针可先引用已声明的 owner，SSA verifier 仍要求最终定义。Refine 从已验证的 MoveOnly 值类或枚举检查递归 Box 布局。两入口的具体非泛型 Box enum 已验证构造/运输/递归释放：简单 cases 2 次、四层树与 inline root 共 45 次分配/释放，逐指针计数；不证明解引用、generic 或 nullable 递归。
- drop glue 由 concrete type 递归生成；Rc retain/release、String allocation/free、container buffer、
  abort 和 stdout 通过集中 runtime helper 发出。借用 Map 的 `MapRequireValue` 自身登记缺 key 的 abort 依赖，不依靠同模块构造或打印间接带入。`println` 的字面量与动态 String 共用 `koven.println.write`（`llvm/runtime/stdout_write/println.rs`）：正文与 LF 作为两个 iovec 由一次 `writev` 提交，短写续写、EINTR 重试，零进展或其他错误由调用点按源码位置 abort；单次请求不超过 `INT_MAX`。会创建线程的模块在 abort 报告前后调用 `koven.abort.begin`/`koven.abort.end`（`llvm/runtime/abort/turns.rs`）：两个原子计数器按领号顺序逐份写出，最后一个写完者以 CAS 关闭领号并调用 `abort()`，其余线程停在 `pause`；时钟失败等不带报告的 abort 也走这条路径。没有线程的模块仍直接写出并 `abort()`，不增加符号。`exitProcess` 直接 `_exit`，不等待在途报告。见 [SPEC-1337](../specs/active/1337-concurrent-output.md)。
- nullable handle 使用 null niche 和条件 drop。[inline nullable](ownership-refinement.md#inline-nullable-布局)不强制成 pointer。[具名普通类的可空借用实参](../archive/specs/0779-borrowed-nullable-class-argument.md)复用原句柄槽，并在返回时先结束可空子借用。
- 一个 compilation unit 生成一个 LLVM module，并保留多 source DWARF 行映射；含源码参数或局部 `val`/`var` 绑定时切换为 `FullDebug` 并为标量、`String`（`{ bytes, length, capacity }` 结构体）与指针/借用变量（`DW_OP_deref`）发射 `DILocalVariable` 与 `LLVMDIBuilderInsertDeclareRecordBefore`。

[Unit 容器存储](unit-container-storage.md)记录单文件有界接入与 void ABI 隔离；长度桥及受检 buffer 分配位于私有 `llvm/runtime/buffer.rs`，RuntimeAbi 初始化/drop 分派仍留根，abort 只负责终止报告。
条件析构由 `llvm/runtime/inline_nullable.rs`、`llvm/runtime/map_result.rs` 直接承载；String 分配/stdout 由 `llvm/runtime/string.rs` 承载，原 `RuntimeAbi` 调用与 ABI 不变。

## Native object 与发布

`NativeUnitEntry` 的普通出口为 `emit_native_unit_object` / `emit_native_owned_unit_object`，常量出口为 `emit_native_constant_unit_object` / `emit_native_const_owned_unit_object`；两种 capability 不互换。 默认关闭的 [E2 显式能力](../specs/active/0341-shared-lowering-core.md#e2-默认关闭的显式完整-unit-能力)另行签发，并支持[同次分析多入口](../specs/active/0341-shared-lowering-core.md#e2-同次分析的显式多入口能力)的单 Program，以及[具名同 owner 窄入口](../specs/active/0341-shared-lowering-core.md#e2-具名同-owner-的封闭入口)，以及五 statement 的双具名 String owner 窄入口（按真实 End 匹配实参根，两个真实 Drop 分别消费），以及一个 named/一个 literal temporary 的混合入口（保留两类真实清理身份与实参次序）；四类入口的无插值 String 共用 frontend 原静态转义解码器，保留 UTF-8/NUL 实际字节及原 End/Drop 身份，仍拒绝插值；上述受限literal声明可按原源码次序交错，descriptor明确保留初始化顺序，emit/replay按原序建立值且独立映射scalar角色；caller四参数角色可按原签名列排列，入口仍按源码实参序求值并以原角色映射核ABI与清理；具名实参依原typed映射按源码序建立loan，仅最终调用按签名ABI列交付，原End/Drop源序不变；rounds复用原frontend整数literal解码，支持Int域内hex/binary/合法分隔符并保留原Span，仍拒绝运算表达式及非Int；Int/Boolean可在受限入口直接使用裸literal或与原scalar val混合，仅消费原planner已发布的同型Temporary loan End，Constant/root按源码实参处建立，调用ABI交付与String End/Drop身份不变，不扩nullable或Group；零参数显式Unit表达式体可沿同一原Call事实链形成受限入口，保留声明/body来源，不包装虚构Block或接受分支；同入口可按固定Pair证明顺序两次同instance全literal调用，每call独立完成全部End/Drop后再开始下一次，coverage与replay认领全部原调用，另以SharedNamedPair根证明单named owner跨同两call存活，首call不释放共享根、第二call末唯一原NamedDrop；SharedMixed独立域允许两call各自一个临时String，严格按原[firstTemp]及[secondTemp,named]次序释放，拒非对称混合；StaggeredNamedPair经定向双配置与strict验收，限定两plain named owner及两call，首call两不同根、次call同survivor，按原声明初始化并在各call原End后消费对应唯一NamedDrop；LateInitializedPair新增受限`call;val String;call`阶段根（定向双配置与strict已通过），首call完整临时清理后才按原位置形成晚owner，第二call同根双借用后原NamedDrop；仍拒其他跨调用owner组合及第三call；正式common路线新增固定Single/Pair的逐occurrence完整key→SSA绑定（双配置与strict已验收），同key旧域保持；新增私有DifferentTemporaryPair仅允许两个全literal调用不同已闭合E2callee（定向双配置与strict已验），逐位置原typed/fact/SSA双向映射，legacy共同key门仍拒None；DifferentSharedNamedPair受限支持一个plain named owner跨两个不同已闭合callee，根只初始化一次、按原8End及末唯一NamedDrop收束（原事实及双配置定向、strict已验），不扩late/staggered；独立DifferentSharedMixedPair限定不同callee各1named/1temporary，完整原Drop向量[tempA]/[tempB,named]及逐occurrence映射保持（原事实及双配置定向、strict已验）；独立DifferentStaggeredNamedPair限定两named root跨不同callee，首call两异root/次call同survivor，每point原单NamedDrop分别退役（原probe及双配置定向、strict已验）；DifferentLateInitializedPair仅不同callee的首全temporary调用→晚String val→次同named调用，保首完整清理后形成与原Drop向量（原probe及双配置定向、strict已验）；独立JointFinalNamedPair限定同callee两named root跨两call共同末退役，原声明序初始化和原末Drop顺序分开保留（原probe及双配置定向、strict已验）；DifferentJointFinalNamedPair将同一完整双根末退役证明受限用于两个不同闭合callee，逐原FullKey绑定且legacy拒None（probe及双配置定向、strict已验）；LateTemporarySharedPair限定同callee首两同Name、次一Name一temporary，原首空/末[temp,named]向量保持，反向仍拒（probe及双配置定向、strict已验）；EarlyTemporarySharedPair独立证明反向首temporary先退役而共享根继续供第二call使用，保持[temp]/[named]原点向量（probe及双配置定向、strict已验）；DifferentLateTemporarySharedPair受限证明两个不同闭合callee的SharedRoot→SharedMixed，保原完整[]/[temp,named]与逐occurrence身份（probe及双配置定向、strict已验）；不转换普通 owned、接受实验封包或自动接入 CLI。
旧 `NativeEntry`、`emit_native_object` 及专属私有转接已删除；私有 `lower_frontend` 和旧 checker 仍有真实测试消费者，未随门面机械删除。 普通整数越界、未解析名和非法break拒绝，以及原for-loop/String泛型成功消费者已改走strict Unit；其余真实旧入口见证保留。
普通与常量八参入口先执行用户 Into，再各经 factory 进入对应封闭 view；校验、reserve 与 emission 顺序见[交接流水线](pipeline-and-workspace.md#普通-owned-unit-交接)。

普通 unit 的 sibling reserve/commit/Drop 算法不变，失败由 RAII 清理 object 临时文件并保留旧目标。
CLI 的 linker/runner 与链接产物清理留宿主层；标准库源码仍作为普通 frontend input 进入同一 validated 链。
D10 的 fresh no-carry 审计另以原 sealed core fact 的对象身份连接单 while、Borrow String source 与 Borrow/Value Boolean flag 两参数（或恰另一个未用 Boolean，在原入口 CFG 首边不再运输）：单/双 body consumer 前后 source 段各可空或一次 consumer；同次最终 Program 复核原完整 CFG validator、实际类型与全部调用映射。另限定两个顺序 while 各自一或二个 consumer，可共用一个或分别使用两个 Boolean flag（Borrow/Value 模式按原完整两/三参数角色逐一匹配，source 始终 Borrow String）、前/中/后三个 source 段各可空或一次原 source consumer，以原 AST 顺序与完整 owned facts 整组核对一次最终 receipt/CFG 后原子发布两条来源边，任一缺证整组保缺口。该窄证明不提升旧 Partial loop lineage，不证明循环终止或一般迭代行为；三个及以上 body consumer、单段两次及以上 source consumer 仍保审计缺口。 Ordinary 双臂可带恰一次原 typed source 前消费（原入口 DirectCall 与 source 持续运输逐项核验），另限完整两/三参数 ABI（source Borrow String，其余 Boolean Borrow/Value）：两个独立原 Name 条件可在两参数时共用同一 Boolean 角色，三参数时必须各用不同角色且无未用参数，由原 ledger 及完整七块/实体/Unit Return 证书在最终 verifier 后原子认证；独立 tail-break 域另以原 sealed break wrapper、原 transfer/target/cleanup 与八块全 caller 证书证明两臂 End 后退出（完整三参数 ABI：source Borrow String、两个独立 Boolean 各 Borrow/Value，无 counter；入口和共同 exit 各可恰一次原 typed source 消费，两侧原 call/argument/loan ordinal 与全部双臂 acquisitions 联合去重，实际全边逐角色证明零迭代和 break 路径同根运输）；不以原 arm 局部 validate 冒充完整 caller，范围见 [SPEC-0341](../specs/active/0341-shared-lowering-core.md)。 D10 另以原 sealed bounded-counter wrapper 连接完整三个 ABI（source String 始终 Borrow，rounds Int 与 choose Boolean 各可 Borrow/Value）的初始化、guard 与减一更新；独立九角色全 caller 证书在原类型/alias/运输与完整 source ledger 后，仅静态核唯一原 CheckedSubtract 失败块的精确 Abort reason、常量一来源和更新 Span。旧普通全函数检查仍拒绝 Abort，成功 Int 回边与两臂 fresh 末 End 分别核验；不证明一般终止或执行失败路径。独立 counter-break 域另从原 sealed wrapper 与 stop Name 身份核完整三/四参数 ABI（三参数时 choose/stop 共用同 Boolean，四参数时各自独立且无未用参数；source String 始终 Borrow，rounds Int 与 Boolean 各可 Borrow/Value）和十二唯一角色，双臂 End 后 gate 分为直接 break exit 与 continued checked 两路；原 break Span/cleanup、零迭代出口、唯一 checked-failure 和全实体覆盖分别闭合；可在循环后恰一次原 typed source 消费，专属 ledger 联合两臂与后消费 ordinal，所有实际汇入边证明 finished/break 两路仅同根 source 进入唯一出口 DirectCall，不跨用 counter9 权限。
## 测试覆盖位置

SSA/lowering 覆盖位于 `unit_lower_*_tests.rs`、`*_operation_tests.rs` 和 LLVM 模块测试；aggregate/tagged、container/provider、scalar/borrowed_calls及ownership/places领域由原测试根加载私有子模块，通用harness/helper仍留各根；receiver的46项由原私有cfg(test)入口加载七个领域模块，见[搬迁验收](../archive/development/codegen-receiver-test-migration.md)。numeric proof 独立解析/Origin 坐标比较位于私有 `while_flow_tests/numeric_proof_contract/source_identity.rs`，唯一 Spans/only 及完整 CFG/资源证明留根，FQN 不变。
planner的48项保留私有cfg(test)入口与七域组织，见[plan验收](../archive/development/codegen-plan-test-migration.md)；native入口/object边界五项位于 `native_entry_tests.rs`，接口/委托14项与类接收者10项分列 `unit_interface_delegation_tests.rs`、`unit_class_receiver_tests.rs`，harness与唯一目录辅助仍留 `native/unit_tests.rs`；公共路径另由 `lang-cli` integration tests 覆盖，命令与扩大范围见[开发测试指南](../development/testing.md)。

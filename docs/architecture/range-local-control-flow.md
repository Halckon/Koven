# 范围绑定与有界局部控制流

> **性质**：当前实现事实 · **状态**：current · **读取时机**：修改新范围描述符的比较、局部if与正常短路能力门时 · **唯一真源**：`ssa/borrow_result_support`、两入口borrow-result与普通源码测试

[SPEC-0298](../archive/specs/0298-range-binding-local-control-flow.md)冻结首片只新增真实Int
`==`/`<`与有界statement-if。[SPEC-0315](../archive/specs/0315-range-int-comparisons.md)
补齐`!= <= > >=`；两操作数必须由typed facts证明为Int，比较结果另核Boolean；
五种既有Int算术保持原合同。gate仍扫描包含显式binding的最小完整函数。Unit 对已核实的局部 descriptor 和直接 metadata
child 另用词法及退出事实选择例外。普通 borrow 使用自身准入。

活跃绑定上的正常if必须是直接词法Block中的完整语句、有显式双ControlBody，且两arm只含Owned Unit
调用语句。该Block的全部直接borrow声明先于if，均须有NewRangeDescriptor、相同精确
origin、source continuation以及唯一`AfterStatement(Block)` end。scope选择只限定能力形状，
不从AST或最后一次read重算loan；构造处仍执行原call/argument/origin校验。

整个if子树只接Name、literal、Group、Prefix、普通Member、已放行Int Binary与纯文本String；
call结果另核Owned和Int/Boolean/Unit。Nothing、嵌套控制、lambda、赋值、nullable断言、
传播、索引、cast、safe member与插值不由首片开放；新if也不能位于循环或lambda内。
这不改变原来同root范围调用前缀的if/return支持。

普通 Unit 另支持一个经过既有词法结束证据核对的窄例外：直接块内新建根 Range，之后的
完整 `if` 一臂仅调用类型检查选中的标准 fatal `error("…")`，正常臂与后续语句读取
同一描述符，再将原 MoveOnly owner 移交给拥有型参数。准入绑定实际外部目标和受信任的 Abort
效果，拒绝同名本地函数、一般 `Nothing` 或额外语句。终止臂直接 Abort，不展开或排出清理；
正常臂沿用原清理，先结束保护借用、再结束来源借用，最后移交同一个 owner。
[定向回归](../../crates/lang-codegen/src/ssa/range_lowering_tests/local_control_abort_evidence.rs)
在 Rooted Unit 两种源码输入顺序核对普通 lowering、SSA 验证及 LLVM 生成；未运行原生程序。

函数体内以下标读取 `View` 元素时，该函数的局部视图绑定及其别名不再套用上述语法门
（[SPEC-1336](../specs/active/1336-view-copyable-index.md)）：来源仍须是具名根或字段路径，
描述符、来源借用与清理由 Refine 路径随基本块传递，并由 SSA 校验器逐边核对。
没有元素读取的函数维持原边界。
`for` 直接遍历 `borrow val` 绑定并从循环体 `return` 时，先归还元素与来源借用，再结束该绑定及其父视图，
最后析构来源 owner。只把视图传给调用、自身不读元素的函数仍受语法门约束。

真实CFG继续由原single linear-binding slots与unit carried-control运输descriptor Value、
protecting Loan、source loans及root owner，分支各自重绑定，合流显式核对slots。
verifier逐边核对精确descriptor/source配对和实际root能力；不存在按同类型猜来源的捷径。
结束消费原end facts：对应RangeEnd在其保留source BorrowEnd之前，root消费在全部活跃
依赖结束之后。root-flat child/sibling保留独立根能力，不依赖父metadata永久存活。

普通源码定向测试覆盖single及unit provider正/逆序，0315另比较literal/const fixture与
独立validated constant unit入口。比较在binding前/
期间/已结束后、双arm与合流继续读取，以及String/MoveOnly/Resource父子兄弟同根。
测试消费真实SSA/verifier与未改写LLVM/native，显式核对入边身份、结束顺序和正常析构输出；
可观察stdout不等同于完整泄漏或内存安全证明。直线源码的最后一次read后，即便仍在同一
词法块，已有受限last-use事实也可先结束descriptor及source；0315只消费该事实，不新增
终止规则，也不把statement-if所需的scope-end证明套给所有比较。

公共project CLI另覆盖六种Int比较；0315四比较各有basic/validated constant路径、三位置与
相等/正负极值的真实build/run。单文件CLI不加载range std，不以single codegen证据宣称
该CLI入口已支持同一导入源码。

[SPEC-0317](../archive/specs/0317-range-normal-short-circuit.md)另接通上述同根词法scope中
已建立描述符后的单层`&&`/`||`：两operand与结果均核typed Boolean；只选直接Boolean
局部initializer、直接statement-call的Boolean实参或既有bounded statement-if完整条件。
Boolean name/literal/Group/`!`、简单Int比较与正常Boolean call可用；比较内的checked
算术或一元`+/-`仍不在本片。call读取既有typed参数和receiver mode/copyability，拒绝
own MoveOnly、Inout、cross-thread、borrow/carrier result、FunctionValue和直接Nothing；
此“只读”指借用/交付效果，不限制正常println等IO。只读普通receiver仍受入口既有能力门：
single普通class方法保持UnsupportedNode，unit代表源码另验，不由0317补齐。
与已归档0316正常整合后，非泛型value-class Borrow receiver的owned Boolean方法可组合；
真实命名Copyable/MoveOnly receiver在LHS/RHS、三位置和五入口均有原版LLVM/native对照。
receiver独立Loan操作数只在所属调用边建立并在call-return结束，skip不建RHS loan；
owner按原Copyable支配值或逐边carrier规则保留，合流后唯一交付。原field/iteration/alias
receiver边界不由此扩大，Inout/own MoveOnly在短路能力门仍精确拒绝。

复用原CFG而非新增清理算法；RHS仅在选择边执行，metadata临时read loan在call-return结束，
继承Boolean Borrow参数保持原来源且不由callee return结束。更早同步Borrow View实参的
pending loan同时逐边运输，在合流外层调用后、RangeEnd前结束。普通源码已覆盖single、
unit basic/constant及provider正逆序、literal/const Never/Always、两op动态真值、String/
MoveOnly/Resource父子兄弟，公开project CLI也有basic/constant正常build/run。

binding前或结束后的短路、嵌套短路、String拼接及复杂RHS、value-if、分支新binding、条件/多来源、一般NLL、借用存储/
逃逸和更广循环组合仍是开放后继。0299专用nullable proof suffix、0300 Map owner carrier与
frontend/LLVM ABI未改；冻结首片不宣称整个0298广义目标完成。

Unit 的局部 descriptor 从 typed carrier call 和同源 source-loan 事实识别；直接 metadata
child 还要匹配真实父名称、同源同类型和相同根。两者可与取得前或正常结束后的直接
statement `if` 或独立 `return` 组合。正常路径须有唯一同源 `AfterStatement`，
控制转移的结束事实单独核对。活跃绑定只放行同一词法块中有精确 `ControlTransfer`
end 的独立 `return` 或受限 `if` 的裸 `return` 分支。独立 `return` 可带返回值，
操作数仍经过原能力检查。裸返回分支可用有或无花括号的写法，条件和正常调用仍受
有界控制流检查。每个绑定独立核对，
较晚建立的 child 可用取得前的词法证明。Refine 消费原结束事实并经 SSA verifier，
返回边依次结束子 loan、父 descriptor、来源 loan 和 owner，正常边保留继续使用所需状态。

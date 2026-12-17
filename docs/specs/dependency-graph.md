# Spec 依赖图

> **性质**：生成物（勿手改） · **状态**：current · **读取时机**：追溯 Spec 依赖拓扑时 · **唯一真源**：各 Spec 正文

由 `scripts/gen_spec_dag.py` 生成；只画拓扑结构，不含验收状态；状态见[README](README.md)。
重建时机：guide 版本启用或新增/迁移 draft Spec。
SVG 版本：[dependency-graph.svg](dependency-graph.svg)。

```mermaid
flowchart TD
ARCH(("已完成<br/>archive 657 份"))
subgraph Gactive["现行 active"]
  S0291["S0291<br/>非空只读 Map 构造与插入序共享存储"]
  S0333["S0333<br/>静态 Map 返回调用的双入口闭合"]
  S0341["S0341<br/>D10 统一 compilation-unit 检查与代码生成管线"]
  S0357["S0357<br/>String subject when 的 Unit 清理事实"]
  S0360["S0360<br/>String when 清理事实的 refinement 消费"]
  S0368["S0368<br/>可信文本扩展与 UTF-8 字节往返"]
  S0390["S0390<br/>预置 Linux CI 工具链镜像"]
  S0391["S0391<br/>Codegen 测试诊断落盘与有界失败摘要"]
  S0392["S0392<br/>编译器分层复审与前端合同修复"]
  S0511["S0511<br/>lang-lsp 显式工作区 manifest 加载与诊断源码片段上下文"]
  S0567["S0567<br/>v1 双宿主验收证据首片"]
  S0655["S0655<br/>F6 lang-codegen-kernel/direct_field_disjoint 直接字段/元素不相交性与常量取反折叠双轨证明"]
  S0656["S0656<br/>F6 lang-codegen-kernel/reborrow_end_gate 借用结束优先级裁决与唯一来源等价性双轨证明"]
  S0657["S0657<br/>F6 lang-codegen-kernel/element_swap_gate 元素投影提供者、借用冲突与 ProjectedSwap 准入双轨证明"]
  S0658["S0658<br/>F6 lang-codegen-kernel/receiver_field_gate 接收者字段读取、堆字段借用预检与交换来源双轨证明"]
  S0659["S0659<br/>F6 lang-codegen-kernel/root_exchange_gate 根交换精确来源、字段交换冲突与操作数不相交双轨证明"]
  S0660["S0660<br/>F6 lang-codegen-kernel/closure_root_take_gate 闭包 RootPlaceTake 就绪优先级与共享捕获准入双轨证明"]
  S0661["S0661<br/>F6 lang-codegen-kernel/borrow_return_gate BorrowReturn 预检优先级与借用调用参数门禁双轨证明"]
  S0662["S0662<br/>F6 lang-codegen-kernel/scoped_worker_gate 作用域可调用包打包形态与 Worker 签名头准入双轨证明"]
  S0663["S0663<br/>F6 lang-codegen-kernel/runtime_drop_glue_gate LLVM 运行时析构胶水类型分类与 free 依赖双轨证明"]
  S0664["S0664<br/>F6 lang-codegen-kernel/scalar_op_contract 浮点、比较、二元与检查算术操作契约双轨证明"]
  S0665["S0665<br/>F6 lang-codegen-kernel/storage_op_contract 存储交换、元素交换与可空借用存在性契约双轨证明"]
  S0666["S0666<br/>F6 lang-codegen-kernel/text_op_contract 字符串字面量、标量转串与字符串二元视图契约双轨证明"]
  S0667["S0667<br/>F6 lang-codegen-kernel/abi_boundary_binding KovenNative 返回终结符与调用参数角色绑定双轨证明"]
  S0668["S0668<br/>F6 lang-codegen-kernel/function_header_gate 函数头、非返回约束与非空边证明封闭性门禁双轨证明"]
  S0669["S0669<br/>F6 lang-codegen-kernel/provider_lease_gate Map 游标租约校验、入口定义可用性与不动点预算双轨证明"]
  S0670["S0670<br/>F6 lang-codegen-kernel/invariant_loop_phase 不变游标循环四块拓扑与退役阶段状态机双轨证明"]
  S0671["S0671<br/>F6 lang-codegen-kernel/nested_carrier_gate 嵌套封闭载体签名、调用洁净度与三分支完备门禁双轨证明"]
  S0672["S0672<br/>F6 lang-codegen-kernel/rhs_join_gate RHS 局部所有权汇合签名、菱形拓扑与终结序列双轨证明"]
  S0673["S0673<br/>F6 lang-codegen-kernel/ownership_consume_gate 值消费错误优先级、线性跨块 live-in 支配与退出借用保留双轨证明"]
  S0674["S0674<br/>F6 lang-codegen-kernel/exclusive_loan_conflict 独占 Place 借用冲突、可空借用分支优先级与回写守卫双轨证明"]
  S0675["S0675<br/>F6 lang-codegen-kernel/closure_escape_gate 闭包逃逸写入覆写/单调性、结果类型上界与投影 Place 门禁双轨证明"]
  S0676["S0676<br/>F6 lang-codegen-kernel/integer_fits_bound 整数位宽适配无溢出边界、位运算宽度与 Int 规范宽度双轨证明"]
  S0677["S0677<br/>F6 lang-codegen-kernel/container_access_contract 顺序容器长度、元素投影独占限制与可变替换契约双轨证明"]
  S0678["S0678<br/>F6 lang-codegen-kernel/loan_mutation_contract LoanMutate/LoanReplace 互斥、SharedReborrow 字符串 Niche 与 Consume/Drop 契约双轨证明"]
  S0681["S0681<br/>Box.value 的只读前端投影"]
  S0682["S0682<br/>借用容器字段的 Copyable getOrNull"]
  S0685["S0685<br/>自有 Box 的原生只读载荷"]
  S0689["S0689<br/>Box 拆箱调用的前端所有权交接"]
  S0691["S0691<br/>Box 载荷读取与共享借用教程"]
  S0693["S0693<br/>Rc 内联资源载荷的共享字段读取"]
  S0700["S0700<br/>包装具体错误值的可执行教程"]
  S0701["S0701<br/>Box 拆箱的原生所有权转移"]
  S0719["S0719<br/>Inout 接收者的 MutableList 字段追加"]
  S0722["S0722<br/>Preview 卸载失败后的版本一致性"]
  S0727["S0727<br/>Result 后缀传播的顺序容器成功值"]
  S0731["S0731<br/>公开 String 文本分段与十进制解析"]
  S0732["S0732<br/>校正 Result 入口探针的 Unit 值"]
  S0733["S0733<br/>Preview 管理根首次初始化失败后可重试"]
  S0737["S0737<br/>公开文本分段与数字记录教程"]
  S0740["S0740<br/>Result 后缀传播的 Copyable 值类成功值"]
  S0741["S0741<br/>标准库 Result 丢弃诊断教程"]
  S0742["S0742<br/>Result 组合中的内联可空值类字段"]
  S0745["S0745<br/>Preview 本地版本管理生命周期证据"]
  S0746["S0746<br/>活动 Result 字符串字段的显式复制"]
  S0747["S0747<br/>内建 Boolean 和 Char 的可空等值"]
  S0749["S0749<br/>直接读取 Result 传播后的值类字段"]
  S0750["S0750<br/>正式 v1 发布回执要求双宿主版本管理证据"]
  S0751["S0751<br/>活动 Result 错误载荷的名义 Display 插值"]
  S0752["S0752<br/>Copyable 值类的 Float 与 Double 字段投影"]
  S0756["S0756<br/>Result 后缀传播的非泛型 Copyable 枚举成功值"]
  S0758["S0758<br/>具名可空标量的 Elvis 与插值"]
  S0760["S0760<br/>Map 标量查询直接接 Elvis"]
  S0764["S0764<br/>Refine 复用普通类的可空自引用字段布局"]
  S0766["S0766<br/>Preview 安装的归档快照路径"]
  S0770["S0770<br/>损坏 Preview 包及 manifest 的管理器诊断"]
  S0778["S0778<br/>Unit 的可空存储交付"]
  S0779["S0779<br/>具名普通类所有者的可空借用实参"]
  S0781["S0781<br/>Result 可空 Unit 成功值的传播"]
  S0784["S0784<br/>Result 构造成功字段接收裸 Unit"]
  S0785["S0785<br/>Result 可空 String 成功值的传播"]
  S0788["S0788<br/>浮点局部变量的复合赋值"]
  S0789["S0789<br/>可空 String 的 Result 传播沿用既有错误准入"]
  S0797["S0797<br/>复制 Result 的可空 Unit 成功值"]
  S0805["S0805<br/>接通双宿主 Preview 归档离线验收"]
  S0807["S0807<br/>Conformance 离线回执绑定入口命令"]
  S0808["S0808<br/>Conformance 离线回执重建项目变换"]
  S0809["S0809<br/>在 Conformance 主干核验预期 Abort 输出"]
  S0811["S0811<br/>接通正式候选离线证据门禁"]
  S0812["S0812<br/>核对 Linux ASan/LSan 的 V1 程序归档"]
  S0813["S0813<br/>核对同一次 GitHub Actions 的候选归档来源"]
  S0814["S0814<br/>Copyable value class 结构等值"]
  S0815["S0815<br/>内联可空整数等值"]
  S0816["S0816<br/>Result 的异成功类型传播教程"]
  S0817["S0817<br/>八种整数的不终止转换"]
  S0818["S0818<br/>静态 companion 函数的原生调用"]
  S0819["S0819<br/>八种整数的 checked 运算"]
  S0820["S0820<br/>Conformance 核对前端主诊断位置"]
  S0821["S0821<br/>Copyable 枚举的 Map 键"]
  S0822["S0822<br/>Result 的一层嵌套与具体泛型枚举"]
  S0823["S0823<br/>含 String 载荷的枚举 Map 键"]
  S0824["S0824<br/>活动 Result 字段的 Display 插值"]
  S0825["S0825<br/>活动 Result 分支返回原载体"]
  S0826["S0826<br/>枚举活动值类字段的 Display 插值"]
  S0827["S0827<br/>含结构值类的 MoveOnly 枚举 Map 键"]
  S0828["S0828<br/>读取值类中的 Copyable 枚举字段"]
  S0829["S0829<br/>含值类的 Copyable 枚举 Map 键"]
  S0830["S0830<br/>格式化活动 Result 的原错误字段"]
  S0831["S0831<br/>标准 Path.join 词法拼接"]
  S0832["S0832<br/>标准 Pair 与中缀构造"]
  S0833["S0833<br/>含 Copyable 枚举字段的值类 Map 键"]
  S0834["S0834<br/>Copyable 枚举与含枚举字段值类的普通等值"]
  S0836["S0836<br/>含内联值类载荷的 Copyable 枚举等值"]
  S0837["S0837<br/>无接收者的顶层普通函数引用"]
  S0838["S0838<br/>活动 Result.Ok 字段的顺序借用迭代"]
  S0839["S0839<br/>自有可空 String 经判空早退后的继续读取"]
  S0840["S0840<br/>顺序迭代元素直接 String 字段的同步共享实参"]
  S0841["S0841<br/>顺序容器 Copyable 聚合的 Elvis 回退"]
  S0842["S0842<br/>无库缓冲的 stdout 写入与刷新"]
  S0843["S0843<br/>Map 整数 Range 查询接 Elvis"]
  S0844["S0844<br/>闭合 Copyable 泛型值类作 Map 键"]
  S0845["S0845<br/>Map 的 Copyable 值类和枚举查询接 Elvis"]
  S0846["S0846<br/>进程入口显示内建标量错误"]
  S0847["S0847<br/>含闭合泛型字段的非泛型 Map 键"]
  S0848["S0848<br/>闭合泛型 Copyable 枚举 Map 键"]
  S0850["S0850<br/>V1 程序 sanitizer 见证绑定入口布局"]
  S0851["S0851<br/>Preview 归档拒绝文件与父目录冲突"]
  S0852["S0852<br/>具名泛型类的列表字段作为共享调用实参"]
  S0853["S0853<br/>Preview 验收命令记录实际环境"]
  S0854["S0854<br/>Linux 程序证据核对导出测试命令"]
  S0855["S0855<br/>值类字段的直接 Display 调用"]
  S0856["S0856<br/>Preview 依赖安装先核对支持的 Ubuntu 版本"]
  S0857["S0857<br/>Map 中缀包含性检查"]
  S0858["S0858<br/>L21 的 Unit 结果载荷"]
  S0859["S0859<br/>L21 的 String 错误 Result 进程入口"]
  S0860["S0860<br/>嵌套 Copyable 枚举的结构等值"]
  S0861["S0861<br/>L21 的直接名义 Display 进程入口"]
  S0862["S0862<br/>N08 的 Result 后缀传播"]
  S0863["S0863<br/>八种整数的 Map 键"]
  S0864["S0864<br/>kovenc run 转发失败时保留子进程退出状态"]
  S0865["S0865<br/>结构化 value class 的 Map 键"]
  S0866["S0866<br/>Result 传播 Copyable 名义错误值"]
  S0867["S0867<br/>Result 后缀传播的标量和拥有型枚举错误"]
  S0868["S0868<br/>整数 Range 的 Map 键"]
  S0869["S0869<br/>浮点顺序容器与 Map 值的原生存储"]
  S0870["S0870<br/>Map 可空标量的非终止访问"]
  S0871["S0871<br/>V3 原始预期 Abort 探针的 sanitizer 验收"]
  S0872["S0872<br/>V3 原始正常返回探针的批量 sanitizer 验收"]
  S0873["S0873<br/>Copyable 顺序容器的 getOrNull"]
  S0874["S0874<br/>顺序容器 getOrNull 的 Unit 与 Copyable 枚举"]
  S0875["S0875<br/>v1 正常返回探针批次的发布证据"]
  S0876["S0876<br/>顺序容器 getOrNull 下标中的 Result 传播"]
  S0877["S0877<br/>Float 与 Double 的 Display 文本"]
  S0878["S0878<br/>无库缓冲的 stderr 写入与刷新"]
  S0879["S0879<br/>基础数学 koven.math"]
  S0880["S0880<br/>constructor 类型实参先读 expected type"]
  S0881["S0881<br/>Float 与 Double 常量"]
  S0882["S0882<br/>浮点与整数的显式转换"]
  S0883["S0883<br/>Char 码点"]
  S0884["S0884<br/>Guide v0.54–v0.60 新能力的 conformance 探针"]
  S0885["S0885<br/>二元运算中整数字面量随对侧定型"]
  S0886["S0886<br/>koven.text 字节级查询与 parseInt"]
  S0887["S0887<br/>Box 访问面与 case 类型测试措辞同步"]
  S0888["S0888<br/>tour 数值与文本示例及 README 实测校正"]
  S0889["S0889<br/>thread 结果类型统一为 T"]
  S0890["S0890<br/>已有主体诊断时保留 deferred 成员根因"]
  S0891["S0891<br/>Copyable 可空标量参数的 Elvis 原生交付"]
  S0892["S0892<br/>普通泛型 class 的 MutableList 字段布局"]
  S0893["S0893<br/>Char 主体的 when 原生等值匹配"]
  S0894["S0894<br/>F6 codegen 内核与 v1 刷新分支语义对齐"]
  S0895["S0895<br/>受限线程 API 归入 koven.concurrent"]
  S0896["S0896<br/>Equatable 泛型上界"]
  S0897["S0897<br/>相等运算的 Equatable 准入"]
  S0898["S0898<br/>project manifest 语言版本字段"]
  S0899["S0899<br/>教程补充 Equatable 上界与语言版本字段"]
  S0900["S0900<br/>Comparable 泛型上界"]
  S0901["S0901<br/>更新 fresh publication 回滚测试的不支持见证"]
  S0902["S0902<br/>范围算法教程对齐双入口标准库加载"]
  S0903["S0903<br/>String 与整数 checkedPlus 的同名分派"]
  S0904["S0904<br/>顺序容器 Copyable 标量的 Elvis 回退"]
  S0905["S0905<br/>Result 可空标量成功值的传播"]
  S0906["S0906<br/>koven.text trim 系列"]
  S0907["S0907<br/>koven.text toCharArray"]
  S0908["S0908<br/>Rc 载荷 String 字段作为拼接操作数"]
  S0909["S0909<br/>? 失败边结束待定调用借用与活动视图"]
  S0910["S0910<br/>V1 验收程序源对齐现行 Guide"]
  S0911["S0911<br/>编译管线运行在固定大栈线程"]
  S0912["S0912<br/>lambda 与 callable view 的 inout 参数"]
  S0913["S0913<br/>koven.text StringBuilder 与 buildString"]
  S0914["S0914<br/>无参 lambda 尾值参与泛型推导"]
  S0927["S0927<br/>NET0 socket owner、release token 与平台适配层"]
  S0931["S0931<br/>安全调用 ?.（Copyable 结果切片）"]
  S0932["S0932<br/>MoveOnly Result 传播与借用 class 字段实参的 Refine 支持"]
  S0933["S0933<br/>条件分支消费资源接收者及 Result 错误退出"]
  S0934["S0934<br/>普通 class 的字段返回清理与 String 插值借用"]
  S0935["S0935<br/>MoveOnly enum 的消费式匹配"]
  S0937["S0937<br/>tour 补齐安全调用、文件读写与线程 channel"]
  S0938["S0938<br/>标准错误类型实现 Display"]
  S0940["S0940<br/>普通借用接收者与具名 Result 清理的 Refine 路由"]
  S0941["S0941<br/>借入数组写入与活动 Result 字段的 Refine 支持"]
  S0942["S0942<br/>koven.io.stdin.readLine"]
  S0943["S0943<br/>条件消费前的资源获取与可失败借用观察"]
  S0944["S0944<br/>可实测的已知限制页"]
  S0945["S0945<br/>Result 活动 String? 载荷的直接判空"]
  S0946["S0946<br/>普通类的可空标量字段布局"]
  S0947["S0947<br/>object 成员调用与后缀 ? 同处一个函数的 Refine 支持"]
  S0951["S0951<br/>泛型 class 的 companion 泛型工厂原生构建"]
  S0952["S0952<br/>多层成员路径字段赋值的 Refine 支持"]
  S0953["S0953<br/>Linux ASan/LSan 覆盖全部 run_ok probe"]
  S0954["S0954<br/>可空标量主体的 when 与调用临时值的 ?. 接收者"]
  S0961["S0961<br/>字段投影 receiver 与元素字段实参的内部错误"]
  S0962["S0962<br/>Comparable 的 Char、浮点实例与 String 排序"]
  S0963["S0963<br/>L11 泛型资源轨道核对与 p27_thread 语料勘误"]
  S0964["S0964<br/>owned Elvis 作调用实参、在循环体内与读取收窄局部的回退"]
  S0966["S0966<br/>可信扩展声明统一基底"]
  S0967["S0967<br/>lambda 结果参与泛型推导（S2）"]
  S0968["S0968<br/>非空 mapOf / mutableMapOf（S6）"]
  S0969["S0969<br/>koven.system.exitProcess"]
  S0971["S0971<br/>NET1 同步 TCP 流"]
  S0972["S0972<br/>forEach 与集合高层基础 API（L16，不含 first/last）"]
  S0973["S0973<br/>顺序容器包含性 in / !in（F7）"]
  S0974["S0974<br/>koven.math 的 pow 可信扩展（E8 部分）"]
  S0980["S0980<br/>owned 集合算法 S3 批次 A（map / fold / contains / indexOf）"]
  S0992["S0992<br/>NET2 同步未连接 UDP"]
  S1031["S1031<br/>NET3 已连接 UDP 与区间读写"]
  S1032["S1032<br/>NET3 主机名解析"]
  S1033["S1033<br/>NET3 带 scope 的 IPv6 地址"]
  S1034["S1034<br/>NET3 socket 超时运行时"]
end
subgraph Gdrafts_v043["v0.43（draft）"]
  S0292["S0292<br/>链内立即消费序列与 owned 结果"]
end
subgraph Gdrafts_v044["v0.44（draft）"]
  S0334["S0334<br/>String nullable 表示与 Map 组合 ABI 前置"]
  S0335["S0335<br/>Map Borrow 结果的 caller continuation 证明"]
  S0336["S0336<br/>Single 函数值的 owned Map 结果交付"]
  S0337["S0337<br/>Single Map 条件结果与重绑 owner 运输"]
  S0338["S0338<br/>Never 条件的普通求值与 provider 不获取"]
  S0339["S0339<br/>Unit 值实参与待决调用求值"]
  S0340["S0340<br/>名义类型 nullable retest view 的普通读取"]
end
S0341 --> S0933
S0341 --> S0934
S0341 --> S0940
S0368 --> S0731
S0368 --> S0785
S0368 --> S0934
S0392 --> S0788
S0567 --> S0805
S0567 --> S0807
S0567 --> S0808
S0567 --> S0809
S0567 --> S0820
S0567 --> S0872
S0655 --> S0656
S0656 --> S0657
S0657 --> S0658
S0658 --> S0659
S0659 --> S0660
S0660 --> S0661
S0661 --> S0662
S0662 --> S0663
S0663 --> S0664
S0664 --> S0665
S0665 --> S0666
S0666 --> S0667
S0667 --> S0668
S0668 --> S0669
S0669 --> S0670
S0670 --> S0671
S0671 --> S0672
S0672 --> S0673
S0673 --> S0674
S0674 --> S0675
S0675 --> S0676
S0676 --> S0677
S0677 --> S0678
S0681 --> S0685
S0681 --> S0689
S0685 --> S0691
S0685 --> S0701
S0689 --> S0701
S0727 --> S0838
S0731 --> S0700
S0731 --> S0737
S0731 --> S0741
S0731 --> S0860
S0731 --> S0903
S0740 --> S0742
S0740 --> S0749
S0742 --> S0749
S0745 --> S0750
S0746 --> S0831
S0756 --> S0822
S0756 --> S0824
S0756 --> S0826
S0756 --> S0828
S0760 --> S0843
S0760 --> S0904
S0764 --> S0779
S0764 --> S0946
S0766 --> S0770
S0778 --> S0781
S0778 --> S0784
S0778 --> S0797
S0781 --> S0784
S0781 --> S0785
S0781 --> S0797
S0785 --> S0789
S0789 --> S0945
S0805 --> S0745
S0805 --> S0851
S0805 --> S0853
S0805 --> S0856
S0812 --> S0850
S0812 --> S0854
S0812 --> S0875
S0813 --> S0745
S0813 --> S0750
S0813 --> S0871
S0813 --> S0875
S0814 --> S0834
S0814 --> S0844
S0815 --> S0747
S0815 --> S0817
S0817 --> S0758
S0817 --> S0819
S0818 --> S0951
S0819 --> S0903
S0821 --> S0823
S0821 --> S0827
S0821 --> S0829
S0821 --> S0833
S0821 --> S0848
S0823 --> S0827
S0824 --> S0826
S0824 --> S0941
S0825 --> S0830
S0826 --> S0828
S0826 --> S0829
S0826 --> S0836
S0827 --> S0829
S0828 --> S0833
S0829 --> S0836
S0830 --> S0751
S0830 --> S0855
S0831 --> S0842
S0833 --> S0834
S0834 --> S0836
S0836 --> S0860
S0837 --> S0852
S0838 --> S0840
S0839 --> S0751
S0840 --> S0855
S0841 --> S0843
S0841 --> S0845
S0842 --> S0878
S0843 --> S0845
S0844 --> S0847
S0844 --> S0848
S0850 --> S0854
S0857 --> S0821
S0858 --> S0859
S0859 --> S0732
S0859 --> S0831
S0859 --> S0846
S0859 --> S0861
S0861 --> S0825
S0861 --> S0830
S0861 --> S0846
S0862 --> S0727
S0862 --> S0740
S0862 --> S0756
S0862 --> S0822
S0862 --> S0825
S0862 --> S0866
S0862 --> S0905
S0862 --> S0932
S0862 --> S0933
S0862 --> S0940
S0863 --> S0865
S0863 --> S0868
S0865 --> S0760
S0865 --> S0821
S0865 --> S0823
S0865 --> S0827
S0865 --> S0833
S0865 --> S0844
S0865 --> S0847
S0865 --> S0868
S0866 --> S0740
S0867 --> S0727
S0867 --> S0756
S0867 --> S0822
S0867 --> S0824
S0867 --> S0866
S0867 --> S0876
S0867 --> S0905
S0868 --> S0821
S0869 --> S0870
S0872 --> S0875
S0872 --> S0953
S0873 --> S0682
S0873 --> S0874
S0873 --> S0876
S0873 --> S0904
S0874 --> S0778
S0874 --> S0841
S0875 --> S0884
S0877 --> S0884
S0883 --> S0884
S0886 --> S0906
S0889 --> S0895
S0891 --> S0758
S0891 --> S0760
S0891 --> S0904
S0892 --> S0719
S0893 --> S0954
S0895 --> S0896
S0896 --> S0897
S0900 --> S0962
S0903 --> S0839
S0904 --> S0841
S0905 --> S0742
S0905 --> S0781
S0905 --> S0797
S0906 --> S0907
S0908 --> S0909
S0909 --> S0910
S0909 --> S0947
S0912 --> S0913
S0927 --> S0971
S0927 --> S0992
S0927 --> S1031
S0927 --> S1032
S0927 --> S1033
S0927 --> S1034
S0931 --> S0954
S0932 --> S0943
S0932 --> S0945
S0932 --> S0961
S0932 --> S0971
S0933 --> S0943
S0933 --> S0971
S0935 --> S0971
S0940 --> S0961
S0943 --> S0971
S0971 --> S0992
S0971 --> S1031
S0971 --> S1032
S0971 --> S1033
S0971 --> S1034
S0992 --> S1031
S0992 --> S1032
S0992 --> S1033
S0992 --> S1034
S1031 --> S1033
S1031 --> S1034
S1032 --> S1033
ARCH --> S0292
ARCH --> S0333
ARCH --> S0334
ARCH --> S0335
ARCH --> S0336
ARCH --> S0337
ARCH --> S0338
ARCH --> S0339
ARCH --> S0340
ARCH --> S0341
ARCH --> S0655
ARCH --> S0731
ARCH --> S0733
ARCH --> S0741
ARCH --> S0746
ARCH --> S0766
ARCH --> S0770
ARCH --> S0805
ARCH --> S0809
ARCH --> S0814
ARCH --> S0817
ARCH --> S0818
ARCH --> S0837
ARCH --> S0853
ARCH --> S0856
ARCH --> S0858
ARCH --> S0862
ARCH --> S0864
ARCH --> S0871
ARCH --> S0872
ARCH --> S0932
ARCH --> S0941
ARCH --> S0947
ARCH --> S0952
ARCH --> S0953
ARCH --> S0954
ARCH --> S0963
ARCH --> S0964
```

## 节点链接

| 节点 | 分区 | 文档 |
|---|---|---|
| SPEC-0291 | active | [0291-readonly-map-construction.md](active/0291-readonly-map-construction.md) |
| SPEC-0333 | active | [0333-static-map-callers.md](active/0333-static-map-callers.md) |
| SPEC-0341 | active | [0341-shared-lowering-core.md](active/0341-shared-lowering-core.md) |
| SPEC-0357 | active | [0357-string-when-ownership-facts.md](active/0357-string-when-ownership-facts.md) |
| SPEC-0360 | active | [0360-string-when-refinement.md](active/0360-string-when-refinement.md) |
| SPEC-0368 | active | [0368-text-byte-foundation.md](active/0368-text-byte-foundation.md) |
| SPEC-0390 | active | [0390-prebuilt-ci-toolchain.md](active/0390-prebuilt-ci-toolchain.md) |
| SPEC-0391 | active | [0391-codegen-test-diagnostics.md](active/0391-codegen-test-diagnostics.md) |
| SPEC-0392 | active | [0392-compiler-layered-review.md](active/0392-compiler-layered-review.md) |
| SPEC-0511 | active | [0511-lsp-workspace-manifest-and-diagnostic-context.md](active/0511-lsp-workspace-manifest-and-diagnostic-context.md) |
| SPEC-0567 | active | [0567-v1-release-evidence.md](active/0567-v1-release-evidence.md) |
| SPEC-0655 | active | [0655-f6-codegen-direct-field-disjoint-machine-proof.md](active/0655-f6-codegen-direct-field-disjoint-machine-proof.md) |
| SPEC-0656 | active | [0656-f6-codegen-reborrow-end-gate-machine-proof.md](active/0656-f6-codegen-reborrow-end-gate-machine-proof.md) |
| SPEC-0657 | active | [0657-f6-codegen-element-swap-gate-machine-proof.md](active/0657-f6-codegen-element-swap-gate-machine-proof.md) |
| SPEC-0658 | active | [0658-f6-codegen-receiver-field-gate-machine-proof.md](active/0658-f6-codegen-receiver-field-gate-machine-proof.md) |
| SPEC-0659 | active | [0659-f6-codegen-root-exchange-gate-machine-proof.md](active/0659-f6-codegen-root-exchange-gate-machine-proof.md) |
| SPEC-0660 | active | [0660-f6-codegen-closure-root-take-machine-proof.md](active/0660-f6-codegen-closure-root-take-machine-proof.md) |
| SPEC-0661 | active | [0661-f6-codegen-borrow-return-gate-machine-proof.md](active/0661-f6-codegen-borrow-return-gate-machine-proof.md) |
| SPEC-0662 | active | [0662-f6-codegen-scoped-worker-gate-machine-proof.md](active/0662-f6-codegen-scoped-worker-gate-machine-proof.md) |
| SPEC-0663 | active | [0663-f6-codegen-runtime-drop-glue-machine-proof.md](active/0663-f6-codegen-runtime-drop-glue-machine-proof.md) |
| SPEC-0664 | active | [0664-f6-codegen-scalar-op-contract-machine-proof.md](active/0664-f6-codegen-scalar-op-contract-machine-proof.md) |
| SPEC-0665 | active | [0665-f6-codegen-storage-op-contract-machine-proof.md](active/0665-f6-codegen-storage-op-contract-machine-proof.md) |
| SPEC-0666 | active | [0666-f6-codegen-text-op-contract-machine-proof.md](active/0666-f6-codegen-text-op-contract-machine-proof.md) |
| SPEC-0667 | active | [0667-f6-codegen-abi-boundary-binding-machine-proof.md](active/0667-f6-codegen-abi-boundary-binding-machine-proof.md) |
| SPEC-0668 | active | [0668-f6-codegen-function-header-gate-machine-proof.md](active/0668-f6-codegen-function-header-gate-machine-proof.md) |
| SPEC-0669 | active | [0669-f6-codegen-provider-lease-gate-machine-proof.md](active/0669-f6-codegen-provider-lease-gate-machine-proof.md) |
| SPEC-0670 | active | [0670-f6-codegen-invariant-loop-phase-machine-proof.md](active/0670-f6-codegen-invariant-loop-phase-machine-proof.md) |
| SPEC-0671 | active | [0671-f6-codegen-nested-carrier-gate-machine-proof.md](active/0671-f6-codegen-nested-carrier-gate-machine-proof.md) |
| SPEC-0672 | active | [0672-f6-codegen-rhs-join-gate-machine-proof.md](active/0672-f6-codegen-rhs-join-gate-machine-proof.md) |
| SPEC-0673 | active | [0673-f6-codegen-ownership-consume-gate-machine-proof.md](active/0673-f6-codegen-ownership-consume-gate-machine-proof.md) |
| SPEC-0674 | active | [0674-f6-codegen-exclusive-loan-conflict-machine-proof.md](active/0674-f6-codegen-exclusive-loan-conflict-machine-proof.md) |
| SPEC-0675 | active | [0675-f6-codegen-closure-escape-gate-machine-proof.md](active/0675-f6-codegen-closure-escape-gate-machine-proof.md) |
| SPEC-0676 | active | [0676-f6-codegen-integer-fits-bound-machine-proof.md](active/0676-f6-codegen-integer-fits-bound-machine-proof.md) |
| SPEC-0677 | active | [0677-f6-codegen-container-access-contract-machine-proof.md](active/0677-f6-codegen-container-access-contract-machine-proof.md) |
| SPEC-0678 | active | [0678-f6-codegen-loan-mutation-contract-machine-proof.md](active/0678-f6-codegen-loan-mutation-contract-machine-proof.md) |
| SPEC-0681 | active | [0681-box-value-place.md](active/0681-box-value-place.md) |
| SPEC-0682 | active | [0682-projected-copyable-get-or-null.md](active/0682-projected-copyable-get-or-null.md) |
| SPEC-0685 | active | [0685-box-native-payload.md](active/0685-box-native-payload.md) |
| SPEC-0689 | active | [0689-box-unbox-ownership.md](active/0689-box-unbox-ownership.md) |
| SPEC-0691 | active | [0691-box-payload-tour.md](active/0691-box-payload-tour.md) |
| SPEC-0693 | active | [0693-rc-inline-payload-projection.md](active/0693-rc-inline-payload-projection.md) |
| SPEC-0700 | active | [0700-parse-setting-tour.md](active/0700-parse-setting-tour.md) |
| SPEC-0701 | active | [0701-box-unbox-ssa.md](active/0701-box-unbox-ssa.md) |
| SPEC-0719 | active | [0719-inout-mutable-list-field-append.md](active/0719-inout-mutable-list-field-append.md) |
| SPEC-0722 | active | [0722-preview-uninstall-consistency.md](active/0722-preview-uninstall-consistency.md) |
| SPEC-0727 | active | [0727-result-sequence-success.md](active/0727-result-sequence-success.md) |
| SPEC-0731 | active | [0731-public-text-segmentation.md](active/0731-public-text-segmentation.md) |
| SPEC-0732 | active | [0732-result-entry-oracle-unit.md](active/0732-result-entry-oracle-unit.md) |
| SPEC-0733 | active | [0733-preview-manager-initialization.md](active/0733-preview-manager-initialization.md) |
| SPEC-0737 | active | [0737-text-records-tour.md](active/0737-text-records-tour.md) |
| SPEC-0740 | active | [0740-copyable-value-class-result-success.md](active/0740-copyable-value-class-result-success.md) |
| SPEC-0741 | active | [0741-result-must-use-tour.md](active/0741-result-must-use-tour.md) |
| SPEC-0742 | active | [0742-inline-nullable-value-class-result-field.md](active/0742-inline-nullable-value-class-result-field.md) |
| SPEC-0745 | active | [0745-preview-management-lifecycle-evidence.md](active/0745-preview-management-lifecycle-evidence.md) |
| SPEC-0746 | active | [0746-active-result-string-clone.md](active/0746-active-result-string-clone.md) |
| SPEC-0747 | active | [0747-inline-nullable-boolean-char-equality.md](active/0747-inline-nullable-boolean-char-equality.md) |
| SPEC-0749 | active | [0749-direct-result-value-field-projection.md](active/0749-direct-result-value-field-projection.md) |
| SPEC-0750 | active | [0750-formal-release-lifecycle-gate.md](active/0750-formal-release-lifecycle-gate.md) |
| SPEC-0751 | active | [0751-active-nominal-payload-display.md](active/0751-active-nominal-payload-display.md) |
| SPEC-0752 | active | [0752-refined-floating-value-field-projection.md](active/0752-refined-floating-value-field-projection.md) |
| SPEC-0756 | active | [0756-copyable-enum-result-success.md](active/0756-copyable-enum-result-success.md) |
| SPEC-0758 | active | [0758-named-nullable-scalar-elvis.md](active/0758-named-nullable-scalar-elvis.md) |
| SPEC-0760 | active | [0760-copyable-map-lookup-elvis.md](active/0760-copyable-map-lookup-elvis.md) |
| SPEC-0764 | active | [0764-recursive-class-refine-storage.md](active/0764-recursive-class-refine-storage.md) |
| SPEC-0766 | active | [0766-preview-archive-snapshot-path.md](active/0766-preview-archive-snapshot-path.md) |
| SPEC-0770 | active | [0770-preview-malformed-package-diagnostics.md](active/0770-preview-malformed-package-diagnostics.md) |
| SPEC-0778 | active | [0778-unit-nullable-storage.md](active/0778-unit-nullable-storage.md) |
| SPEC-0779 | active | [0779-borrowed-nullable-class-argument.md](active/0779-borrowed-nullable-class-argument.md) |
| SPEC-0781 | active | [0781-nullable-unit-result-success.md](active/0781-nullable-unit-result-success.md) |
| SPEC-0784 | active | [0784-result-nullable-unit-construction.md](active/0784-result-nullable-unit-construction.md) |
| SPEC-0785 | active | [0785-nullable-string-result-success.md](active/0785-nullable-string-result-success.md) |
| SPEC-0788 | active | [0788-floating-local-compound-assignment.md](active/0788-floating-local-compound-assignment.md) |
| SPEC-0789 | active | [0789-nullable-string-result-error-identity.md](active/0789-nullable-string-result-error-identity.md) |
| SPEC-0797 | active | [0797-copyable-nullable-unit-result.md](active/0797-copyable-nullable-unit-result.md) |
| SPEC-0805 | active | [0805-preview-offline-verification.md](active/0805-preview-offline-verification.md) |
| SPEC-0807 | active | [0807-conformance-entry-command-evidence.md](active/0807-conformance-entry-command-evidence.md) |
| SPEC-0808 | active | [0808-conformance-project-transform-evidence.md](active/0808-conformance-project-transform-evidence.md) |
| SPEC-0809 | active | [0809-conformance-abort-oracle.md](active/0809-conformance-abort-oracle.md) |
| SPEC-0811 | active | [0811-offline-release-evidence.md](active/0811-offline-release-evidence.md) |
| SPEC-0812 | active | [0812-linux-program-sanitizer-evidence.md](active/0812-linux-program-sanitizer-evidence.md) |
| SPEC-0813 | active | [0813-actions-release-provenance.md](active/0813-actions-release-provenance.md) |
| SPEC-0814 | active | [0814-copyable-value-class-equality.md](active/0814-copyable-value-class-equality.md) |
| SPEC-0815 | active | [0815-inline-nullable-integer-equality.md](active/0815-inline-nullable-integer-equality.md) |
| SPEC-0816 | active | [0816-result-propagation-tour.md](active/0816-result-propagation-tour.md) |
| SPEC-0817 | active | [0817-integer-convert-or-null.md](active/0817-integer-convert-or-null.md) |
| SPEC-0818 | active | [0818-static-companion-native.md](active/0818-static-companion-native.md) |
| SPEC-0819 | active | [0819-checked-integer-arithmetic.md](active/0819-checked-integer-arithmetic.md) |
| SPEC-0820 | active | [0820-conformance-primary-diagnostic-ranges.md](active/0820-conformance-primary-diagnostic-ranges.md) |
| SPEC-0821 | active | [0821-copyable-enum-map-keys.md](active/0821-copyable-enum-map-keys.md) |
| SPEC-0822 | active | [0822-nested-and-concrete-enum-result.md](active/0822-nested-and-concrete-enum-result.md) |
| SPEC-0823 | active | [0823-string-enum-map-keys.md](active/0823-string-enum-map-keys.md) |
| SPEC-0824 | active | [0824-result-payload-display-interpolation.md](active/0824-result-payload-display-interpolation.md) |
| SPEC-0825 | active | [0825-active-result-carrier-return.md](active/0825-active-result-carrier-return.md) |
| SPEC-0826 | active | [0826-enum-value-display-interpolation.md](active/0826-enum-value-display-interpolation.md) |
| SPEC-0827 | active | [0827-move-only-enum-value-map-keys.md](active/0827-move-only-enum-value-map-keys.md) |
| SPEC-0828 | active | [0828-copyable-enum-value-class-field.md](active/0828-copyable-enum-value-class-field.md) |
| SPEC-0829 | active | [0829-copyable-enum-inline-value-map-keys.md](active/0829-copyable-enum-inline-value-map-keys.md) |
| SPEC-0830 | active | [0830-active-result-error-display.md](active/0830-active-result-error-display.md) |
| SPEC-0831 | active | [0831-path-join.md](active/0831-path-join.md) |
| SPEC-0832 | active | [0832-standard-pair-to.md](active/0832-standard-pair-to.md) |
| SPEC-0833 | active | [0833-value-class-enum-map-keys.md](active/0833-value-class-enum-map-keys.md) |
| SPEC-0834 | active | [0834-copyable-enum-value-equality.md](active/0834-copyable-enum-value-equality.md) |
| SPEC-0836 | active | [0836-inline-value-payload-equality.md](active/0836-inline-value-payload-equality.md) |
| SPEC-0837 | active | [0837-unbound-top-level-function-reference.md](active/0837-unbound-top-level-function-reference.md) |
| SPEC-0838 | active | [0838-result-success-sequential-iteration.md](active/0838-result-success-sequential-iteration.md) |
| SPEC-0839 | active | [0839-owned-nullable-string-continuation.md](active/0839-owned-nullable-string-continuation.md) |
| SPEC-0840 | active | [0840-sequential-element-string-field-borrow.md](active/0840-sequential-element-string-field-borrow.md) |
| SPEC-0841 | active | [0841-aggregate-get-or-null-elvis.md](active/0841-aggregate-get-or-null-elvis.md) |
| SPEC-0842 | active | [0842-unbuffered-stdout.md](active/0842-unbuffered-stdout.md) |
| SPEC-0843 | active | [0843-map-range-elvis.md](active/0843-map-range-elvis.md) |
| SPEC-0844 | active | [0844-concrete-generic-value-map-key.md](active/0844-concrete-generic-value-map-key.md) |
| SPEC-0845 | active | [0845-map-nominal-elvis.md](active/0845-map-nominal-elvis.md) |
| SPEC-0846 | active | [0846-scalar-result-process-entry.md](active/0846-scalar-result-process-entry.md) |
| SPEC-0847 | active | [0847-composed-generic-value-map-key.md](active/0847-composed-generic-value-map-key.md) |
| SPEC-0848 | active | [0848-concrete-generic-enum-map-key.md](active/0848-concrete-generic-enum-map-key.md) |
| SPEC-0850 | active | [0850-program-sanitizer-witness-layout.md](active/0850-program-sanitizer-witness-layout.md) |
| SPEC-0851 | active | [0851-preview-archive-file-parent.md](active/0851-preview-archive-file-parent.md) |
| SPEC-0852 | active | [0852-concrete-list-field-call-borrow.md](active/0852-concrete-list-field-call-borrow.md) |
| SPEC-0853 | active | [0853-preview-command-environment-evidence.md](active/0853-preview-command-environment-evidence.md) |
| SPEC-0854 | active | [0854-program-sanitizer-export-command.md](active/0854-program-sanitizer-export-command.md) |
| SPEC-0855 | active | [0855-value-class-field-direct-display.md](active/0855-value-class-field-direct-display.md) |
| SPEC-0856 | active | [0856-preview-bootstrap-platform-admission.md](active/0856-preview-bootstrap-platform-admission.md) |
| SPEC-0857 | active | [0857-map-membership.md](active/0857-map-membership.md) |
| SPEC-0858 | active | [0858-unit-result-carrier.md](active/0858-unit-result-carrier.md) |
| SPEC-0859 | active | [0859-result-process-entry.md](active/0859-result-process-entry.md) |
| SPEC-0860 | active | [0860-nested-enum-equality.md](active/0860-nested-enum-equality.md) |
| SPEC-0861 | active | [0861-nominal-result-display.md](active/0861-nominal-result-display.md) |
| SPEC-0862 | active | [0862-result-propagation-native.md](active/0862-result-propagation-native.md) |
| SPEC-0863 | active | [0863-integer-map-keys.md](active/0863-integer-map-keys.md) |
| SPEC-0864 | active | [0864-run-child-exit-forwarding.md](active/0864-run-child-exit-forwarding.md) |
| SPEC-0865 | active | [0865-structural-map-keys.md](active/0865-structural-map-keys.md) |
| SPEC-0866 | active | [0866-copyable-nominal-result-error.md](active/0866-copyable-nominal-result-error.md) |
| SPEC-0867 | active | [0867-result-propagation-payloads.md](active/0867-result-propagation-payloads.md) |
| SPEC-0868 | active | [0868-integer-range-map-keys.md](active/0868-integer-range-map-keys.md) |
| SPEC-0869 | active | [0869-floating-container-storage.md](active/0869-floating-container-storage.md) |
| SPEC-0870 | active | [0870-nullable-scalar-map-values.md](active/0870-nullable-scalar-map-values.md) |
| SPEC-0871 | active | [0871-v3-expected-abort-sanitizers.md](active/0871-v3-expected-abort-sanitizers.md) |
| SPEC-0872 | active | [0872-v1-run-ok-probe-batches.md](active/0872-v1-run-ok-probe-batches.md) |
| SPEC-0873 | active | [0873-copyable-container-get-or-null.md](active/0873-copyable-container-get-or-null.md) |
| SPEC-0874 | active | [0874-copyable-get-or-null-unit-enum.md](active/0874-copyable-get-or-null-unit-enum.md) |
| SPEC-0875 | active | [0875-v1-run-ok-release-evidence.md](active/0875-v1-run-ok-release-evidence.md) |
| SPEC-0876 | active | [0876-result-propagation-in-container-index.md](active/0876-result-propagation-in-container-index.md) |
| SPEC-0877 | active | [0877-float-display.md](active/0877-float-display.md) |
| SPEC-0878 | active | [0878-unbuffered-stderr.md](active/0878-unbuffered-stderr.md) |
| SPEC-0879 | active | [0879-basic-math.md](active/0879-basic-math.md) |
| SPEC-0880 | active | [0880-construction-expected-first.md](active/0880-construction-expected-first.md) |
| SPEC-0881 | active | [0881-float-constants.md](active/0881-float-constants.md) |
| SPEC-0882 | active | [0882-float-integer-conversions.md](active/0882-float-integer-conversions.md) |
| SPEC-0883 | active | [0883-char-code-points.md](active/0883-char-code-points.md) |
| SPEC-0884 | active | [0884-v2-feature-probes.md](active/0884-v2-feature-probes.md) |
| SPEC-0885 | active | [0885-literal-operand-typing.md](active/0885-literal-operand-typing.md) |
| SPEC-0886 | active | [0886-text-queries.md](active/0886-text-queries.md) |
| SPEC-0887 | active | [0887-guide-box-case-sync.md](active/0887-guide-box-case-sync.md) |
| SPEC-0888 | active | [0888-tour-numbers-text.md](active/0888-tour-numbers-text.md) |
| SPEC-0889 | active | [0889-thread-result-type.md](active/0889-thread-result-type.md) |
| SPEC-0890 | active | [0890-deferred-member-diagnostic.md](active/0890-deferred-member-diagnostic.md) |
| SPEC-0891 | active | [0891-copyable-parameter-elvis.md](active/0891-copyable-parameter-elvis.md) |
| SPEC-0892 | active | [0892-generic-mutable-list-field-layout.md](active/0892-generic-mutable-list-field-layout.md) |
| SPEC-0893 | active | [0893-char-when.md](active/0893-char-when.md) |
| SPEC-0894 | active | [0894-f6-codegen-kernel-refresh-alignment.md](active/0894-f6-codegen-kernel-refresh-alignment.md) |
| SPEC-0895 | active | [0895-koven-concurrent-package.md](active/0895-koven-concurrent-package.md) |
| SPEC-0896 | active | [0896-equatable-bound.md](active/0896-equatable-bound.md) |
| SPEC-0897 | active | [0897-equality-capability.md](active/0897-equality-capability.md) |
| SPEC-0898 | active | [0898-project-language-version.md](active/0898-project-language-version.md) |
| SPEC-0899 | active | [0899-tour-equatable-bound.md](active/0899-tour-equatable-bound.md) |
| SPEC-0900 | active | [0900-comparable-bound.md](active/0900-comparable-bound.md) |
| SPEC-0901 | active | [0901-fresh-publication-witness.md](active/0901-fresh-publication-witness.md) |
| SPEC-0902 | active | [0902-range-tour-cli-import.md](active/0902-range-tour-cli-import.md) |
| SPEC-0903 | active | [0903-text-checked-plus-collision.md](active/0903-text-checked-plus-collision.md) |
| SPEC-0904 | active | [0904-copyable-get-or-null-elvis.md](active/0904-copyable-get-or-null-elvis.md) |
| SPEC-0905 | active | [0905-nullable-result-success.md](active/0905-nullable-result-success.md) |
| SPEC-0906 | active | [0906-text-trim.md](active/0906-text-trim.md) |
| SPEC-0907 | active | [0907-text-to-char-array.md](active/0907-text-to-char-array.md) |
| SPEC-0908 | active | [0908-rc-payload-string-operand.md](active/0908-rc-payload-string-operand.md) |
| SPEC-0909 | active | [0909-propagation-pending-call-loans-and-views.md](active/0909-propagation-pending-call-loans-and-views.md) |
| SPEC-0910 | active | [0910-v1-program-source-alignment.md](active/0910-v1-program-source-alignment.md) |
| SPEC-0911 | active | [0911-compiler-thread-stack.md](active/0911-compiler-thread-stack.md) |
| SPEC-0912 | active | [0912-inout-lambda-parameters.md](active/0912-inout-lambda-parameters.md) |
| SPEC-0913 | active | [0913-string-builder.md](active/0913-string-builder.md) |
| SPEC-0914 | active | [0914-lambda-tail-inference.md](active/0914-lambda-tail-inference.md) |
| SPEC-0927 | active | [0927-net0-socket-owner-adapter.md](active/0927-net0-socket-owner-adapter.md) |
| SPEC-0931 | active | [0931-safe-member.md](active/0931-safe-member.md) |
| SPEC-0932 | active | [0932-refine-result-class-and-field-reborrow.md](active/0932-refine-result-class-and-field-reborrow.md) |
| SPEC-0933 | active | [0933-conditional-resource-result-propagation.md](active/0933-conditional-resource-result-propagation.md) |
| SPEC-0934 | active | [0934-ordinary-class-return-and-string-interpolation.md](active/0934-ordinary-class-return-and-string-interpolation.md) |
| SPEC-0935 | active | [0935-enum-payload-consume.md](active/0935-enum-payload-consume.md) |
| SPEC-0937 | active | [0937-tour-refresh.md](active/0937-tour-refresh.md) |
| SPEC-0938 | active | [0938-std-errors-display.md](active/0938-std-errors-display.md) |
| SPEC-0940 | active | [0940-ordinary-receiver-and-result-cleanup-refine.md](active/0940-ordinary-receiver-and-result-cleanup-refine.md) |
| SPEC-0941 | active | [0941-refine-array-write-result-field.md](active/0941-refine-array-write-result-field.md) |
| SPEC-0942 | active | [0942-stdin-read-line.md](active/0942-stdin-read-line.md) |
| SPEC-0943 | active | [0943-conditional-resource-observation.md](active/0943-conditional-resource-observation.md) |
| SPEC-0944 | active | [0944-known-limitations.md](active/0944-known-limitations.md) |
| SPEC-0945 | active | [0945-result-nullable-string-payload-test.md](active/0945-result-nullable-string-payload-test.md) |
| SPEC-0946 | active | [0946-nullable-scalar-class-field.md](active/0946-nullable-scalar-class-field.md) |
| SPEC-0947 | active | [0947-try-on-object-member-call.md](active/0947-try-on-object-member-call.md) |
| SPEC-0951 | active | [0951-generic-companion-factory.md](active/0951-generic-companion-factory.md) |
| SPEC-0952 | active | [0952-nested-field-assignment.md](active/0952-nested-field-assignment.md) |
| SPEC-0953 | active | [0953-sanitizer-all-run-ok.md](active/0953-sanitizer-all-run-ok.md) |
| SPEC-0954 | active | [0954-nullable-when-and-temporary-safe-member.md](active/0954-nullable-when-and-temporary-safe-member.md) |
| SPEC-0961 | active | [0961-element-place-internal-errors.md](active/0961-element-place-internal-errors.md) |
| SPEC-0962 | active | [0962-comparable-char-float-string.md](active/0962-comparable-char-float-string.md) |
| SPEC-0963 | active | [0963-l11-p27-reconcile.md](active/0963-l11-p27-reconcile.md) |
| SPEC-0964 | active | [0964-elvis-value-delivery.md](active/0964-elvis-value-delivery.md) |
| SPEC-0966 | active | [0966-trusted-extensions.md](active/0966-trusted-extensions.md) |
| SPEC-0967 | active | [0967-lambda-result-inference.md](active/0967-lambda-result-inference.md) |
| SPEC-0968 | active | [0968-non-empty-map-of.md](active/0968-non-empty-map-of.md) |
| SPEC-0969 | active | [0969-exit-process.md](active/0969-exit-process.md) |
| SPEC-0971 | active | [0971-net1-tcp-stream.md](active/0971-net1-tcp-stream.md) |
| SPEC-0972 | active | [0972-foreach-high-level-api.md](active/0972-foreach-high-level-api.md) |
| SPEC-0973 | active | [0973-sequential-container-membership.md](active/0973-sequential-container-membership.md) |
| SPEC-0974 | active | [0974-math-pow-extensions.md](active/0974-math-pow-extensions.md) |
| SPEC-0980 | active | [0980-collection-algorithms-batch-a.md](active/0980-collection-algorithms-batch-a.md) |
| SPEC-0992 | active | [0992-net2-udp-datagram.md](active/0992-net2-udp-datagram.md) |
| SPEC-1031 | active | [1031-net3-udp-connect-range-write.md](active/1031-net3-udp-connect-range-write.md) |
| SPEC-1032 | active | [1032-net3-host-resolution.md](active/1032-net3-host-resolution.md) |
| SPEC-1033 | active | [1033-net3-scoped-ipv6.md](active/1033-net3-scoped-ipv6.md) |
| SPEC-1034 | active | [1034-net3-timeouts-runtime.md](active/1034-net3-timeouts-runtime.md) |
| SPEC-0292 | drafts/v0.43 | [0292-immediate-consuming-sequence.md](drafts/v0.43/0292-immediate-consuming-sequence.md) |
| SPEC-0334 | drafts/v0.44 | [0334-nullable-string-map-abi.md](drafts/v0.44/0334-nullable-string-map-abi.md) |
| SPEC-0335 | drafts/v0.44 | [0335-map-borrow-caller-proof.md](drafts/v0.44/0335-map-borrow-caller-proof.md) |
| SPEC-0336 | drafts/v0.44 | [0336-single-map-callable-results.md](drafts/v0.44/0336-single-map-callable-results.md) |
| SPEC-0337 | drafts/v0.44 | [0337-single-map-conditional-owner.md](drafts/v0.44/0337-single-map-conditional-owner.md) |
| SPEC-0338 | drafts/v0.44 | [0338-never-condition-evaluation.md](drafts/v0.44/0338-never-condition-evaluation.md) |
| SPEC-0339 | drafts/v0.44 | [0339-unit-call-argument-values.md](drafts/v0.44/0339-unit-call-argument-values.md) |
| SPEC-0340 | drafts/v0.44 | [0340-nullable-nominal-retest-view.md](drafts/v0.44/0340-nullable-nominal-retest-view.md) |
| 已完成 Spec（657 份） | archive | [archive/specs/README.md](../archive/specs/README.md) |

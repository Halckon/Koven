# Spec 全量依赖图

> **性质**：生成物（勿手改） · **状态**：current · **读取时机**：追溯 Spec 依赖拓扑时 · **唯一真源**：各 Spec 正文

由 `scripts/gen_spec_dag.py` 生成；只画拓扑结构，不含验收状态；状态见[Specs 索引](../specs/README.md)。
重建时机：guide 版本启用或新增/迁移 draft Spec。
SVG 版本：[dependency-graph-full.svg](dependency-graph-full.svg)。

```mermaid
flowchart TD
subgraph Garchive["已完成（archive，1321 份）"]
  S0001["S0001<br/>建立可检查的 Cargo workspace"]
  S0002["S0002<br/>建立统一 source 与 Span 基础设施"]
  S0003["S0003<br/>建立结构化诊断核心"]
  S0004["S0004<br/>建立索引式 AST 基础"]
  S0005["S0005<br/>建立语言 fixture harness"]
  S0006["S0006<br/>建立确定性 Lexer"]
  S0007["S0007<br/>建立 Pratt 表达式 Parser"]
  S0008["S0008<br/>建立独立声明 Parser"]
  S0009["S0009<br/>建立 block 与 statement 序列 Parser"]
  S0010["S0010<br/>解析 lambda literal"]
  S0011["S0011<br/>支持具名函数隐式 Unit 返回"]
  S0012["S0012<br/>解析 callable 参数契约与 typed call argument"]
  S0013["S0013<br/>解析局部 val 解构"]
  S0014["S0014<br/>组合完整文件并跨声明恢复"]
  S0015["S0015<br/>解析 package 与 Kotlin 风格 import 文件头"]
  S0016["S0016<br/>解析 control-flow、jump 与 super"]
  S0017["S0017<br/>解析 class-family"]
  S0018["S0018<br/>建立单文件作用域与名称解析"]
  S0019["S0019<br/>建立基础类型检查与局部推导"]
  S0020["S0020<br/>建立名义/泛型类型与静态 interface 实现"]
  S0021["S0021<br/>检查 when 穷尽性与 smart cast"]
  S0022["S0022<br/>推导条件 Copyable 并检查结构化解构类型"]
  S0023["S0023<br/>检查顺序容器类型、构造与 element place"]
  S0025["S0025<br/>多文件 package/import 名称解析"]
  S0026["S0026<br/>单文件关联常量选择与编译期求值"]
  S0027["S0027<br/>建立变量所有权状态并检测 use-after-move"]
  S0028["S0028<br/>检查条件复制、消费式解构与结构分量移动"]
  S0029["S0029<br/>调用期借用与 ASAP 析构点"]
  S0030["S0030<br/>顺序容器 element place 所有权"]
  S0032["S0032<br/>move closure 与 Transferable 检查"]
  S0033["S0033<br/>最小 typed SSA IR 与 verifier"]
  S0034["S0034<br/>标量与控制流经 typed SSA lower 到 LLVM IR"]
  S0035["S0035<br/>聚合、class 分配与显式 drop/free 后端基元"]
  S0036["S0036<br/>顺序容器连续缓冲区与运行时基元"]
  S0038["S0038<br/>具体闭包环境与间接调用后端"]
  S0039["S0039<br/>本机目标文件、显式入口与首个链接链路"]
  S0040["S0040<br/>DWARF 源码行表与首个 LLDB 验收"]
  S0042["S0042<br/>标准库目标语言 bootstrap 闭环"]
  S0043["S0043<br/>标准 error() identity 与 abort 接线"]
  S0044["S0044<br/>标准 Pair 与 Result"]
  S0045["S0045<br/>单线程共享 Rc&lt;T&gt; owner"]
  S0052["S0052<br/>最小 project manifest 与本地 source-set provider"]
  S0054["S0054<br/>无依赖本地 project build/run"]
  S0055["S0055<br/>发布单文档 LSP 诊断"]
  S0056["S0056<br/>单文档语义跳转定义"]
  S0057["S0057<br/>保守、稳定且幂等的源码格式化器"]
  S0058["S0058<br/>提供 TextMate grammar 与回归 fixture"]
  S0059["S0059<br/>提供 Tree-sitter grammar 与 corpus"]
  S0060["S0060<br/>发布版本化机器可读诊断"]
  S0062["S0062<br/>修正顶层声明换行与分号分隔"]
  S0063["S0063<br/>解析 postfix 错误传播运算符 ?"]
  S0064["S0064<br/>解析窄化接口委托"]
  S0065["S0065<br/>按职责拆分 Parser 模块"]
  S0066["S0066<br/>保留数值字面量后缀身份"]
  S0067["S0067<br/>检查 callable 调用与实参契约"]
  S0068["S0068<br/>增加 Lexer / Parser 对抗组合矩阵"]
  S0069["S0069<br/>覆盖独立 Parser 入口对抗矩阵"]
  S0070["S0070<br/>锁定 Tree-sitter 与 Lexer 词表契约"]
  S0071["S0071<br/>执行 TextMate symbol 与 literal 契约"]
  S0072["S0072<br/>锁定 Pratt 运算符矩阵契约"]
  S0073["S0073<br/>锁定 Lexer 固定词与符号边界矩阵"]
  S0074["S0074<br/>覆盖 Parser 完整词法片段库存"]
  S0075["S0075<br/>覆盖 Parser lexical owner 语法位置矩阵"]
  S0076["S0076<br/>建立 Parser 已发布诊断 witness 矩阵"]
  S0077["S0077<br/>建立 Parser 非换行 trivia 等价矩阵"]
  S0078["S0078<br/>建立 Parser 结构性换行边界矩阵"]
  S0079["S0079<br/>建立 Parser 前缀截断恢复矩阵"]
  S0080["S0080<br/>建立 Parser 单 token 缺失恢复矩阵"]
  S0081["S0081<br/>建立 Parser 词法 poison 替换矩阵"]
  S0082["S0082<br/>建立 Parser 单 token 重复恢复矩阵"]
  S0083["S0083<br/>建立 Parser 词法 poison 插入矩阵"]
  S0084["S0084<br/>建立 Parser 相邻 token 交换矩阵"]
  S0085["S0085<br/>建立独立 Parser 入口前缀截断矩阵"]
  S0086["S0086<br/>建立独立 Parser 入口单 token 缺失矩阵"]
  S0087["S0087<br/>建立独立 Parser 入口单 token 重复矩阵"]
  S0088["S0088<br/>建立独立 Parser 入口词法 poison 替换矩阵"]
  S0089["S0089<br/>建立独立 Parser 入口词法 poison 插入矩阵"]
  S0090["S0090<br/>建立独立 Parser 入口相邻 token 交换矩阵"]
  S0091["S0091<br/>建立独立 Parser 入口 trivia 等价矩阵"]
  S0092["S0092<br/>建立独立 Parser 入口换行边界矩阵"]
  S0093["S0093<br/>强化独立 Parser 入口对抗产物不变量"]
  S0094["S0094<br/>强化 Parser token inventory 产物不变量"]
  S0095["S0095<br/>强化 Parser lexical-owner 矩阵产物不变量"]
  S0096["S0096<br/>强化 Parser diagnostic witness 产物不变量"]
  S0097["S0097<br/>强化 Parser trivia 等价矩阵产物不变量"]
  S0098["S0098<br/>强化 Parser line-break 边界产物不变量"]
  S0099["S0099<br/>强化完整文件恢复矩阵共享产物不变量"]
  S0100["S0100<br/>强化独立 Parser 入口 line-break 产物不变量"]
  S0101["S0101<br/>强化独立 Parser 入口 trivia 产物不变量"]
  S0102["S0102<br/>强化完整文件对抗矩阵 Lexer / Parser 产物不变量"]
  S0103["S0103<br/>强化 Lexer 固定词与符号边界矩阵产物不变量"]
  S0104["S0104<br/>强化 Pratt 运算符矩阵前端产物不变量"]
  S0105["S0105<br/>强化独立 Parser 入口对抗矩阵 Lexer 确定性"]
  S0106["S0106<br/>强化 token inventory Lexer 确定性"]
  S0107["S0107<br/>强化 Parser lexical-owner Lexer 确定性"]
  S0108["S0108<br/>强化 Parser diagnostic-witness Lexer 确定性"]
  S0109["S0109<br/>强化 Parser trivia 等价矩阵 Lexer 确定性"]
  S0110["S0110<br/>强化完整文件 line-break 边界 Lexer 确定性"]
  S0111["S0111<br/>强化完整文件 mutation 矩阵 Lexer 确定性"]
  S0112["S0112<br/>强化独立 Parser 入口 line-break Lexer 确定性"]
  S0113["S0113<br/>强化独立 Parser 入口 trivia Lexer 确定性"]
  S0114["S0114<br/>强化独立 Parser 入口 mutation Lexer 确定性"]
  S0115["S0115<br/>强化 fixture frontend 重复产物不变量"]
  S0116["S0116<br/>强化语法工具链 frontend 重复产物不变量"]
  S0117["S0117<br/>强化表达式 Parser 核心 suite 重复产物不变量"]
  S0118["S0118<br/>强化声明 Parser 核心 suite 重复产物不变量"]
  S0119["S0119<br/>强化 Block Parser 核心 suite 重复产物不变量"]
  S0120["S0120<br/>强化 Lambda Parser 核心 suite 重复产物不变量"]
  S0121["S0121<br/>强化 Call Argument Parser 核心 suite 重复产物不变量"]
  S0122["S0122<br/>强化局部解构 Parser 核心 suite 重复产物不变量"]
  S0123["S0123<br/>强化 Control-flow Parser 核心 suite 重复产物不变量"]
  S0124["S0124<br/>强化错误传播 Parser 核心 suite 重复产物不变量"]
  S0125["S0125<br/>强化 Class-family Parser 核心 suite 重复产物不变量"]
  S0126["S0126<br/>强化接口委托 Parser 核心 suite 重复产物不变量"]
  S0127["S0127<br/>强化隐式 Unit Parser 核心 suite 重复产物不变量"]
  S0128["S0128<br/>强化完整文件 Parser 核心 suite 重复产物不变量"]
  S0129["S0129<br/>强化 Lexer 核心 suite 重复产物不变量"]
  S0130["S0130<br/>强化名称解析 suite 的前端输入不变量"]
  S0131["S0131<br/>强化类型检查核心 suite 的前端输入不变量"]
  S0132["S0132<br/>强化 callable 类型 suite 的前端输入不变量"]
  S0133["S0133<br/>强化顺序容器类型 suite 的前端输入不变量"]
  S0134["S0134<br/>强化 copyability 类型 suite 的前端输入不变量"]
  S0135["S0135<br/>强化 Parser 私有算法测试的 Lexer 输入不变量"]
  S0136["S0136<br/>强化 Lexer / Parser 内部边界错误确定性"]
  S0137["S0137<br/>建立 Parser 非法 Lexeme 流拒绝矩阵"]
  S0138["S0138<br/>建立 Parser 非法 lexical-owner 流拒绝矩阵"]
  S0139["S0139<br/>建立 Parser 非法 recovery diagnostic 关联矩阵"]
  S0140["S0140<br/>锁定 Parser 的 Lexer diagnostic anchor 契约"]
  S0141["S0141<br/>锁定 Parser 的 Lexer diagnostic 流身份"]
  S0142["S0142<br/>锁定 Parser 的 lexical poison 诊断覆盖"]
  S0143["S0143<br/>锁定 Parser 的 Lexer diagnostic anchor 唯一性"]
  S0144["S0144<br/>建立 Parser UTF-8 后缀截断矩阵"]
  S0145["S0145<br/>建立 Parser UTF-8 内部区间删除矩阵"]
  S0146["S0146<br/>建立 Parser UTF-8 scalar 重复矩阵"]
  S0147["S0147<br/>建立 Parser UTF-8 scalar 相邻交换矩阵"]
  S0148["S0148<br/>建立 Parser UTF-8 scalar 替换矩阵"]
  S0149["S0149<br/>建立 Parser UTF-8 scalar 插入矩阵"]
  S0150["S0150<br/>建立 Lexer 大输入与深模式压力矩阵"]
  S0151["S0151<br/>建立 Parser 大平坦列表与恢复压力矩阵"]
  S0152["S0152<br/>锁定 Parser 递归预算的精确公开边界"]
  S0153["S0153<br/>锁定 Parser 四入口的调用者栈隔离"]
  S0154["S0154<br/>锁定 Lexer 深模式的小调用栈行为"]
  S0155["S0155<br/>建立 Parser 大规模 lexical-owner 压力矩阵"]
  S0156["S0156<br/>压力验证 Lexer 字符串错误向 Parser 的唯一传播"]
  S0157["S0157<br/>扩展 Parser 独立 lexical poison 变换矩阵"]
  S0158["S0158<br/>建立 Parser standalone lexical poison 压力矩阵"]
  S0159["S0159<br/>锁定 Parser lexical-owner 递归预算边界"]
  S0160["S0160<br/>建立 Lexer 超长非法 lexeme 压力矩阵"]
  S0161["S0161<br/>建立 Parser 超长词法错误桥接矩阵"]
  S0162["S0162<br/>建立 Parser 混合超长词法错误流矩阵"]
  S0163["S0163<br/>建立 Parser 混合超长可恢复词法错误流矩阵"]
  S0164["S0164<br/>建立 Parser 超长 UTF-8 换行恢复矩阵"]
  S0165["S0165<br/>建立 Parser 超长 UTF-8 嵌套换行恢复矩阵"]
  S0166["S0166<br/>建立 Parser 超长 UTF-8 Char 换行恢复矩阵"]
  S0167["S0167<br/>建立 Parser 超长非法数字边界矩阵"]
  S0168["S0168<br/>建立 Parser 超长块注释换行矩阵"]
  S0169["S0169<br/>建立 Parser 超长行注释边界矩阵"]
  S0170["S0170<br/>建立 Parser 大文件头压力矩阵"]
  S0171["S0171<br/>建立 Parser 超长文件头限定路径矩阵"]
  S0172["S0172<br/>建立 Parser 大文件头分隔与恢复矩阵"]
  S0173["S0173<br/>Lambda 参数契约 typed facts"]
  S0174["S0174<br/>overload lambda 候选隔离检查"]
  S0175["S0175<br/>修复调用实参 lambda 的 block 边界误判"]
  S0176["S0176<br/>迁移 borrow-default 参数契约"]
  S0177["S0177<br/>泛型 callable 实例化与实例 identity"]
  S0178["S0178<br/>检查 break / continue 词法目标"]
  S0179["S0179<br/>顺序容器借用迭代 typed plan"]
  S0180["S0180<br/>instance receiver typed facts"]
  S0181["S0181<br/>instance receiver ownership"]
  S0182["S0182<br/>顺序容器 for frontend→SSA→native 集成"]
  S0183["S0183<br/>构造目标、实例化与 typed facts"]
  S0184["S0184<br/>名义构造与所有权 facts 到 SSA/LLVM lowering"]
  S0185["S0185<br/>声明型 type roots 的源码模块接纳边界"]
  S0186["S0186<br/>目标布局预检"]
  S0187["S0187<br/>跨文件 LSP 诊断与跳转定义"]
  S0188["S0188<br/>构造 Value delivery 与所有权效果"]
  S0189["S0189<br/>标准 println(String) 与最小 stdout 输出"]
  S0190["S0190<br/>公开单文件 kovenc build/run"]
  S0191["S0191<br/>instance receiver 与静态委托 lowering"]
  S0192["S0192<br/>一般 UTF-8 String runtime"]
  S0193["S0193<br/>单文件零参数 conventional main"]
  S0194["S0194<br/>参数化 main 与 argv owner"]
  S0195["S0195<br/>跨 callable Borrow 的 SSA/LLVM lowering"]
  S0196["S0196<br/>pointer-like nullable handle lowering"]
  S0197["S0197<br/>跨文件类型检查"]
  S0198["S0198<br/>跨文件所有权检查"]
  S0199["S0199<br/>多文件 compilation-unit native lowering"]
  S0201["S0201<br/>instance receiver mode Parser"]
  S0202["S0202<br/>nullable when 剩余域 typed facts"]
  S0203["S0203<br/>nullable when view 与 extraction 所有权"]
  S0204["S0204<br/>pointer-like nullable when lowering"]
  S0205["S0205<br/>非空断言 extraction typed facts"]
  S0206["S0206<br/>非空断言 Copy/Consume 所有权"]
  S0207["S0207<br/>pointer-like 非空断言 lowering"]
  S0208["S0208<br/>常量重新物化与所有权事实"]
  S0209["S0209<br/>关联常量 SSA/LLVM 重新物化"]
  S0210["S0210<br/>跨文件关联常量集成"]
  S0211["S0211<br/>顺序迭代 source/element loan 与退出清理"]
  S0212["S0212<br/>借用式顺序迭代 SSA/LLVM primitives"]
  S0213["S0213<br/>尾 lambda 调用 Parser"]
  S0214["S0214<br/>隐式 it lambda 参数"]
  S0215["S0215<br/>lambda body 隐式结果析构事实"]
  S0216["S0216<br/>MoveOnly control result 析构事实"]
  S0217["S0217<br/>lambda Value 参数入口析构事实"]
  S0218["S0218<br/>compilation-unit 普通替换赋值类型事实"]
  S0219["S0219<br/>compilation-unit 实例限定 runtime 字段布局事实"]
  S0220["S0220<br/>compilation-unit pointer-like nullable storage lowering"]
  S0221["S0221<br/>MoveOnly enum 空 case owner lowering"]
  S0222["S0222<br/>StaticSelf Value receiver 条件交付事实"]
  S0223["S0223<br/>StaticSelf Value receiver 条件交付 lowering"]
  S0224["S0224<br/>dependent inherited owner recipe lowering"]
  S0225["S0225<br/>参数增长型 runtime recipe 策略与 lowering"]
  S0226["S0226<br/>跨文件常量重新物化与所有权"]
  S0227["S0227<br/>跨文件常量 SSA 与 native 交付"]
  S0228["S0228<br/>Linux x86_64 本机目标与基线验收"]
  S0229["S0229<br/>扩展数值字面量值的端到端闭合"]
  S0230["S0230<br/>递归 Box enum 的 native 构造与析构"]
  S0231["S0231<br/>上下文 TypeRef 与严格调用试探一致性"]
  S0232["S0232<br/>原子置换原语的可信类型事实"]
  S0233["S0233<br/>Parser 工程合同的保全文档迁移"]
  S0234["S0234<br/>普通 block 的换行表达式边界"]
  S0235["S0235<br/>三项批准规则在真实 clone-first 基线启用"]
  S0236["S0236<br/>String.clone 显式深拷贝端到端"]
  S0237["S0237<br/>八阶段本地整合与交叉契约验证"]
  S0238["S0238<br/>Guide 勘误与可执行 Litmus 前端门禁"]
  S0239["S0239<br/>Linux CI 与双宿主定向回归门禁"]
  S0240["S0240<br/>整数具名位运算与取反端到端执行"]
  S0241["S0241<br/>Return 控制表达式操作数与单文件 enum 条件"]
  S0242["S0242<br/>调用点自动借用迁移"]
  S0243["S0243<br/>Instance receiver 两阶段借用"]
  S0244["S0244<br/>owned mutable root 原子 replace / swap"]
  S0245["S0245<br/>具体普通 class 的资源析构闭环"]
  S0246["S0246<br/>owned local 普通 class 一级字段 replace"]
  S0247["S0247<br/>跨文件类型基线与恢复事实闭合"]
  S0248["S0248<br/>列表式 Unit 容器的零大小存储"]
  S0249["S0249<br/>普通 owned-unit 封闭借用交接"]
  S0250["S0250<br/>封闭 unit 名称前缀 owner"]
  S0251["S0251<br/>LSP unit 消费共享名称快照"]
  S0252["S0252<br/>unit 基础所有权共享推进"]
  S0253["S0253<br/>共享单文件阶段门面"]
  S0254["S0254<br/>const owned-unit 封闭借用交接"]
  S0255["S0255<br/>中立 lowering error 与 String helper 边界"]
  S0256["S0256<br/>当前可执行教程与CLI完整输出合同"]
  S0257["S0257<br/>有界组合门禁去重与失败传播"]
  S0258["S0258<br/>五成员四条内部直接声明依赖门禁"]
  S0259["S0259<br/>真实LLVM可恢复发射失败与TLS恢复"]
  S0260["S0260<br/>unit planner/lower共享借用source查询"]
  S0261["S0261<br/>有限只读 iteration fact validator"]
  S0262["S0262<br/>原治理计划的当前教程覆盖补齐"]
  S0263["S0263<br/>跨文件字段可变性查询"]
  S0264["S0264<br/>Unit owned class 一级字段直接 Borrow"]
  S0265["S0265<br/>unit 顺序迭代前端事实"]
  S0266["S0266<br/>Koven native 地址与泄漏检测接线"]
  S0267["S0267<br/>Tree-sitter corpus 解析与必需 CI 门禁"]
  S0268["S0268<br/>unit 顺序迭代 native 与 M1A 程序贯通"]
  S0269["S0269<br/>有界资源程序生成与独立安全核验"]
  S0270["S0270<br/>单文件局部 MoveOnly 绑定交接"]
  S0271["S0271<br/>当前 tour 的有界组合覆盖"]
  S0272["S0272<br/>双宿主候选包与正常安装验收"]
  S0273["S0273<br/>单文件控制体正常退出的资源清理"]
  S0274["S0274<br/>现行语义下的多文件 argv 词频程序"]
  S0275["S0275<br/>Unit 泛型函数直接容器签名的具体类型替换"]
  S0276["S0276<br/>Unit 普通泛型函数体的具体类型归一化"]
  S0277["S0277<br/>Linux P2 证据接收与词法测试预期对齐"]
  S0278["S0278<br/>borrowed closure 的 owned escape 交付校验"]
  S0279["S0279<br/>Array/List 运行时长度源码构造到 native"]
  S0280["S0280<br/>MutableList 顺序追加与动态扩容 (MutableList.add)"]
  S0281["S0281<br/>MutableList 逆序元素清理与缓冲区复用 (MutableList.clear)"]
  S0282["S0282<br/>MutableList 索引元素移出与剩余元素前移压缩 (MutableList.removeAt)"]
  S0283["S0283<br/>MutableList 尾部元素快速移出 (MutableList.removeLast)"]
  S0284["S0284<br/>MutableList 头部元素快速移出与队列弹出 (MutableList.removeFirst)"]
  S0285["S0285<br/>MutableList 元素指定索引插入与向后平移扩容 (MutableList.insertAt)"]
  S0286["S0286<br/>编译单元局部解构 SSA Lowering 与原生执行 (val (a, b) = expr)"]
  S0287["S0287<br/>M2B 通用借用合同冻结与 Map 键值容器类型系统基础 (Map&lt;K, V&gt; / MutableMap&lt;K, V&gt;)"]
  S0288["S0288<br/>Map 键值容器原生执行基础（SSA 原语、LLVM IR 代码生成与 Native Runtime 哈希表）"]
  S0289["S0289<br/>N1a 单来源范围描述符端到端交付"]
  S0290["S0290<br/>PR69 交付回归修复与验收边界一致"]
  S0291["S0291<br/>非空只读 Map 构造与插入序共享存储"]
  S0293["S0293<br/>PR 普通文档追加提交复用真实代码 CI"]
  S0294["S0294<br/>Map.put 参数 return 提前退出的清理与 Diverged 传播"]
  S0295["S0295<br/>两遍 argv Map 词频应用"]
  S0296["S0296<br/>owned nullable 最后判空与循环清理"]
  S0297["S0297<br/>Map 查询与删除的 key return 清理"]
  S0298["S0298<br/>N1a 范围绑定与有界局部控制流"]
  S0299["S0299<br/>owned Map 删除结果的非消费借用"]
  S0300["S0300<br/>single for 中 Map guarded owner 运输"]
  S0302["S0302<br/>验收产物保留边界与文档精简"]
  S0303["S0303<br/>development 文档职责收敛与候选保全"]
  S0304["S0304<br/>Spec 归档库存声明化"]
  S0305["S0305<br/>多 Borrow 参数的唯一来源直接返回"]
  S0306["S0306<br/>混合 Value 参数的唯一来源借用返回"]
  S0307["S0307<br/>普通借用结果的同步 Borrow 实参消费"]
  S0308["S0308<br/>普通 own 泛型直接 String 消费者持久回归"]
  S0309["S0309<br/>普通 Borrow value-class 参数的直接字段读取"]
  S0310["S0310<br/>single Map owner 条件 break 运输"]
  S0311["S0311<br/>single Map owner 条件 continue 运输"]
  S0312["S0312<br/>owned Sequential source 条件 continue 证明"]
  S0313["S0313<br/>single Map owner 条件 return 清理"]
  S0314["S0314<br/>owned Sequential source 条件 return 证明"]
  S0315["S0315<br/>范围绑定函数内剩余 Int 比较"]
  S0316["S0316<br/>single value-class 普通 Borrow 只读方法"]
  S0317["S0317<br/>同根范围绑定内的有界正常短路"]
  S0318["S0318<br/>Map 条件 return operand 的最后使用清理"]
  S0319["S0319<br/>最终类型消费准入与源级诊断"]
  S0320["S0320<br/>Enum case 构造值的 Borrow 实参分类"]
  S0321["S0321<br/>single MutableList.add 元素所有权交付记账"]
  S0322["S0322<br/>Preview 外部 libxml2 有界宿主兼容性"]
  S0323["S0323<br/>最终类型准入的静态非值角色与失败调用恢复"]
  S0324["S0324<br/>最终类型准入的用户诊断措辞"]
  S0325["S0325<br/>简单变量普通赋值类型事实"]
  S0326["S0326<br/>if/when 封闭分支类型合并"]
  S0327["S0327<br/>显式 checked 整数转换"]
  S0328["S0328<br/>IntRange / LongRange 普通值首片"]
  S0329["S0329<br/>整数 Range 的 owned 值 for"]
  S0330["S0330<br/>while 条件收窄与保守循环流事实"]
  S0331["S0331<br/>Map 双分量借用式插入序遍历"]
  S0332["S0332<br/>Rc nullable while 既有路径回归修复"]
  S0333["S0333<br/>静态 Map 返回调用的双入口闭合"]
  S0342["S0342<br/>companion 块语法"]
  S0343["S0343<br/>顶层运行时值的前端诊断"]
  S0344["S0344<br/>独立门户内容同步"]
  S0345["S0345<br/>本地 preview 版本管理"]
  S0346["S0346<br/>TextMate 语境与插值恢复"]
  S0347["S0347<br/>本地 Kovenlings 首片"]
  S0348["S0348<br/>API 声明索引与教程示例协议首片"]
  S0349["S0349<br/>内建 Result/Ok/Err、is Case subject 推断与 kovenc check"]
  S0350["S0350<br/>E3 所有权细化层与 nullable 家族试点"]
  S0351["S0351<br/>LLVM 安装等待边界"]
  S0352["S0352<br/>CLI project source-set v1 导出"]
  S0353["S0353<br/>LSP 全文格式化适配"]
  S0354["S0354<br/>Conformance 种子集入库"]
  S0355["S0355<br/>abort 输出与 kovenc run 退出状态"]
  S0356["S0356<br/>E3 when 家族迁入所有权细化层"]
  S0357["S0357<br/>String subject when 的 Unit 清理事实"]
  S0358["S0358<br/>E3 赋值与 inout 家族迁入所有权细化层"]
  S0359["S0359<br/>E3 Rc 构造、share() 与 Rc.value 投影迁入所有权细化层"]
  S0360["S0360<br/>String when 清理事实的 refinement 消费"]
  S0361["S0361<br/>E3 泛型实例与 value class 迁入所有权细化层"]
  S0362["S0362<br/>E3 跳转放弃的待交付实参与 !! 的分支临时值"]
  S0363["S0363<br/>borrowed closure 的词法 scope 逃逸诊断"]
  S0364["S0364<br/>E3 闭包家族迁入所有权细化层"]
  S0365["S0365<br/>带捕获闭包返回的来源事实"]
  S0366["S0366<br/>文本与同步 IO 规范启用"]
  S0367["S0367<br/>String 创建入口的 Int 字节长度不变量"]
  S0368["S0368<br/>可信文本扩展与 UTF-8 字节往返"]
  S0369["S0369<br/>CLI 最终调试产物与源码断点"]
  S0370["S0370<br/>lambda 体（thunk）与局部 callable 绑定迁入所有权细化层"]
  S0371["S0371<br/>整数内建、整数区间、String.clone() 与文本原语迁入所有权细化层"]
  S0372["S0372<br/>泛型 class 与泛型 Copyable enum class 迁入所有权细化层"]
  S0373["S0373<br/>局部解构与整数区间 for 循环迁入所有权细化层"]
  S0374["S0374<br/>所有权原语与 const val 物化迁入所有权细化层"]
  S0375["S0375<br/>顺序容器（Array/List/MutableList）迁入所有权细化层"]
  S0376["S0376<br/>顺序容器 for 遍历与运行时长度构造迁入所有权细化层"]
  S0377["S0377<br/>Box、递归装箱枚举与 Map 核心操作迁入所有权细化层"]
  S0378["S0378<br/>复合 class 字段、通用 Rc 负载与智能窄化接收者迁入所有权细化层"]
  S0379["S0379<br/>MoveOnly 局部可变重赋值与 MoveOnly 枚举 when 迁入所有权细化层"]
  S0380["S0380<br/>deinit 析构体、多层字段借用、接口委托、无状态 object 与 Map.withValue 迁入所有权细化层"]
  S0381["S0381<br/>默认分流边界修复与旧路径退休"]
  S0382["S0382<br/>Map 剩余单步操作、通用值类型与 Unit 根原语迁入细化层及旧路径退休"]
  S0383["S0383<br/>最终默认路由收敛与旧路径退休收尾"]
  S0384["S0384<br/>枚举、非空断言与可变列表变更旧路径退役及细化层准入补齐"]
  S0385["S0385<br/>deinit 字段借用、独立堆对象可空 if 与字符串字段接收者旧路径退役"]
  S0386["S0386<br/>Inout 接收者、接口委托、无状态 object 与局部解构旧路径退役"]
  S0387["S0387<br/>String.clone()、装箱构造、value class 字段借用与通用 when 旧路径退役"]
  S0388["S0388<br/>数值区间 for、运行时长度容器构造、Map.get、非可空 Map.consume 与 $map.result 旧路径退役"]
  S0389["S0389<br/>具名函数引用、共享闭包捕获、可调用视图借用与顺序容器元素操作旧路径退役"]
  S0390["S0390<br/>预置 Linux CI 工具链镜像"]
  S0391["S0391<br/>Codegen 测试诊断落盘与有界失败摘要"]
  S0392["S0392<br/>编译器分层复审与前端合同修复"]
  S0393["S0393<br/>RangeView、借用结果函数与绑定、Rc 操作及带捕获闭包旧路径退役"]
  S0394["S0394<br/>直接 String.clone() 旧路径退役"]
  S0395["S0395<br/>可空 while 证明视图与借用子项旧路径退役"]
  S0396["S0396<br/>Map / MutableMap 迭代与关联延续旧路径退役"]
  S0397["S0397<br/>可空 Map 分支/消费、Map.remove 借用与闭包回退旧路径退役"]
  S0398["S0398<br/>可空 String if 与同根可空堆对象字段 if 旧路径退役"]
  S0399["S0399<br/>同根堆对象可空 if、接口委托与混合兼容回退旧路径退役"]
  S0400["S0400<br/>unit_lower 区间/捕获/闭包来源死 Carrier、调用帧冗余槽与守卫测试支架退役"]
  S0401["S0401<br/>unit_lower 可空 Rc if 证明入口、validated_rc_operation 与只写 shared_field_roots 退役"]
  S0402["S0402<br/>unit_lower 遗留壳模块、单变体 IterationState 与死辅助入口退役"]
  S0403["S0403<br/>unit_lower 死字段、provider 死辅助入口与测试专用 ssa 支持项退役"]
  S0404["S0404<br/>unit_lower 剩余单入口壳模块、重复辅助函数与测试专用 unit_plan 接口退役"]
  S0405["S0405<br/>ssa 死辅助入口、测试专用入口门控与跨模块 Span 辅助去重"]
  S0406["S0406<br/>unit_lower 入口交接与可空 when 清理壳模块收敛及整数算子映射去重"]
  S0407["S0407<br/>unit_lower 析构/CFG 壳模块收敛、expression_core 测试遗留迁移与 lowering_support 辅助去重"]
  S0408["S0408<br/>ssa 类型与源查询壳模块收敛及 null 字面量判定辅助去重"]
  S0409["S0409<br/>ssa/deinit、refine/build 凭证壳模块收敛及冗余路由/作用域状态退役"]
  S0410["S0410<br/>unit_lower 接口委托兼容死分支退役、refine 构建/准入/凭证壳模块收敛与 nullable_when 保留边界核定"]
  S0411["S0411<br/>ssa/integer_range、unit_lower 迭代清理与空值比较壳模块及 refine 有界路由壳模块退役"]
  S0412["S0412<br/>render、verify 及 lower_frontend Map 壳模块退役"]
  S0413["S0413<br/>verify_operation、verify_ownership 及 verify/content_flow 壳模块退役"]
  S0414["S0414<br/>lower_frontend 标量、枚举、闭包 ABI 与 Map 消费/守卫壳模块退役"]
  S0415["S0415<br/>lower_frontend 下 map_iteration 与 borrow_argument 壳子模块退役"]
  S0416["S0416<br/>lowering_support、map_source、borrow_result_support 及 lower_frontend 控制/清理壳子模块退役"]
  S0417["S0417<br/>verify、render、verify_operation、verify_ownership 及 refine/build 壳子模块退役"]
  S0418["S0418<br/>refine 借用凭证/准入壳模块及 lower_frontend 守卫/容器/闭包壳子模块退役"]
  S0419["S0419<br/>lower_frontend 绑定、非空断言、Map 结果/资源析构与 map_iteration 壳子模块退役"]
  S0420["S0420<br/>lowering_support、integer、verify_ownership/reborrow、refine 接收者/借用凭证及 lower_frontend/drops 壳子模块退役"]
  S0421["S0421<br/>unit_lower 可空证明/分支、map_source 交接、verify/module 及 lower_frontend 迭代/循环壳子模块退役"]
  S0422["S0422<br/>refine/emit/statements、verify_operation、verify_ownership/provider_lifetime、unit_lower/closure/layout 及 lower_frontend 实例/接收者壳子模块退役"]
  S0423["S0423<br/>map_iteration、refine/build、unit_plan、unit_lower 及可空清理壳子模块退役"]
  S0424["S0424<br/>borrow_result_support、orchestrate、可空清理及 lower_frontend 壳子模块退役"]
  S0425["S0425<br/>nullable_if_cleanup、map_iteration、outer_borrowed_while、unit_lower 及 refine 壳子模块退役"]
  S0426["S0426<br/>unit_lower、map_iteration、map_consume 及 unit_plan 壳子模块退役"]
  S0427["S0427<br/>map_iteration、nullable_borrowed_cleanup、refine 及 lower_frontend 壳子模块退役"]
  S0428["S0428<br/>model/constant、render/types、verify_ownership/map、provider、refine 及 lower_frontend 壳子模块退役"]
  S0429["S0429<br/>map_iteration、closure、verify_ownership/borrow_result、map_source/formation 及 unit_lower 壳子模块退役"]
  S0430["S0430<br/>outer_borrowed_while、verify/closure_escape、verify_operation 及 lower_frontend 壳子模块退役"]
  S0431["S0431<br/>map_source_unit_contract、range、map_iteration/local/identity、nullable_when、nominal、loop_control/nullable_while、borrow_result 及 borrow_argument 壳子模块退役"]
  S0432["S0432<br/>source_owner、local_storage、string_clone、checkpoint、carrier、closure/runtime_tests、nullable_numeric_cleanup/tests 及 orchestrate/registration_tests 壳子模块退役"]
  S0433["S0433<br/>refine 五类借用凭证 ci_tests、verify/closure_escape/types/graph_tests 及 verify_operation/map 壳子模块退役"]
  S0434["S0434<br/>verify_operation/map/tests、verify_ownership 字段与生命周期测试及 unit_lower 闭包/类型原点测试壳子模块退役"]
  S0435["S0435<br/>unit_lower/control/result_tests、item_operand_ssa_test_support 及 lower_frontend 守卫与实例测试壳子模块退役"]
  S0436["S0436<br/>unit_lower 借用/编排/字段可空测试、verify_ownership/root_exchange_tests 及 lower_frontend 实例/闭包/待定调用/借用清理测试壳子模块退役"]
  S0437["S0437<br/>lambda_preflight_tests、outer_borrowed_while 守卫、key_return 身份及 lower_frontend 条件事实/所有权原语/局部迭代/可空载体/源闭包壳子模块退役"]
  S0438["S0438<br/>outer_borrowed_while、source_owner/handoff、map_iteration 退出/成形/临时项及可空清理载体与源证明壳子模块退役"]
  S0439["S0439<br/>numeric_iteration、map_consume、map_iteration 根/资源/校验/源及 rc_nullable_while_presence_identity 壳子模块退役"]
  S0440["S0440<br/>rc_nullable_while_identity_queries、same_guard、map_loop/operand_unit_identity、owner_consumer_test_support 及 loop_control/instances 壳子模块退役"]
  S0441["S0441<br/>container_lowering_tests 三子壳及剩余 lower_frontend 支撑/清理壳子模块退役"]
  S0442["S0442<br/>range_lowering_tests、unit_lower_container_tests、unit_plan_tests、borrowed_generate_tests 及 source_forms 子壳模块退役"]
  S0443["S0443<br/>owned_source_return、range_lowering_tests、local_arguments、nested 及 temporary_exits 子壳模块退役"]
  S0444["S0444<br/>loan_region_ssa_tests 下观察器、接收者、具名借用、临时借用兄弟及有限字面量测试壳子模块退役"]
  S0445["S0445<br/>loan_region_ssa_tests 下临时借用、绑定凭证、父子探针、多临时乘积及 range_lowering_tests/view_source 壳子模块退役"]
  S0446["S0446<br/>range_lowering_tests 下局部控制流、断言、支撑、比较边界及接收者测试壳子模块退役"]
  S0447["S0447<br/>unit_lower_receiver_tests、sequential_for_lowering_tests、nullable_operation_tests、unit_enum_regression_tests 及 lowering_entry_contract_tests 子壳模块退役"]
  S0448["S0448<br/>map_provider_exits_pipeline_tests 测试域叶子薄壳子模块批量退役（132 个）"]
  S0449["S0449<br/>其余测试域叶子薄壳子模块批量退役（42 个）"]
  S0450["S0450<br/>下一层叶子薄壳与同级测试小文件批量收敛（62 个）"]
  S0451["S0451<br/>跨父模块测试薄壳批量打包收敛（22 个）"]
  S0452["S0452<br/>lang-codegen 非 ssa 子树叶子薄壳与同级测试小文件批量收敛（129 个）"]
  S0453["S0453<br/>lang-codegen 剩余同目录 include_str! 薄壳、llvm 子树同级模块与跨父测试小文件批量收敛（37 个）"]
  S0454["S0454<br/>无家族触发的直线标量函数进入细化层"]
  S0455["S0455<br/>owned pointer-like nullable when 迁入细化层"]
  S0456["S0456<br/>Runtime buffer 职责分离与历史尺寸额度退休"]
  S0457["S0457<br/>Native 入口测试职责与根文件尺寸欠账"]
  S0458["S0458<br/>SSA verifier 职责与历史尺寸欠账"]
  S0459["S0459<br/>SSA tagged/provider 测试职责与尺寸欠账"]
  S0460["S0460<br/>Verifier 借用调用与 place 测试职责归位"]
  S0461["S0461<br/>SSA model 错误与 numeric proof 来源职责归位"]
  S0462["S0462<br/>Refine 调用与 CFG 汇合职责归位"]
  S0463["S0463<br/>Ownership operation 与 lowering 领域职责归位"]
  S0464["S0464<br/>Native 接口/委托与接收者测试领域归位"]
  S0465["S0465<br/>LLVM instruction 分发按 operation 家族归位"]
  S0466["S0466<br/>名称解析表达式遍历职责归位"]
  S0467["S0467<br/>类型检查容器与 lambda 领域归位"]
  S0468["S0468<br/>Lexer 与调用恢复测试领域归位"]
  S0469["S0469<br/>表达式与资源交换测试领域归位"]
  S0470["S0470<br/>类型表、typed产物实现与短路测试归位"]
  S0471["S0471<br/>Unit签名类型解析与body产物实现归位"]
  S0472["S0472<br/>Unit canonical、委托与ownership产物归位"]
  S0473["S0473<br/>Drop表达式遍历与Unit place访问检查归位"]
  S0474["S0474<br/>Single ownership运行与声明职责归位"]
  S0475["S0475<br/>Fixture发现、执行与合同测试归位"]
  S0476["S0476<br/>Conditional leaf实例回放器归位"]
  S0477["S0477<br/>Parser 与 Formatter 往返差分首片"]
  S0478["S0478<br/>普通块表达式离线差分"]
  S0479["S0479<br/>显式词法块 block { ... } 与带括号调用跨行尾 lambda 附着"]
  S0480["S0480<br/>新表面语法增量门禁接入提案与 Spec 模板（F5）"]
  S0481["S0481<br/>Tree-sitter 与 parse_file 完整文件差分首片（F4b）"]
  S0482["S0482<br/>独立参考词法机差分验证（F3b）"]
  S0483["S0483<br/>F3d 泛型调用、Lambda 与 SPEC-0479 独立参考解析差分（F3d→F4a）"]
  S0484["S0484<br/>F3e 声明、类族与完整文件独立参考解析差分（F3e→F4a）"]
  S0485["S0485<br/>F3c 18 级表达式运算符层级独立参考解析差分（F3c→F4a）"]
  S0486["S0486<br/>四入口统一观察适配器与恢复/边界契约矩阵（F0b）"]
  S0487["S0487<br/>F4c Formatter 全 AST 往返差分扩展"]
  S0488["S0488<br/>收口 editors/tree-sitter 已知文法漂移（TS-03 / TS-05 / TS-07）"]
  S0489["S0489<br/>F2a 窄普通括号恢复原型评估与停止/反例契约见证"]
  S0490["S0490<br/>F6 首片 angle_group_closers 双轨机器证明（Lean 4 + Kani）与路径触发轻量 CI"]
  S0491["S0491<br/>收口 editors/tree-sitter 剩余已知文法漂移（TS-01 / TS-02 / TS-04）"]
  S0492["S0492<br/>F6 第二片 OrdinaryGroups 栈计数不变量与 GroupClosers::confirmed_closer 水位单调性双轨证明"]
  S0493["S0493<br/>F4b 完整文件 Tree-sitter 差分路径触发轻量 CI 接入"]
  S0494["S0494<br/>F5 表面语法增量门禁脚本化校验与单测"]
  S0495["S0495<br/>E2 两源 Unit CI 门禁的可撤回影子试点与双宿主 A/B 对账"]
  S0496["S0496<br/>正式 CI 切换 E2 Replay 与 E2 两源 Unit 为唯一产物锁多核执行器"]
  S0497["S0497<br/>正式 CI Targeted Tests 按独立套件拆分为并行矩阵作业"]
  S0498["S0498<br/>F6 第三片 GroupOwners 词法深度与 terminal_owner_events 栈平衡双轨证明"]
  S0499["S0499<br/>F6 第四片 ElsePoisonTail 缓存可靠与同行花括号保留双轨证明"]
  S0500["S0500<br/>F6 第五片 Pratt 运算符优先级、结合律与非结合链检出双轨证明"]
  S0501["S0501<br/>收口 editors/tree-sitter 块与 Lambda 同行无分隔符语句漂移（TS-05 闭环）"]
  S0502["S0502<br/>双宿主 Targeted Tests 统一启用有限调试符号（debug=1）与独立缓存前缀"]
  S0503["S0503<br/>正式 CI 切换 D10 目录身份与 Scalar Owner 门禁为唯一产物锁多核执行器"]
  S0504["S0504<br/>F5 表面语法增量门禁路径触发轻量 CI 接入"]
  S0505["S0505<br/>F6 第八片 validate_lexemes 词法流连续划分、严格单调与唯一 EOF 契约双轨证明"]
  S0506["S0506<br/>F6 第九片 diagnostic_anchor_prefix 前缀和单调性与区间诊断锚点查询双轨证明"]
  S0507["S0507<br/>F6 第十片 StrictCallTrialIndex 索引单调性、反向 DP 路径与递归预算双轨证明"]
  S0508["S0508<br/>F6 第六片 Stops / TypeStops / DeclarationStops 边界传播格与硬分隔符不屏蔽双轨证明"]
  S0509["S0509<br/>F6 第七片 LambdaHeaderIndex 单遍流式 DFA 等价性与线性步数双轨证明"]
  S0510["S0510<br/>F6 第十一片 LexicalRecoveryIndex 词法 owner 栈健全性与 verified_events 构造双轨证明"]
  S0511["S0511<br/>lang-lsp 显式工作区 manifest 加载与诊断源码片段上下文"]
  S0512["S0512<br/>F6 第十二片 WhenEntryBody / SelectorScanState 换行新选择器与 if/else 平衡双轨证明"]
  S0513["S0513<br/>F6 第十三片 supertypes 委托边界、deinit 后缀决策与 Lambda 尾扫描双轨证明"]
  S0514["S0514<br/>F6 第十四片 block 块语句分隔符、换行边界、显式 block { 与缺失块根扫描双轨证明"]
  S0515["S0515<br/>F6 第十五片 postfix 后缀起始、带类型调用延续、实参边界与 callee 尾逆向扫描双轨证明"]
  S0516["S0516<br/>F6 第十六片 file 声明修饰符顺序状态机与文件头/顶层分隔符双轨证明"]
  S0517["S0517<br/>F6 第十七片 destructuring 局部解构起始、绑定循环防重报状态机与初始化器守卫双轨证明"]
  S0518["S0518<br/>F6 第十八片 type_ref 函数类型起始、扩展接收者点号停止、proven_type_closer 守卫与字符串毒化扫描双轨证明"]
  S0519["S0519<br/>F6 第十九片 lambda 块体循环分派、分号跳过、缺失闭合与 const val 守卫双轨证明"]
  S0520["S0520<br/>F6 第二十片 borrow_result 与 declaration_head 借用返回、局部借用守卫与扩展接收者前瞻双轨证明"]
  S0521["S0521<br/>F6 第二十一片 declaration 常量恢复、函数返回分派、参数模式前瞻与值参数守卫双轨证明"]
  S0522["S0522<br/>F6 第二十二片 operator 非法相邻运算符、表达式/类型起始、毒化层级与中缀规则表双轨证明"]
  S0523["S0523<br/>F6 第二十三片 expression 前缀运算符、when 条件分派、return 守卫、括号分组尾与字符串闭合双轨证明"]
  S0524["S0524<br/>F6 第二十四片 class 分类器策略、成员上下文规则、名称/枚举边界与非法前缀双轨证明"]
  S0525["S0525<br/>F6 第二十五片 core 递归守卫、逆向有效词法扫描与上下文传播双轨证明"]
  S0526["S0526<br/>F6 第二十六片 boundary 起始集层级、NameContext 停止一致性与修饰符/恢复映射双轨证明"]
  S0527["S0527<br/>DWARF 函数参数与局部变量调试信息"]
  S0528["S0528<br/>DWARF String 调试类型与参数/局部变量信息"]
  S0529["S0529<br/>F6 第二十七片 when_boundary/compound 复合选择器栈扫描、分组延续与元素动作双轨证明"]
  S0530["S0530<br/>F6 第二十八片 recovery 声明主恢复循环与 trial/recovery 类型列表闭合双轨证明"]
  S0531["S0531<br/>F6 第二十九片 lexer 模式栈、插值花括号深度、转义分类与字符字面量闭合双轨证明"]
  S0532["S0532<br/>F6 第三十片 lexer/numeric_and_words 数字下划线状态机、数值后缀、标识符字节与最长匹配符号/词表双轨证明"]
  S0533["S0533<br/>F6 第三十一片 source 行索引、换行查询、列检查点与 UTF-16 偏移双轨证明"]
  S0534["S0534<br/>F6 第三十二片 formatting 保守格式化分隔符栈、缩进与水平空白规则双轨证明"]
  S0535["S0535<br/>F6 第三十三片 diagnostic 错误码解析、单行文本校验、目录去重与排序秩双轨证明"]
  S0536["S0536<br/>F6 第三十四片 name_resolution 作用域链、插入重载与引用优先级双轨证明"]
  S0537["S0537<br/>F6 第三十五片 type_checking/argument_mapping 实参映射与参数模式兼容性双轨证明"]
  S0538["S0538<br/>F6 第三十六片 type_checking/literal_value 整数字面量幅值解码双轨证明"]
  S0539["S0539<br/>F6 第三十七片 ownership_checking/capture_rules 闭包捕获作用域、源码包含与传递能力半格双轨证明"]
  S0540["S0540<br/>F6 第三十八片 type_checking/integer_range 整数内建与范围运算派发双轨证明"]
  S0541["S0541<br/>F6 第三十九片 type_checking/constant_value 常量整数运算与字符串长度不变量双轨证明"]
  S0542["S0542<br/>F6 第四十片 ownership_checking/place_overlap 逻辑 Place 重叠与元素索引别名双轨证明"]
  S0543["S0543<br/>F6 第四十一片 type_checking/borrow_result 借用返回来源与文本存储原语签名双轨证明"]
  S0544["S0544<br/>F6 第四十二片 ownership_checking/loan_conflict 借用冲突矩阵与访问降级双轨证明"]
  S0545["S0545<br/>F6 第四十三片 type_checking/expression_use 表达式语境与 inout 存储解包双轨证明"]
  S0546["S0546<br/>F6 第四十四片 type_checking/source_authority、rc 与 string 来源授权与内建所有权模式双轨证明"]
  S0547["S0547<br/>F6 第四十五片 type_checking/flow_effects 布尔抽象代数、反向需求与流版本恢复双轨证明"]
  S0548["S0548<br/>F6 第四十六片 type_checking/nullable_when 与 control_body 域互斥与尾表达式解包双轨证明"]
  S0549["S0549<br/>F6 第四十七片 type_checking/flow_effects（when_prefix 与 syntactic_jumps）前缀扫描与语法必停双轨证明"]
  S0550["S0550<br/>F6 第四十八片 type_checking/result_source 与 declaration_frontier 载体来源准入与声明前沿双轨证明"]
  S0551["S0551<br/>F6 第四十九片 ownership_checking/handoff 与 const_handoff 交接身份门双轨证明"]
  S0552["S0552<br/>F6 第五十片 type_checking/constant_graph SCC 循环过滤与短路自环检测双轨证明"]
  S0553["S0553<br/>F6 第五十一片 ownership_checking/loop_no_carry 8 阶段生命周期状态机与锁存双轨证明"]
  S0554["S0554<br/>F6 第五十二片 ownership_checking/borrow_last_use 借用存活闭包、死绑定划分与直线表达式过滤双轨证明"]
  S0555["S0555<br/>F6 第五十三片 ownership_checking/element_index 有符号 i128 索引折叠与溢出拒绝双轨证明"]
  S0556["S0556<br/>F6 第五十四片 type_checking/range_extension 与 text_extension 宿主授权绑定与文本签名矩阵双轨证明"]
  S0557["S0557<br/>F6 第五十五片 type_checking/final_admission 与 check_ownership 入口身份门及阻断错误扫描双轨证明"]
  S0558["S0558<br/>F6 第五十六片 analysis/unit_display_completion 隐式 Display 补全身份门、资格门与调用派发过滤双轨证明"]
  S0559["S0559<br/>F6 第五十七片 type_checking/range_type_uses N1a 使用位置门禁与短路求值双轨证明"]
  S0560["S0560<br/>F6 第五十八片 analysis/unit_recovery 与 unit_basic_ownership 恢复分流及短路门禁双轨证明"]
  S0561["S0561<br/>F6 第五十九片 type_checking/canonical 规范化类型表槽位规划、后缀截断计数与索引边界双轨证明"]
  S0562["S0562<br/>F6 第六十片 ownership_checking/cleanup_condition 多路决策 DAG 代数化简、均匀折叠与分支边界双轨证明"]
  S0563["S0563<br/>F6 第六十一片 ownership_checking/callable_provenance/graph 平坦来源半格、高度界与均匀合并折叠双轨证明"]
  S0564["S0564<br/>F6 第六十二片 type_checking/constant_evaluation 逻辑二元短路、负整数字面量直通与求值步进分流双轨证明"]
  S0565["S0565<br/>F6 第六十三片 type_checking/map_iteration 与 map_iteration_validation 构造器双射、来源一致性及分量校验双轨证明"]
  S0566["S0566<br/>F6 第六十四片 declaration_index 顶层普通函数准入、函数形态投影与签名终点短路解析双轨证明"]
  S0567["S0567<br/>v1 双宿主验收证据首片"]
  S0568["S0568<br/>F6 第六十六片 lang-lsp/semantic_tokens 增量 Delta 编码、差异窗口缩放与符号分类双轨证明"]
  S0569["S0569<br/>F6 第六十七片 lang-lsp/rename 偏移平移短路、编辑区间非重叠与切片边界双轨证明"]
  S0570["S0570<br/>Result 丢弃诊断"]
  S0571["S0571<br/>F6 第六十九片 lang-lsp/signature_help 反向定界符扫描、未闭合括号恢复计数与调用前缀判定双轨证明"]
  S0572["S0572<br/>F6 第七十片 lang-lsp/workspace_manifest 十六进制解码、TOML 注释裁剪与 URI 字节分类双轨证明"]
  S0573["S0573<br/>F6 第七十一片 lang-lsp/source_set ADR-0021 头部元数据优先级、路径段校验与逻辑路径结构守卫双轨证明"]
  S0574["S0574<br/>F6 第七十二片 lang-lsp/symbols 声明命名空间去重、外层成员 Span 偏序与符号种类双射双轨证明"]
  S0575["S0575<br/>F6 第七十三片 lang-lsp/scope_query 表达式最佳候选严格偏序、边界守卫与尖括号反向步进双轨证明"]
  S0576["S0576<br/>F6 第七十四片 lang-lsp/code_actions 区间重叠代数、头部导入插入偏移与未使用导入整行删除边界双轨证明"]
  S0577["S0577<br/>F6 第六十五片 lang-lsp/position_adapter 行边界扫描、UTF-16 列步进与变更范围双轨证明"]
  S0578["S0578<br/>F6 第六十八片 lang-lsp/diagnostic_adapter 严重度双射、源码片段准入与关联标签路由双轨证明"]
  S0583["S0583<br/>F6 轨道 C 首片 lang-cli-kernel/cli_args 零 LLVM 子 Crate 拆分与全局选项/退出码双轨证明"]
  S0584["S0584<br/>F6 lang-cli-kernel/diagnostic_escape 源码名单行转义长度上下界与严重度标签双轨证明"]
  S0585["S0585<br/>F6 lang-cli-kernel/run_control 取消信号位编码、SIGKILL 升级与 PGID 保护回收门禁双轨证明"]
  S0586["S0586<br/>F6 lang-cli-kernel/project_manifest 项目名字符集、Windows 盘符前缀与源码根校验双轨证明"]
  S0587["S0587<br/>F6 lang-cli-kernel/format_args 格式化子命令参数分类与 --check/输出退出码决策双轨证明"]
  S0588["S0588<br/>F6 lang-cli-kernel/check_args 检查子命令参数分类与退出码双射双轨证明"]
  S0589["S0589<br/>F6 lang-cli-kernel/native_args 单文件子进程退出码映射与清理状态守卫双轨证明"]
  S0590["S0590<br/>F6 lang-cli-kernel/project_args 项目构建/运行固定参数分类与清理状态守卫双轨证明"]
  S0591["S0591<br/>F6 lang-cli-kernel/doc_and_source_set 文档导出与 source-set 参数分类及 ADR-0021 路径守卫双轨证明"]
  S0592["S0592<br/>F6 lang-lsp/definition 半开/右边界匹配互斥、重命名基数门禁与引用声明过滤双轨证明"]
  S0593["S0593<br/>F6 lang-lsp/navigation_extras 折叠尾行裁剪、连续行注释归并与最内层表达式偏序双轨证明"]
  S0594["S0594<br/>F6 lang-lsp/ide_features 范围包含端点、类型格式化深度截断与声明头扫描状态机双轨证明"]
  S0595["S0595<br/>F6 lang-lsp/completion Snippet 插入决策、成员与顶层可见性门禁及补全种类映射双轨证明"]
  S0596["S0596<br/>F6 lang-lsp/unit_session Overlay 生命周期门禁与已关闭文档磁盘新鲜度路由双轨证明"]
  S0597["S0597<br/>F6 lang-lsp/server 同步模式能力、全量变更守卫、单元通知路由与定义响应形态双轨证明"]
  S0598["S0598<br/>F6 lang-cli-kernel/root_overlap 源码根逻辑祖先严格长度递增、反自反与对称重叠双轨证明"]
  S0599["S0599<br/>F6 lang-cli-kernel/bootstrap_paths 单文件三路路径互斥与产物预检优先级双轨证明"]
  S0600["S0600<br/>F6 lang-cli-kernel/standard_root 标准源根名称避让鸽巢上界与首个空闲后缀选择双轨证明"]
  S0601["S0601<br/>F6 lang-cli-kernel/build_plan_args 单文件构建/运行参数分类与项目委派优先级双轨证明"]
  S0602["S0602<br/>F6 lang-cli-kernel/linker_outcome 链接器取消优先与退出结果判定双轨证明"]
  S0603["S0603<br/>F6 lang-cli-kernel/artifact_staging 私有 staging 归属校验与防误删清理决策双轨证明"]
  S0604["S0604<br/>F6 lang-cli-kernel/unit_entry_selection 单文件与项目编译单元入口选择多阶段优先级双轨证明"]
  S0605["S0605<br/>F6 lang-cli-kernel/experimental_d10_args 实验对象命令参数分类、输出路径守卫与退出码双轨证明"]
  S0606["S0606<br/>F6 lang-cli-kernel/project_path_guard 项目输出路径重叠/重入保护与双文件用户对判定双轨证明"]
  S0607["S0607<br/>F6 lang-cli-kernel/discovery_entry_filter 项目源码发现目录项路由与根约束守卫双轨证明"]
  S0608["S0608<br/>F6 lang-cli-kernel/machine_diagnostic_schema ADR-0014 机器诊断版本与标签双射双轨证明"]
  S0609["S0609<br/>F6 lang-cli-kernel/unit_intake_gate 编译单元密封资源细化准入与 Display 补全门禁双轨证明"]
  S0610["S0610<br/>F6 lang-cli-kernel/subcommand_dispatch CLI 顶层子命令路由与实验特性门禁双轨证明"]
  S0611["S0611<br/>F6 lang-cli-kernel/experimental_d10_split 双源码对象拆分命令参数分类与源路径去重双轨证明"]
  S0612["S0612<br/>F6 lang-cli-kernel/resource_intake_policy 跨文件资源细化准入对称性与单调用方约束双轨证明"]
  S0613["S0613<br/>F6 lang-cli-kernel/manifest_header 项目清单元数据版本与源码根非空优先级校验双轨证明"]
  S0614["S0614<br/>F6 lang-cli-kernel/doc_param_mode 文档 API 参数传递模式标签双射与 Schema 版本双轨证明"]
  S0615["S0615<br/>F6 lang-cli-kernel/stderr_newline_join 标准错误换行拼接判定与长度边界双轨证明"]
  S0616["S0616<br/>F6 lang-cli-kernel/signal_exit_status POSIX 信号取消退出码映射与单射性双轨证明"]
  S0617["S0617<br/>F6 lang-cli-kernel/source_root_segment_guard 源码根路径段元数据校验优先级双轨证明"]
  S0618["S0618<br/>F6 lang-cli-kernel/temp_dir_retry 运行临时目录有界碰撞重试状态机双轨证明"]
  S0619["S0619<br/>F6 lang-cli-kernel/output_preflight 项目构建输出路径预检优先级双轨证明"]
  S0620["S0620<br/>F6 lang-cli-kernel/linker_driver_args 宿主原生链接驱动路径与 -lm 标志选择双轨证明"]
  S0621["S0621<br/>F6 lang-cli-kernel/standard_register_retry 标准源码重名避让鸽笼界与有界重试双轨证明"]
  S0622["S0622<br/>F6 lang-cli-kernel/debug_bundle_guard macOS .dSYM 调试包条目校验与后缀长度双轨证明"]
  S0623["S0623<br/>F6 lang-cli-kernel/parent_dir_fallback 空父路径回退当前目录 . 与幂等长度双轨证明"]
  S0624["S0624<br/>F6 lang-cli-kernel/stage_reserve_retry 私有构建暂存目录有界碰撞重试状态机双轨证明"]
  S0625["S0625<br/>F6 lang-cli-kernel/native_single_build_args 单文件 kovenc build 参数形态分类双轨证明"]
  S0626["S0626<br/>F6 lang-cli-kernel/native_single_run_args 单文件 kovenc run 参数形态分类双轨证明"]
  S0627["S0627<br/>F6 lang-cli-kernel/build_cleanup_exit_status 构建暂存清理失败状态码升级双轨证明"]
  S0628["S0628<br/>F6 lang-cli-kernel/d10_output_locator 实验 D10 对象输出路径初始预检与规范化定位双轨证明"]
  S0629["S0629<br/>F6 lang-cli-kernel/project_ko_output_guard 项目 .ko 输出重入源码发现守卫双轨证明"]
  S0630["S0630<br/>F6 lang-cli-kernel/physical_root_overlap 项目物理源码根对称前缀重叠判定双轨证明"]
  S0631["S0631<br/>F6 lang-cli-kernel/selector_segments_guard 项目入口选择器点分段非空与全合法校验双轨证明"]
  S0632["S0632<br/>F6 lang-cli-kernel/package_component_match 单文件包段路径组件匹配与逻辑段计数双轨证明"]
  S0633["S0633<br/>F6 lang-cli-kernel/d10_admission_failure 实验 D10 所有权准入失败诊断与延迟分流双轨证明"]
  S0634["S0634<br/>F6 lang-codegen-kernel/inline_nullable_niche 内联空指针优化与整数范围类型端点双轨证明"]
  S0635["S0635<br/>F6 lang-codegen-kernel/ssa_type_ownership 聚合类型所有权格合并律双轨证明"]
  S0636["S0636<br/>F6 lang-codegen-kernel/call_abi_arity 调用 ABI 结果位次与借用槽边界双轨证明"]
  S0637["S0637<br/>F6 lang-codegen-kernel/target_layout_align 目标布局对齐、无符号位宽上限与字段累加双轨证明"]
  S0638["S0638<br/>F6 lang-codegen-kernel/ssa_verify_type_rules SSA 类型校验位宽、签名返回与 Map 键门禁双轨证明"]
  S0639["S0639<br/>F6 lang-codegen-kernel/llvm_int_width LLVM 后端整数位宽分类双射双轨证明"]
  S0640["S0640<br/>F6 lang-codegen-kernel/tagged_union_storage Tagged Union 底层存储单元计数双轨证明"]
  S0641["S0641<br/>F6 lang-codegen-kernel/e2_occurrence_bounds E2 双源出现基数与键映射双射双轨证明"]
  S0642["S0642<br/>F6 lang-codegen-kernel/deinit_signature_gate deinit 析构签名与入口参数门禁双轨证明"]
  S0643["S0643<br/>F6 lang-codegen-kernel/callable_view_admission CallableView 参数、返回与存储槽位准入双轨证明"]
  S0644["S0644<br/>F6 lang-codegen-kernel/named_type_identity 命名 SSA 类型身份与索引一致性双轨证明"]
  S0645["S0645<br/>F6 lang-codegen-kernel/closure_capture_slots 具体闭包捕获与环境聚合槽位匹配双轨证明"]
  S0646["S0646<br/>F6 lang-codegen-kernel/decimal_buffer_bound LLVM 十进制格式化缓冲区上界与位数计数双轨证明"]
  S0647["S0647<br/>F6 lang-codegen-kernel/map_container_admission Map 值存储、可空 Map 互斥与 NullableHandle 准入双轨证明"]
  S0648["S0648<br/>F6 lang-codegen-kernel/inout_alias_disjointness inout 独占借用不相交性与写回激活门禁双轨证明"]
  S0649["S0649<br/>F6 lang-codegen-kernel/scoped_effect_gate 作用域可调用包单退出门禁与无环遍历双轨证明"]
  S0650["S0650<br/>F6 lang-codegen-kernel/dominance_order_gate SSA 定义先于使用与 CFG 支配关系裁决双轨证明"]
  S0651["S0651<br/>F6 lang-codegen-kernel/carry_column_dedup Carry 列与单前沿槽位复用/追加双轨证明"]
  S0652["S0652<br/>F6 lang-codegen-kernel/ssa_aggregate_union_gate SSA 聚合与标签联合所有权推导双轨证明"]
  S0653["S0653<br/>F6 lang-codegen-kernel/range_view_admission RangeView 嵌入槽位禁用与源列表准入双轨证明"]
  S0654["S0654<br/>F6 lang-codegen-kernel/string_ownership_operand String 视图操作数可用性与独占借用冲突双轨证明"]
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
  S0915["S0915<br/>受限线程前端（koven.concurrent 的 thread 与 join）"]
  S0916["S0916<br/>无参 lambda 的 return 参与定型与推导"]
  S0917["S0917<br/>受限线程 channel 前端（Channel、Sender、Receiver）"]
  S0918["S0918<br/>受限线程 lowering（thread、join 与隐式 join）"]
  S0919["S0919<br/>受限 channel lowering（channel、send、clone、receive 与端点析构）"]
  S0920["S0920<br/>具名 owned 可空 MoveOnly 局部的 Elvis 汇合"]
  S0921["S0921<br/>调用临时值作 Elvis 左侧的汇合"]
  S0922["S0922<br/>分支与嵌套块内的 owned Elvis 汇合"]
  S0923["S0923<br/>解构 Nothing 源类型的 L0172 与声明终止性锁定（E1b）"]
  S0924["S0924<br/>无分量解构源类型统一报 L0172"]
  S0925["S0925<br/>十个 V1 验收程序的 Linux ASan/LSan 证据"]
  S0926["S0926<br/>koven.io.File 便利文件读写"]
  S0927["S0927<br/>NET0 socket owner、release token 与平台适配层"]
  S0928["S0928<br/>编辑器消费本地模块源码图"]
  S0929["S0929<br/>用户程序性能基线首片"]
  S0930["S0930<br/>用 kovenc test 运行用户项目测试"]
  S0931["S0931<br/>安全调用 ?.（Copyable 结果切片）"]
  S0932["S0932<br/>MoveOnly Result 传播与借用 class 字段实参的 Refine 支持"]
  S0933["S0933<br/>条件分支消费资源接收者及 Result 错误退出"]
  S0934["S0934<br/>普通 class 的字段返回清理与 String 插值借用"]
  S0935["S0935<br/>MoveOnly enum 的消费式匹配"]
  S0936["S0936<br/>磁盘工作区发现、热重载与成员切换"]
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
  S0948["S0948<br/>隔离 Linux 运行峰值采样并定位计时噪声"]
  S0949["S0949<br/>性能采样证据转存与离线核验"]
  S0950["S0950<br/>单独采样单文件 check"]
  S0951["S0951<br/>泛型 class 的 companion 泛型工厂原生构建"]
  S0952["S0952<br/>多层成员路径字段赋值的 Refine 支持"]
  S0953["S0953<br/>Linux ASan/LSan 覆盖全部 run_ok probe"]
  S0954["S0954<br/>可空标量主体的 when 与调用临时值的 ?. 接收者"]
  S0955["S0955<br/>消除单次前端检查中的重复校验与复制"]
  S0956["S0956<br/>用户项目测试兼容性与验收基线"]
  S0957["S0957<br/>工作区与本地源码模块"]
  S0958["S0958<br/>项目测试阶段计时与前端复用"]
  S0959["S0959<br/>循环中根位置的栈空间复用"]
  S0960["S0960<br/>所有权内核迁入 lang-frontend-kernel 并以影子模式接入"]
  S0961["S0961<br/>字段投影 receiver 与元素字段实参的内部错误"]
  S0962["S0962<br/>Comparable 的 Char、浮点实例与 String 排序"]
  S0963["S0963<br/>L11 泛型资源轨道核对与 p27_thread 语料勘误"]
  S0964["S0964<br/>owned Elvis 作调用实参、在循环体内与读取收窄局部的回退"]
  S0965["S0965<br/>koven.io.Directory.list"]
  S0966["S0966<br/>可信扩展声明统一基底"]
  S0967["S0967<br/>lambda 结果参与泛型推导（S2）"]
  S0968["S0968<br/>非空 mapOf / mutableMapOf（S6）"]
  S0969["S0969<br/>koven.system.exitProcess"]
  S0970["S0970<br/>所有权逐源遍历与类型固定点重放"]
  S0971["S0971<br/>NET1 同步 TCP 流"]
  S0972["S0972<br/>forEach 与集合高层基础 API（L16，不含 first/last）"]
  S0973["S0973<br/>顺序容器包含性 in / !in（F7）"]
  S0974["S0974<br/>koven.math 的 pow 可信扩展（E8 部分）"]
  S0975["S0975<br/>所有权影子对照范围外收敛（第一批）"]
  S0976["S0976<br/>所有权影子随机差分与带 &amp; 实参的名称区间"]
  S0977["S0977<br/>所有权影子对照的 CI 零分歧门禁"]
  S0978["S0978<br/>所有权影子在循环中的报告次序"]
  S0979["S0979<br/>成员测试与多模块运行成本"]
  S0980["S0980<br/>owned 集合算法 S3 批次 A（map / fold / contains / indexOf）"]
  S0981["S0981<br/>when 分支条件中的顺序容器 in / !in"]
  S0990["S0990<br/>所有权影子中捕获不可用的 lambda 不检查其体"]
  S0991["S0991<br/>大型程序的主体检查与固定点重放成本"]
  S0992["S0992<br/>NET2 同步未连接 UDP"]
  S0996["S0996<br/>所有权影子中循环体内 lambda 体出错时不报回边"]
  S1003["S1003<br/>所有权影子中可能移出的 &amp; 实参先报不可用"]
  S1004["S1004<br/>所有权影子中循环之后的代码见一轮循环体的移出"]
  S1005["S1005<br/>所有权影子中经成员折算的保留根被后续操作数共享使用"]
  S1006["S1006<br/>所有权影子中经多块循环条件的循环出口"]
  S1007["S1007<br/>所有权影子中移动专属字段的写入"]
  S1008["S1008<br/>所有权影子中以移动专属元素下标为初值的借用局部"]
  S1009["S1009<br/>所有权影子中循环内的分量移出"]
  S1010["S1010<br/>所有权影子中的嵌套 lambda"]
  S1011["S1011<br/>所有权影子中 lambda 体内经共享捕获的字段写入"]
  S1012["S1012<br/>所有权影子中循环内 lambda 的首轮不可用捕获"]
  S1013["S1013<br/>所有权影子中 lambda 体内对共享捕获的独占借用"]
  S1014["S1014<br/>所有权影子中 lambda 体内对共享捕获的元素赋值"]
  S1015["S1015<br/>所有权影子中的多级字段写入"]
  S1016["S1016<br/>所有权影子中 lambda 体内以体内名称为根的写入"]
  S1017["S1017<br/>所有权影子中捕获冲突的 lambda 不查体"]
  S1018["S1018<br/>所有权影子中循环内借用局部计为前端不支持"]
  S1019["S1019<br/>所有权影子中 lambda 体内对共享捕获元素的独占借用"]
  S1020["S1020<br/>所有权影子中 lambda 体内整值替换移动专属的 var 捕获"]
  S1021["S1021<br/>启用循环体内的借用局部（Guide v0.95 R-loop）"]
  S1022["S1022<br/>E3 循环体内借用局部的 native lowering"]
  S1031["S1031<br/>NET3 已连接 UDP 与区间读写"]
  S1032["S1032<br/>NET3 主机名解析"]
  S1033["S1033<br/>NET3 带 scope 的 IPv6 地址"]
  S1034["S1034<br/>NET3 socket 超时运行时"]
  S1035["S1035<br/>放开 lambda 体内的借用调用投影"]
  S1036["S1036<br/>放开循环体内移动专属元素下标 borrow val 投影"]
  S1037["S1037<br/>借用局部消费与显式 &amp; 独占借用投影"]
  S1038["S1038<br/>放开 inout 形参移出投影"]
  S1039["S1039<br/>放开嵌套 lambda 内的赋值投影"]
  S1040["S1040<br/>可变捕获在 lambda 体内的独占借用与字段/下标写入投影"]
  S1041["S1041<br/>不可变或共享捕获槽在 lambda 体内的直接赋值投影"]
  S1042["S1042<br/>Copyable 跟踪槽只读下标与 Copy 模式结构解构投影"]
  S1044["S1044<br/>NET3 剩余超时重载"]
  S1045["S1045<br/>NET3 主机名解析超时"]
  S1046["S1046<br/>V2 调用构图与迁移前实验"]
  S1047["S1047<br/>v1 可空标量相等、文件写入与进程入口"]
  S1048["S1048<br/>V2 调用借用与资源清理对照"]
  S1049["S1049<br/>V2 借用返回与闭包捕获的影子覆盖"]
  S1050["S1050<br/>同步列表初始化器中的 View.map"]
  S1051["S1051<br/>可空 String 的多分支 when"]
  S1052["S1052<br/>v1 成员接收者的原生读取与调用"]
  S1053["S1053<br/>v1 可恢复表达式的短路与清理"]
  S1054["S1054<br/>V2 顺序容器元素访问的影子对照"]
  S1055["S1055<br/>v1 结构化值的等值能力"]
  S1056["S1056<br/>调用与遍历中的 Result 提前退出"]
  S1057["S1057<br/>可空字符串多分支匹配中的非空读取"]
  S1058["S1058<br/>V2 调用的短路求值与局部返回来源"]
  S1059["S1059<br/>临时父对象字段的安全读取"]
  S1060["S1060<br/>浮点与码点转换的可恢复回退"]
  S1061["S1061<br/>V2 条件交付的调用目标与资源路径核对"]
  S1062["S1062<br/>顺序集合中的 Unit 元素与同步调用"]
  S1063["S1063<br/>Box 只读载荷的可空字段读取"]
  S1064["S1064<br/>V2 条件资源的实际 SSA 与离线路径对照"]
  S1065["S1065<br/>实例方法共享实参中的连续 Result 传播"]
  S1066["S1066<br/>V2 借用返回调用中的下标实参"]
  S1067["S1067<br/>跨线程移动闭包的捕获能力影子判定"]
  S1068["S1068<br/>V2 影子调用中已持有借用与实参首错次序"]
  S1069["S1069<br/>值类中已具现枚举字段的等值上界"]
  S1070["S1070<br/>V2 布尔短路右侧的资源交付"]
  S1071["S1071<br/>可空标量的嵌套 Elvis 回退"]
  S1072["S1072<br/>顺序集合的可空 Unit 元素写入"]
  S1073["S1073<br/>V2 同调用借用后移出字段的首错"]
  S1074["S1074<br/>Map 借用遍历中的 Result 传播"]
  S1075["S1075<br/>含可空值类或枚举字段的等值上界"]
  S1076["S1076<br/>值类中可空名义字段的只读投影"]
  S1077["S1077<br/>同步函数值的按值 Unit 参数"]
  S1078["S1078<br/>V2 持有借用与字段前缀的移出判定"]
  S1079["S1079<br/>V2 循环逐轮资源交付与清理"]
  S1080["S1080<br/>V2 选择闭包的捕获来源与借用结束"]
  S1081["S1081<br/>临时接收者的共享方法实参传播"]
  S1082["S1082<br/>共享可空普通类形参的 when 分支读取"]
  S1083["S1083<br/>所有权内核影子对照与 V2 接管前评估"]
  S1084["S1084<br/>移动闭包的共享 Unit 实参"]
  S1085["S1085<br/>构造、下标和表达式保留已求值的副本"]
  S1086["S1086<br/>V2 短路初始化中的资源交付与清理"]
  S1087["S1087<br/>显式返回中的可空标量形参回退"]
  S1088["S1088<br/>V2 字段复制与后续嵌套实参的次序"]
  S1089["S1089<br/>V2 整根替换时右值错误的诊断次序"]
  S1090["S1090<br/>名义构造中的可空 Unit 字段"]
  S1091["S1091<br/>枚举的直接比较与 Equatable 上界"]
  S1092["S1092<br/>可空标量回退链中的顺序容器查询"]
  S1093["S1093<br/>V2 嵌套调用前的字段移出首错"]
  S1094["S1094<br/>V2 短路条件直接控制 if 的交付与清理"]
  S1095["S1095<br/>可空 Unit 与可复制集合元素的非空断言"]
  S1096["S1096<br/>可空字符串匹配中的具名比较值"]
  S1097["S1097<br/>V2 带下标的借用返回与前序字段移出"]
  S1098["S1098<br/>V2 选择闭包的多根共享捕获"]
  S1099["S1099<br/>自有可空类主体在非空分支读取字段"]
  S1100["S1100<br/>非空断言操作数提前退出"]
  S1101["S1101<br/>后续实参提前退出时归还 clone 结果的借用"]
  S1102["S1102<br/>下标提前退出时保留 MoveOnly 元素"]
  S1103["S1103<br/>V2 不可变局部保存短路条件后控制 if"]
  S1104["S1104<br/>V2 选择闭包合流后的同根冲突来源"]
  S1105["S1105<br/>V2 循环内条件交付与同步回调"]
  S1106["S1106<br/>V2 同名泛型直调的资源交付与返回"]
  S1107["S1107<br/>顺序容器字段下标的部分分支退出"]
  S1108["S1108<br/>直接携带浮点数的 Copyable 枚举判等"]
  S1109["S1109<br/>同步列表回调修改局部计数器"]
  S1110["S1110<br/>下标条件调用在实参内退出"]
  S1111["S1111<br/>V2 字段下标求值后的根可用性"]
  S1112["S1112<br/>临时可复制值类的可空字段读取"]
  S1113["S1113<br/>数组和可变列表的同步映射回调"]
  S1114["S1114<br/>V2 直接名称根连续下标与独占捕获读取对齐"]
  S1115["S1115<br/>V2 直接名称根元素赋值重访目标根对齐"]
  S1116["S1116<br/>inout 浮点与同步回调独占捕获的复合赋值"]
  S1117["S1117<br/>同步 map 独占捕获借用非标量输入元素生成标量列表"]
  S1118["S1118<br/>V2 借用局部元素冲突码对齐与字段链根元素赋值"]
  S1120["S1120<br/>Copyable 独占位置沿多层字段链与透明括号追踪根槽"]
  S1121["S1121<br/>Copyable Elvis 两侧按读取与复制投影借用操作数"]
  S1122["S1122<br/>所有权影子随机差分扩展现代 V2 形状覆盖"]
  S1123["S1123<br/>lang-frontend-kernel 解构与字段重借/字段移交有界穷举验证"]
  S1124["S1124<br/>lang-frontend-kernel cleanup 返回汇总与 trace 实例守恒可靠性验证"]
  S1125["S1125<br/>lang-frontend-kernel 确定性 CFG 差分与运行时标志机模拟验证"]
  S1126["S1126<br/>PureMoveOnly 立即释放与 return_flags 投影不变量验证"]
  S1127["S1127<br/>receiver 与 return_origin 全组合有界穷举规格验证"]
  S1128["S1128<br/>v2 graph::validate 结构校验、不支持边界与拓扑序契约验证"]
  S1129["S1129<br/>v2 linear_diagnostics、prior_move 与 loop_order 契约验证"]
  S1130["S1130<br/>v2 uniform_returns 与 conditional_returns 契约验证"]
  S1131["S1131<br/>v2 cleanup::return_resources 来源并集与摘要一致性契约验证"]
  S1132["S1132<br/>v2 ownership::check_flow 借用与字段交互契约验证"]
  S1133["S1133<br/>v2 cleanup::verify 与 dag_flags/flow_flags/return_flags 契约验证"]
  S1134["S1134<br/>v2 field_reborrow 与 field_values 诊断及排列契约验证"]
  S1135["S1135<br/>inout 整数与同步回调独占捕获的复合赋值"]
  S1136["S1136<br/>同步 map 独占捕获与生成扩展到全部标量基元类型"]
  S1137["S1137<br/>闭合泛型 Copyable 枚举的直接浮点载荷判等"]
  S1138["S1138<br/>值类嵌套直接浮点 Copyable 枚举字段判等"]
  S1139["S1139<br/>Copyable 值类/枚举局部与直返参数 Elvis 及带符号浮点回退"]
  S1140["S1140<br/>嵌套标量 Elvis 链中的具名 Map 查询、安全调用与字段投影"]
  S1141["S1141<br/>可空 Char 与 Copyable 值类/枚举的 null/else when 窄化"]
  S1142["S1142<br/>Copyable 值类形参的安全成员访问（p?.field）"]
  S1143["S1143<br/>构造器实参 null 字面量的期望可空类型传播"]
  S1144["S1144<br/>浮点与可空浮点（Float?/Double?）多分支等值 when"]
  S1145["S1145<br/>inout 标量形参的整数与浮点复合赋值"]
  S1146["S1146<br/>顺序容器浮点元素与 inout Array&lt;T&gt; 复合赋值"]
  S1147["S1147<br/>普通类与值类字段的数值复合赋值"]
  S1148["S1148<br/>v2 return_origin::check_parameter 与 check_units/prove_units 契约验证"]
  S1149["S1149<br/>v2 cleanup::trace 的 replay/all_returns/verify 契约验证"]
  S1150["S1150<br/>v2 destructure::check 边界、copy 与混用绑定契约验证"]
  S1151["S1151<br/>v2 Op::ThreadCapture 可传输性与不可达跳过契约验证"]
  S1152["S1152<br/>v2 Copyable、PureMoveOnly 与 BindOwn 交互契约验证"]
  S1153["S1153<br/>v2 analyze/return_flags 与 check_flow/dag_flags/flow_flags 差分一致性"]
  S1154["S1154<br/>v2 ownership::check_flow_in_loop_order_with_round 静音集合、嵌套回边与条件链契约"]
  S1155["S1155<br/>v2 BorrowKind 与 receiver 两阶段借用契约"]
  S1156["S1156<br/>v2 return_origin::caller 多单元边界、参数置换恢复与作用域结束契约"]
  S1157["S1157<br/>同步可变捕获 map 支持 Unit 返回值与 List&lt;Unit&gt; 生成"]
  S1158["S1158<br/>Copyable Elvis 右侧准入非空受检标量转换调用"]
  S1159["S1159<br/>同步可变捕获回调支持可复制纯标量 value class 返回值与 fold 累加器"]
  S1160["S1160<br/>可空整数形参 Elvis 右侧准入带符号整数字面量回退"]
  S1161["S1161<br/>可空标量形参 Elvis 右侧准入非空受检标量转换回退"]
  S1162["S1162<br/>值类构造清理外层 expected_nullable 防止内层 null 实参污染"]
  S1163["S1163<br/>safe_member 准入并支持可空 Copyable value class 借用形参"]
  S1164["S1164<br/>v2 field_reborrow 多实参置换、diagnostics 恢复与结构守卫契约"]
  S1165["S1165<br/>v2 field_values 的 Copyable/部分移出/整值转移与 diagnostics 恢复契约"]
  S1166["S1166<br/>v2 cleanup::return_resources 合流、部分持有与多出口逆声明序契约"]
  S1167["S1167<br/>v2 scoped 显式寿命槽在分支与循环中的 StorageLive/StorageDead 契约"]
  S1168["S1168<br/>v2 cleanup::uniform_returns 与 conditional_returns 菱形合流契约"]
  S1169["S1169<br/>v2 Op::CallSharedFieldOwn 求值顺序与独占借用冲突契约"]
  S1170["S1170<br/>v2 ElementIndex::Known/Unknown 同次调用重叠与分离契约"]
  S1171["S1171<br/>v2 Op::Escape 与 Op::MoveCapture 诊断优先级及根能力契约"]
  S1172["S1172<br/>v2 Op::ReplaceFrom 与 Op::ReplaceFresh 自赋值、不可用与可变性契约"]
  S1173["S1173<br/>v2 200 组 scoped 显式寿命 DAG 的 dag_flags vs flow_flags 差分一致性"]
  S1174["S1174<br/>v2 1,000 组混合 CFG（循环 + scoped + BorrowKind + 多出口）压力与差分测试"]
  S1175["S1175<br/>已初始化可空标量局部 Elvis 扩展至全部整数与浮点负字面量回退"]
  S1176["S1176<br/>可空 Copyable value class 与 enum class 多分支等值 when"]
  S1177["S1177<br/>Result 接纳可空 Copyable value class? 与 enum class? 的 Ok 载荷"]
  S1178["S1178<br/>Copyable Elvis 右侧支持纯标量实参的 Result ? 错误传播回退"]
  S1179["S1179<br/>Result 非泛型 Copyable value class 错误载荷扩展至全部标量与 Unit 成功侧"]
  S1180["S1180<br/>Result 的 Err 非泛型 Copyable value class 载荷链式标量字段投影"]
  S1181["S1181<br/>Result 携带可空 Copyable value class / enum class 成功载荷的 ? 传播"]
  S1182["S1182<br/>Copyable enum class 直接 IntRange / LongRange 载荷的结构相等与 Equatable"]
  S1183["S1183<br/>Copyable enum class 的 Unit 载荷结构相等与 Equatable"]
  S1184["S1184<br/>Result 可空标量错误载荷的 ? 传播"]
  S1185["S1185<br/>值类内嵌 Copyable enum class 的 Unit 载荷相等与 Equatable"]
  S1186["S1186<br/>可空整数 when 主体的 in/!in Range 成员条件"]
  S1187["S1187<br/>Copyable enum class 的可空标量与浮点载荷结构相等与 Equatable"]
  S1188["S1188<br/>闭合泛型 Copyable enum class 的 Unit 与可空标量/浮点载荷 Equatable"]
  S1189["S1189<br/>可空整数 when 主体支持 in / !in 区间条件"]
  S1190["S1190<br/>String / String? when 支持插值字符串与借用形参候选"]
  S1191["S1191<br/>String / String? when 支持函数与方法调用候选"]
  S1192["S1192<br/>Copyable 可空形参 Elvis 支持通用表达式位置"]
  S1193["S1193<br/>表达式体 own 可空形参 Elvis 支持直接返回汇合"]
  S1194["S1194<br/>可空 Copyable enum class when 支持 case 等值与 is / !is"]
  S1195["S1195<br/>可空 String? / Int? 安全调用不存在内建成员时报 L0080"]
  S1196["S1196<br/>可空与非空整数安全一元内建操作（?.toLong() / ?.inv() / ?.toByteOrNull()）"]
  S1197["S1197<br/>非空与可空 Copyable value class 主体 when 结构等值匹配"]
  S1198["S1198<br/>v2 receiver::check 与 check_then_return 契约测试"]
  S1199["S1199<br/>v2 ownership::unique_prior_move 与 common_prior_move 契约测试"]
  S1200["S1200<br/>v2 destructure::check 字段重排析构顺序与 prior_handoff 契约测试"]
  S1201["S1201<br/>v2 field_reborrow::check_with_bindings 与 diagnostics 三实参契约测试"]
  S1202["S1202<br/>v2 field_values::check 与 diagnostics 序列状态转移契约测试"]
  S1203["S1203<br/>v2 graph::validate 边与结构守卫契约测试"]
  S1204["S1204<br/>v2 cleanup::trace 替换自赋值与混合调用处置契约测试"]
  S1205["S1205<br/>v2 ownership::check_flow_in_evaluation_order 替换求值次序契约测试"]
  S1206["S1206<br/>v2 return_origin::caller 求值顺序与 wrapper 作用域退出契约测试"]
  S1207["S1207<br/>v2 ownership::check_flow_in_evaluation_order 多替换与联合路径恢复契约测试"]
  S1208["S1208<br/>v2 return_origin 与 return_origin::caller 跨单元深化契约测试"]
  S1209["S1209<br/>非空字符串 when 复用共享 String 形参候选"]
  S1210["S1210<br/>非空字符串 when 支持纯字面量拼接候选"]
  S1211["S1211<br/>可空 String? when 在非空值比较分支内窄化借用"]
  S1212["S1212<br/>可空字符串 when 支持纯字面量拼接候选"]
  S1213["S1213<br/>同步可变捕获 map 支持可复制纯标量 value class 返回值与 List&lt;T&gt; 生成"]
  S1214["S1214<br/>Copyable enum class 值类载荷的可空标量与浮点字段相等与 Equatable"]
  S1215["S1215<br/>泛型 value class 嵌套 nominal 字段的 Equatable 准入与运行时布局"]
  S1216["S1216<br/>Result 可空 Unit 载荷的 ? 传播"]
  S1217["S1217<br/>Copyable 标量 Elvis 支持纯标量算术回退表达式"]
  S1218["S1218<br/>Copyable 标量 Elvis 支持顶层一元正负号与整数位运算回退"]
  S1219["S1219<br/>Boolean? Elvis 支持纯逻辑非、标量比较与逻辑与/或回退"]
  S1220["S1220<br/>Unit 直接与泛型 &lt;T : Equatable&gt; 等值比较降级"]
  S1221["S1221<br/>IntRange 与 LongRange 的 &lt;T : Equatable&gt; 与直接 == / != 降级"]
  S1222["S1222<br/>可空 Copyable value class 与 enum class 的直接 == / != 降级"]
  S1223["S1223<br/>可空 Copyable value class 与 enum class 满足泛型 &lt;T : Equatable&gt; 上界"]
  S1224["S1224<br/>将 IntRange? 与 LongRange? 纳入内联可空类型布局"]
  S1225["S1225<br/>IntRange? 与 LongRange? 的直接 ==/!= 与泛型 &lt;T : Equatable&gt; 上界"]
  S1226["S1226<br/>内建 toString() 安全调用（x?.toString()）"]
  S1227["S1227<br/>可空安全调用实参含嵌套 NullBranch 时的外层绑定对称析构"]
  S1228["S1228<br/>Elvis scalar_call_arguments 准入可空标量形参"]
  S1229["S1229<br/>字符串插值内准入自有可空调用 Elvis"]
  S1230["S1230<br/>if 条件与 when subject 准入自有可空调用 Elvis"]
  S1231["S1231<br/>自有可空调用 Elvis 准入已闭合 String 字面量借用实参"]
  S1233["S1233<br/>Copyable Elvis 右侧准入纯字段投影与含算术实参的值类/枚举构造回退"]
  S1234["S1234<br/>Copyable 标量二元 Elvis 回退准入受检转换、纯标量调用与字段投影"]
  S1235["S1235<br/>自有可空调用 Elvis 准入 var 初始化与表达式体等值比较"]
  S1236["S1236<br/>自有可空调用 Elvis 准入具名变量重赋值右值"]
  S1237["S1237<br/>自有可空调用 Elvis 准入表达式体 if 与无 subject when 分支"]
  S1238["S1238<br/>Copyable 标量 Elvis 右侧准入纯标量 if 表达式回退"]
  S1239["S1239<br/>Copyable 标量 Elvis 右侧准入纯标量 when 表达式回退"]
  S1240["S1240<br/>非标量 Copyable Elvis 右侧准入 if 与 when 构造回退"]
  S1241["S1241<br/>Copyable Elvis 左侧准入纯 if 与 when 可空表达式"]
  S1242["S1242<br/>Copyable Elvis 回退中的 if 条件与 when 主语准入字段投影及纯算术"]
  S1243["S1243<br/>Copyable 标量 Elvis 回退分支内准入嵌套纯标量 Elvis"]
  S1244["S1244<br/>Copyable 标量 Elvis 回退准入纯标量调用表达式实参"]
  S1245["S1245<br/>自有可空调用 Elvis 准入 String 拼接操作数位置"]
  S1246["S1246<br/>Copyable Elvis if/when 回退分支准入纯局部 val 块"]
  S1247["S1247<br/>布尔逻辑与比较 Elvis 回退准入 Copyable 字段投影"]
  S1248["S1248<br/>布尔比较 Elvis 回退准入嵌套受检标量 Elvis"]
  S1249["S1249<br/>链式 owned 可空调用临时值 Elvis 汇合"]
  S1262["S1262<br/>String when 非字面量 + 拼接候选准入"]
  S1263["S1263<br/>String when 局部 val 候选准入"]
  S1264["S1264<br/>String when 的 if/when 表达式候选准入"]
  S1265["S1265<br/>String when 的 Elvis 候选准入"]
  S1266["S1266<br/>String when 直接 diverging 候选准入"]
  S1267["S1267<br/>inout 接收者与前缀 String 借用实参配合后缀 ? 传播"]
  S1268["S1268<br/>Copyable 枚举载荷与内联值类字段支持可空 IntRange? / LongRange? 构造与相等性"]
  S1269["S1269<br/>Copyable 枚举载荷支持递归嵌套的非泛型值类构造与相等性"]
  S1270["S1270<br/>Copyable 枚举载荷支持封闭泛型值类构造与直接相等性"]
  S1271["S1271<br/>Copyable 枚举载荷与内联值类字段支持可空值类构造与直接相等性"]
  S1272["S1272<br/>Copyable 枚举载荷与内联值类字段的可空 Range 满足 Equatable 上界"]
  S1273["S1273<br/>Copyable 枚举载荷中的嵌套与可空非泛型值类满足 Equatable 上界"]
  S1274["S1274<br/>Copyable 枚举载荷中的封闭泛型值类满足 Equatable 上界"]
  S1275["S1275<br/>值类内嵌 Copyable 枚举的 Range 与可空 Range 载荷满足 Equatable 上界"]
  S1276["S1276<br/>闭合泛型 Copyable 枚举的 Range 与可空 Range 载荷满足 Equatable 上界"]
  S1277["S1277<br/>闭合泛型 Copyable 枚举支持 Copyable 值类与可空值类载荷及 Equatable 上界"]
  S1278["S1278<br/>含 String 字段的 MoveOnly value class 支持直接 ==/!="]
  S1279["S1279<br/>含 String 载荷的 MoveOnly enum class 支持直接 ==/!="]
  S1281["S1281<br/>L20 Elvis if/when 回退准入带符号字面量"]
  S1282["S1282<br/>L20 嵌套 Elvis 准入纯标量表达式操作数"]
  S1283["S1283<br/>N08 inout 可变接收者方法前序借用临时 String 后的 Result 传播"]
  S1284["S1284<br/>N08 具名 EnumCase（含 Result）String 字段直接插值"]
  S1285["S1285<br/>L20 嵌套 Elvis 准入内层发散右侧"]
  S1286["S1286<br/>L1 值类 String 字段直接插值与泛型 Display 特化"]
  S1287["S1287<br/>L1 闭合 MoveOnly 泛型值类 String Map 键"]
  S1288["S1288<br/>L1 闭合泛型枚举 String Map 键"]
  S1289["S1289<br/>L20 MutableMap.remove Elvis 汇合与插值"]
  S1290["S1290<br/>L1 闭合泛型枚举非泛型值类载荷 Map 键"]
  S1291["S1291<br/>L20 链式 MutableMap.remove 嵌套 Elvis 汇合"]
  S1292["S1292<br/>inout MutableMap.put 与 remove ?: ... Elvis 汇合"]
  S1293["S1293<br/>inout MutableMap 只读操作与下标写入"]
  S1294["S1294<br/>闭合泛型根枚举直含 IntRange/LongRange 载荷 Map 键"]
  S1295["S1295<br/>inout MutableList&lt;T&gt; 变更方法支持（clear/removeAt/removeFirst/removeLast/insertAt）"]
  S1296["S1296<br/>可变字段接收者的 MutableList&lt;T&gt; 变更方法支持"]
  S1297["S1297<br/>可变字段接收者的 MutableList&lt;T&gt;.add 支持"]
  S1298["S1298<br/>inout MutableList&lt;T&gt; 元素赋值与复合赋值支持"]
  S1299["S1299<br/>可变字段接收者的容器元素赋值与复合赋值支持"]
  S1300["S1300<br/>MoveOnly value class / enum class 的可空 String? 字段与载荷支持直接 ==/!="]
  S1301["S1301<br/>MoveOnly value class 的可空与嵌套可空 value class? 字段支持直接 ==/!="]
  S1302["S1302<br/>顶层可空 MoveOnly value class? 直接 ==/!= 支持"]
  S1303["S1303<br/>泛型 T: Equatable 函数体支持 MoveOnly value class / enum class 的 ==/!="]
  S1304["S1304<br/>含 String? 或可空 MoveOnly 值类字段的 MoveOnly 类型满足 Equatable 上界"]
  S1305["S1305<br/>顶层可空 MoveOnly 值类满足 Equatable 上界"]
  S1306["S1306<br/>含浮点字段的 MoveOnly value class 满足 Equatable 上界"]
  S1307["S1307<br/>封闭泛型 MoveOnly value class 满足 Equatable 上界"]
  S1308["S1308<br/>可空 MoveOnly enum class? 构造、判空、!! 解包与值类字段存储"]
  S1309["S1309<br/>可空 MoveOnly 枚举两分支 when 支持"]
  S1318["S1318<br/>Copyable Elvis 右侧的纯标量调用、if 与名义/String 判等，以及 String?.clone()"]
  S1319["S1319<br/>? 传播任意闭合自有载荷"]
  S1320["S1320<br/>名义值的 T? == T 混合判等"]
  S1321["S1321<br/>Unit 元素的追加、插入与替换"]
  S1322["S1322<br/>可空内联载荷的借用收窄与合流边界修复"]
  S1323["S1323<br/>发散 Elvis 之后与闭包捕获中的判空证明"]
  S1324["S1324<br/>MoveOnly 判等操作数的借用与提前退出"]
  S1325["S1325<br/>循环前已不再使用的值只析构一次"]
  S1326["S1326<br/>非空 String 与整数区间的内建只读成员"]
  S1327["S1327<br/>随机生成覆盖循环携带的外层所有者与只靠 return 退出的循环"]
  S1328["S1328<br/>顺序容器变异成员的不 abort 版本"]
  S1329["S1329<br/>Array 与 MutableList 的原地排序"]
  S1330["S1330<br/>E5 第二轮编译器分层复审"]
  S1331["S1331<br/>if 后的 else -&gt; 归外层 when"]
  S1332["S1332<br/>扩展查找按 receiver 筛选"]
  S1333["S1333<br/>MoveOnly 元素用于只读运算"]
  S1334["S1334<br/>窄化后的可空值捕获与按值消费"]
  S1350["S1350<br/>通用 lowering 的随机组合程序与独立输出核验"]
  S1351["S1351<br/>已收窄枚举载荷 Map 的 .size 借用与键查询的明确拒绝"]
  S1360["S1360<br/>同步回调内的同步回调借用外层绑定与共享捕获"]
  S1361["S1361<br/>普通闭包以共享借用捕获当前接收者"]
  S1362["S1362<br/>带主体的 when 选择函数引用"]
  S1363["S1363<br/>运行时选出的函数引用直接作 Borrow 回调实参"]
  S1364["S1364<br/>自有局部判空后的读取"]
  S1365["S1365<br/>判空后整体移走"]
  S1366["S1366<br/>调用结果字段直接读取"]
  S1367["S1367<br/>判空后遍历容器"]
  S1368["S1368<br/>判空后原地改写容器"]
  S1369["S1369<br/>Elvis 只读回退与可空借用实参"]
  S1370["S1370<br/>值类与混合字段链里的标量字段直接读取"]
  S1371["S1371<br/>字段链里的 String 借给插值与同步调用"]
  S1372["S1372<br/>可空回退里的分支内调用与 Unit? 回退"]
  S1373["S1373<br/>owner.field?.clone() 就地借用可空 String 字段"]
  S1374["S1374<br/>窄化 Result 载荷里的值类字段直接读取"]
  S1375["S1375<br/>调用结果、枚举载荷与容器元素的日常字段读取"]
  S1376["S1376<br/>可空 when 的非空分支等同判空后的 if 分支"]
  S1377["S1377<br/>判空后原地改写对象"]
  S1378["S1378<br/>闭包读取外层已判空的绑定"]
  S1379["S1379<br/>选出的临时值直接作读取来源"]
  S1380["S1380<br/>容器元素字段的日常读写"]
  S1381["S1381<br/>只读 borrow var 游标"]
  S1382["S1382<br/>Result 传播 Box 与 Rc，并就地读取别处持有的 Box"]
  S1383["S1383<br/>Result 的函数值载荷"]
  S1384["S1384<br/>具名可空值配合离开的 Elvis 右侧"]
  S1385["S1385<br/>泛型函数内的 Result 传播与构造推断"]
  S1386["S1386<br/>具名资源与多段 Elvis 产生值"]
  S1387["S1387<br/>判空后把字段作 &amp; 实参"]
  S1388["S1388<br/>Map 键按 Guide 03 的 Hashable 准入"]
  S1389["S1389<br/>when 分支条件中的 Map 键与 Range 值"]
  S1390["S1390<br/>枚举判等覆盖嵌套布局与收窄后的操作数"]
  S1391["S1391<br/>返回的闭包按资源类型活到作用域末尾"]
  S1392["S1392<br/>class 字段里的容器作接收者"]
  S1393["S1393<br/>字段与载荷作判空操作数和 when 主体"]
  S1394["S1394<br/>判空后的可空值类按非空值类使用"]
  S1395["S1395<br/>循环绑定与解构绑定按稳定 place 收窄"]
  S1396["S1396<br/>Unit 作值"]
  S1397["S1397<br/>顺序容器与 Box 判等"]
  S1398["S1398<br/>firstOrNull 与 lastOrNull"]
  S1399["S1399<br/>Elvis 左侧直接接调用与元素"]
  S1400["S1400<br/>可空 IntRange? 与 LongRange? 局部与形参 Elvis 支持"]
  S1401["S1401<br/>MoveOnly enum class 的 owned Elvis 汇合"]
  S1402["S1402<br/>可空 IntRange? / LongRange? Elvis 右侧支持区间字面量回退"]
  S1403["S1403<br/>非资源顺序容器与 Map 的可空 owned Elvis 汇合"]
  S1404["S1404<br/>可空与非空 Char 的安全成员访问 ?.code"]
  S1405["S1405<br/>顺序容器与 Map 的安全成员访问 ?.size"]
  S1406["S1406<br/>顺序容器与 Map 的可空 Borrow 形参安全成员访问 ?.size"]
  S1407["S1407<br/>可空与非空 String 的 ?.length、?.isEmpty() 与 IntRange/LongRange 的 ?.size"]
  S1409["S1409<br/>M1 第四窗口与 K02 收益复核"]
  S1410["S1410<br/>K02 直线样本与范围反例清单"]
  S1411["S1411<br/>K03 连续独占调用的结束身份"]
  S1412["S1412<br/>K04 分支重初始化与逐路径清理"]
  S1413["S1413<br/>源码包身份与独立锁定合同"]
  S1414["S1414<br/>独立项目工具复用同套编译器"]
  S1415["S1415<br/>双工具候选归档离线校验"]
  S1417["S1417<br/>K02 直线操作独立等价验证"]
  S1418["S1418<br/>按构建根解析依赖和原子更新锁文件"]
  S1419["S1419<br/>固定 Git 快照和可复用源码缓存"]
  S1420["S1420<br/>源码包索引和发布身份离线核验"]
  S1421["S1421<br/>K02 拒绝单元的清理义务与发布边界"]
  S1422["S1422<br/>按锁准备 Git 源码与只读项目图"]
  S1423["S1423<br/>私有 Registry 按锁获取与缓存复核"]
  S1424["S1424<br/>冻结 V1 复写缺口分阶段修复"]
  S1430["S1430<br/>复合赋值作 lambda 的尾 expression"]
  S1431["S1431<br/>标准流字节写入与字符空白判定"]
  S1432["S1432<br/>普通文件定位写与文件、目录同步"]
  S1433["S1433<br/>K02 生产接管评审"]
  S1434["S1434<br/>按锁交付源码与严格离线复现"]
  S1435["S1435<br/>双工具 Preview 发行与版本切换"]
  S1436["S1436<br/>私有源发布准备与归属协议验证"]
  S1437["S1437<br/>Ledger 报表与 wc 分词"]
  S1438["S1438<br/>K02 拒绝单元整体回退离线验证"]
  S1439["S1439<br/>K02 双入口诊断与撤回基线"]
  S1440["S1440<br/>K02 维护成本与逐笔归因复核"]
  S1441["S1441<br/>K04 分支替换与原生析构顺序"]
  S1442["S1442<br/>K03 连续独占调用原生对照"]
  S1443["S1443<br/>K02 多文件同名来源与整单元边界"]
  S1444["S1444<br/>真实程序的原始字节输出"]
  S1445["S1445<br/>K02 同型资源整值操作的有界验证"]
  S1459["S1459<br/>V1 二进制管道与静态服务多连接回放"]
  S1463["S1463<br/>V1 搜索、CSV 原始字节与分录日估值回放"]
  S1473["S1473<br/>V1 字节匹配、原始记录和存储回放"]
  S1478["S1478<br/>V1 流水排序、批次合计与 CSV 二进制字段"]
  S1490["S1490<br/>V1 PNG 行滤波、定时起点与二进制标准输出回放"]
  S1494["S1494<br/>V1 Ledger 终值、估值精度与预测截止"]
  S1495["S1495<br/>V1 Ledger 期间汇总与 GoAWK 正则诊断"]
  S1496["S1496<br/>V1 终端交互、矩阵取值、解压与 Ledger 估值回放"]
  S1497["S1497<br/>V1 单位换算、正则属性与矩阵分块"]
  S1498["S1498<br/>V1 原书搜索与线程池复写"]
  S1499["S1499<br/>V1 Ledger 持仓损益与历史计价"]
  S1500["S1500<br/>V1 LevelDB 批次日志写入与恢复"]
  S1501["S1501<br/>V1 clox 会话恢复与求值栈"]
  S1502["S1502<br/>V1 xsv 连接与索引回读"]
  S1503["S1503<br/>V1 Ledger 多批次重估与显示精度"]
  S1504["S1504<br/>V1 Ledger 历史估值与 jq 文件参数"]
  S1520["S1520<br/>for 遍历字段、容器元素与 inout 形参"]
  S1521["S1521<br/>借用结果直接用在只读位置"]
  S1522["S1522<br/>排除一个 case 后读取另一个 case 的载荷"]
  S1523["S1523<br/>前端接受的写法不再以内部错误结束"]
  S1524["S1524<br/>枚举、值类与普通 class 经容器递归"]
  S1525["S1525<br/>普通 class 的可空堆字段与可空借用实参"]
  S1526["S1526<br/>V1 报表、字符和文件请求的增量对照"]
  S1527["S1527<br/>V1 输入消费、字节直出与零价重估回放"]
  S1528["S1528<br/>V1 标准输入程序对照与矩阵目标代码成本"]
  S1529["S1529<br/>V1 累计分组与命令行文件输入"]
  S1530["S1530<br/>V1 Ledger 固定报表清单与精度边界"]
  S1531["S1531<br/>V1 jq 数字比较与 GoAWK 重定向"]
  S1532["S1532<br/>V1 cronexpr 调度与 bbolt 只读参数"]
  S1533["S1533<br/>V1 map-reduce 并发管道事件"]
  S1534["S1534<br/>V1 Ledger 表达式复写"]
  S1535["S1535<br/>V1 clox 函数调用与录制输入"]
  S1536["S1536<br/>V1 Ledger 函数与调用作用域"]
  S1537["S1537<br/>V1 Ledger 表达式错误定位与调用上下文"]
  S1538["S1538<br/>V1 clox 异常后的开放捕获"]
  S1539["S1539<br/>V1 jq 集合排序与 GoAWK 输出路径"]
  S1540["S1540<br/>V1 程序清单、命令行与静态 HTTP"]
  S1541["S1541<br/>V1 终端搜索、编辑和计时器回放"]
  S1542["S1542<br/>V1 Ledger 会话名称与金额诊断"]
  S1543["S1543<br/>V1 minigrep 路径和 jq 程序名"]
  S1544["S1544<br/>V1 clox 交互标量与同键行选择"]
  S1545["S1545<br/>V1 命令行文件错误与标准输入"]
  S1546["S1546<br/>V1 CSV 切片与统计、拓扑排序合并输出"]
  S1547["S1547<br/>V1 LevelDB 离线目录快照"]
  S1548["S1548<br/>V1 PNG 交错写回与 pigz 列表"]
  S1549["S1549<br/>V1 Ledger 批次来源与显示顺序"]
  S1550["S1550<br/>V1 Ledger 交易级批次配对"]
  S1560["S1560<br/>一个程序里 V? 只有一种布局"]
  S1561["S1561<br/>自有 V? 的判空、移交与读取"]
  S1562["S1562<br/>闭包与函数值的交付"]
  S1563["S1563<br/>字段、元素与临时对象作操作数和循环来源"]
  S1564["S1564<br/>汇合后的不返回调用与枚举载荷的借用"]
  S1565["S1565<br/>泛型体内的 T 不从借用中取出"]
  S1566["S1566<br/>借用别名、载荷借用与 when 候选名称"]
  S1567["S1567<br/>闭包的转交、捕获与结果字段"]
  S1568["S1568<br/>剩余来源与写入位置"]
  S1569["S1569<br/>遍历写入、嵌套闭包与候选借用的相邻缺口"]
  S1570["S1570<br/>绑定到局部的可写闭包"]
  S1571["S1571<br/>元素来源、回调形参、可空候选与元素实参的剩余写法"]
  S1572["S1572<br/>元素作接收者、收窄后的读取与可空候选"]
  S1573["S1573<br/>循环内的可写闭包、判空后的 inout 改写与 MoveOnly 枚举候选"]
  S1574["S1574<br/>元素之内的容器与对象"]
  S1575["S1575<br/>值类字段、元素交换与可空主体"]
  S1576["S1576<br/>只在部分路径移走的资源条件析构"]
  S1590["S1590<br/>koven.math 的任意精度数值"]
  S1591["S1591<br/>标准源按需加载"]
  S1592["S1592<br/>收窄 case 载荷作 Elvis 左侧与 borrow val 来源"]
  S1593["S1593<br/>文件输出流 FileSink"]
  S1594["S1594<br/>文件读取流 FileSource 与宿主信息"]
  S1595["S1595<br/>IO-S3 文件元数据与目录创建"]
  S1597["S1597<br/>IO-S4A 稳定错误原因与可等待的标准输入"]
  S1598["S1598<br/>IO-S4B 文件路径操作、同一句柄读写与 #1052 File 部分的审查修复"]
  S1600["S1600<br/>进程调用名与当前工作目录（SYS-02）"]
  S1601["S1601<br/>子进程、终端尺寸与原始模式的合同补录与修正（SYS-PROC、SYS-TERM）"]
end
subgraph Gactive["现行 active"]
  S0341["S0341<br/>D10 统一 compilation-unit 检查与代码生成管线"]
  S1043["S1043<br/>单个 Int 快照闭包的同步一跳移交与可观察原生验收"]
  S1335["S1335<br/>E5 第三轮复审：上轮未查范围"]
  S1336["S1336<br/>View 的 Copyable 元素下标与 List 一致"]
  S1337["S1337<br/>并发 println 与多线程 abort 的输出"]
  S1338["S1338<br/>同包不同文件的同名 private 与泛型 enum 值形式 case"]
  S1339["S1339<br/>有符号整数 MIN_VALUE.checkedRem(-1) 与 % 溢出语义对齐"]
  S1340["S1340<br/>无主体 when 条件分支与续流智能窄化"]
  S1341["S1341<br/>非 Equatable 枚举在 when 中允许单元 case 值条件"]
  S1408["S1408<br/>C1 可空资源局部条件消费至词法清理"]
  S1446["S1446<br/>CF-01 外层普通 guard 的互补资源退出"]
  S1447["S1447<br/>LP-01 两个不变外层 owner 与 fresh carrier 的裸 Return"]
  S1448["S1448<br/>CB-01/CB-02 预绑定选择回调的重复 Map 同步调用"]
  S1449["S1449<br/>LP-01 两个不变外层 owner 与 fresh carrier 的裸 Break"]
  S1450["S1450<br/>LP-01 两个不变外层 owner 的 common-tail Borrow 与 guarded Continue"]
  S1451["S1451<br/>Held 循环内两个独立 Shared print 的反序短借用"]
  S1452["S1452<br/>K02 整根转移与实例归属"]
  S1453["S1453<br/>K02 整根转移后的拒绝与回退"]
  S1454["S1454<br/>K02 只读对照核验历史移动标签角色"]
  S1455["S1455<br/>K03 连续独占调用与倒序具名实参"]
  S1456["S1456<br/>K02 分开报告清理核对和未发布清理"]
  S1457["S1457<br/>K04 when 路径的投影与原生析构"]
  S1458["S1458<br/>K02 双入口和随机差分核对清理证据"]
  S1460["S1460<br/>K02 跨文件声明变更与覆盖撤回"]
  S1461["S1461<br/>K02 发散调用的词法清理边界"]
  S1462["S1462<br/>K02 发散前的纯内存值释放"]
  S1464["S1464<br/>K02 逐文件核对缺报和未比较状态"]
  S1465["S1465<br/>K02 单文件排除与完整项目装配"]
  S1466["S1466<br/>K02 同进程核对影子报告的覆盖范围"]
  S1467["S1467<br/>K02 原拒绝单元诊断复核与整体回退"]
  S1468["S1468<br/>K02 跨文件项目与构建入口回退"]
  S1469["S1469<br/>K02 工时评审窗口的历史连续性"]
  S1470["S1470<br/>K03 第二次调用的同根冲突归属"]
  S1471["S1471<br/>K04 选择分支的静态清理归属"]
  S1472["S1472<br/>K02 单块清理的槽位与符号完整性"]
  S1474["S1474<br/>K02 单块清理与同轮声明归属"]
  S1475["S1475<br/>K02 直线整值移出诊断的实参与形参归属"]
  S1476["S1476<br/>K02 独立回放凭据与原函数绑定"]
  S1477["S1477<br/>K02 生成样本逐次移出与正式诊断核销"]
  S1479["S1479<br/>K02 接管评审的收益与独立回放联合核对"]
  S1480["S1480<br/>K02 离线独立构造整单元移出诊断"]
  S1481["S1481<br/>K02 双文件具名交付的离线诊断与双入口核对"]
  S1482["S1482<br/>K02 直线整根转移与失败写入诊断候选"]
  S1483["S1483<br/>K02 局部声明失败后的多诊断恢复"]
  S1484["S1484<br/>K02 同槽纯移动值的释放计数"]
  S1485["S1485<br/>K02 多错求值顺序与来源角色"]
  S1486["S1486<br/>K02 随机差分的目标函数覆盖"]
  S1487["S1487<br/>K02 只读对照的产物来源核验"]
  S1488["S1488<br/>K02 同签名调用的声明与实参归属"]
  S1491["S1491<br/>只读游标的有界直接借用调用换绑"]
  S1492["S1492<br/>CB-01/CB-02 预绑定 Map 回调的有界 Refine 消费"]
  S1493["S1493<br/>BR-X02 同根普通词法派生借用后接只读游标"]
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
S0001 --> S0002
S0001 --> S0004
S0001 --> S0005
S0002 --> S0003
S0002 --> S0004
S0002 --> S0005
S0002 --> S0006
S0002 --> S0055
S0002 --> S0141
S0002 --> S0164
S0002 --> S0165
S0002 --> S0166
S0002 --> S0167
S0002 --> S0168
S0002 --> S0169
S0002 --> S0170
S0002 --> S0171
S0002 --> S0172
S0003 --> S0005
S0003 --> S0006
S0003 --> S0055
S0003 --> S0060
S0003 --> S0076
S0003 --> S0096
S0003 --> S0108
S0003 --> S0139
S0003 --> S0140
S0003 --> S0142
S0003 --> S0143
S0004 --> S0005
S0004 --> S0007
S0005 --> S0006
S0005 --> S0115
S0006 --> S0007
S0006 --> S0057
S0006 --> S0066
S0006 --> S0068
S0006 --> S0070
S0006 --> S0071
S0006 --> S0073
S0006 --> S0074
S0006 --> S0075
S0006 --> S0077
S0006 --> S0079
S0006 --> S0080
S0006 --> S0081
S0006 --> S0082
S0006 --> S0083
S0006 --> S0084
S0006 --> S0085
S0006 --> S0086
S0006 --> S0087
S0006 --> S0088
S0006 --> S0089
S0006 --> S0090
S0006 --> S0091
S0006 --> S0092
S0006 --> S0093
S0006 --> S0094
S0006 --> S0095
S0006 --> S0097
S0006 --> S0098
S0006 --> S0099
S0006 --> S0100
S0006 --> S0101
S0006 --> S0102
S0006 --> S0103
S0006 --> S0104
S0006 --> S0105
S0006 --> S0106
S0006 --> S0107
S0006 --> S0108
S0006 --> S0109
S0006 --> S0110
S0006 --> S0111
S0006 --> S0112
S0006 --> S0113
S0006 --> S0114
S0006 --> S0116
S0006 --> S0117
S0006 --> S0118
S0006 --> S0119
S0006 --> S0120
S0006 --> S0121
S0006 --> S0122
S0006 --> S0123
S0006 --> S0124
S0006 --> S0125
S0006 --> S0126
S0006 --> S0127
S0006 --> S0128
S0006 --> S0129
S0006 --> S0135
S0006 --> S0136
S0006 --> S0137
S0006 --> S0138
S0006 --> S0139
S0006 --> S0140
S0006 --> S0141
S0006 --> S0142
S0006 --> S0143
S0006 --> S0144
S0006 --> S0145
S0006 --> S0146
S0006 --> S0147
S0006 --> S0148
S0006 --> S0149
S0006 --> S0150
S0006 --> S0151
S0006 --> S0154
S0006 --> S0155
S0006 --> S0156
S0006 --> S0157
S0006 --> S0158
S0006 --> S0159
S0006 --> S0160
S0006 --> S0161
S0006 --> S0162
S0006 --> S0163
S0006 --> S0164
S0006 --> S0165
S0006 --> S0166
S0006 --> S0167
S0006 --> S0168
S0006 --> S0169
S0006 --> S0170
S0006 --> S0171
S0006 --> S0172
S0007 --> S0008
S0007 --> S0066
S0007 --> S0069
S0007 --> S0072
S0007 --> S0085
S0007 --> S0104
S0007 --> S0152
S0007 --> S0153
S0008 --> S0009
S0008 --> S0069
S0008 --> S0085
S0008 --> S0118
S0009 --> S0010
S0009 --> S0011
S0009 --> S0016
S0009 --> S0069
S0009 --> S0085
S0009 --> S0119
S0010 --> S0012
S0010 --> S0120
S0010 --> S0136
S0010 --> S0175
S0010 --> S0213
S0010 --> S0214
S0011 --> S0012
S0011 --> S0014
S0011 --> S0127
S0011 --> S0136
S0012 --> S0013
S0012 --> S0121
S0012 --> S0175
S0012 --> S0176
S0012 --> S0213
S0013 --> S0014
S0013 --> S0122
S0014 --> S0015
S0014 --> S0016
S0014 --> S0017
S0014 --> S0018
S0014 --> S0057
S0014 --> S0058
S0014 --> S0059
S0014 --> S0062
S0014 --> S0068
S0014 --> S0074
S0014 --> S0075
S0014 --> S0076
S0014 --> S0077
S0014 --> S0078
S0014 --> S0079
S0014 --> S0080
S0014 --> S0081
S0014 --> S0082
S0014 --> S0083
S0014 --> S0084
S0014 --> S0094
S0014 --> S0095
S0014 --> S0096
S0014 --> S0097
S0014 --> S0098
S0014 --> S0099
S0014 --> S0102
S0014 --> S0106
S0014 --> S0107
S0014 --> S0108
S0014 --> S0109
S0014 --> S0110
S0014 --> S0111
S0014 --> S0116
S0014 --> S0128
S0014 --> S0144
S0014 --> S0145
S0014 --> S0146
S0014 --> S0147
S0014 --> S0148
S0014 --> S0149
S0014 --> S0151
S0014 --> S0152
S0014 --> S0153
S0014 --> S0155
S0014 --> S0156
S0014 --> S0157
S0014 --> S0158
S0014 --> S0159
S0014 --> S0161
S0014 --> S0162
S0014 --> S0163
S0014 --> S0164
S0014 --> S0165
S0014 --> S0166
S0014 --> S0167
S0014 --> S0168
S0014 --> S0169
S0014 --> S0170
S0014 --> S0171
S0014 --> S0172
S0014 --> S0213
S0015 --> S0025
S0015 --> S0058
S0015 --> S0059
S0016 --> S0017
S0016 --> S0021
S0016 --> S0063
S0016 --> S0078
S0016 --> S0123
S0016 --> S0124
S0016 --> S0178
S0016 --> S0179
S0017 --> S0020
S0017 --> S0026
S0017 --> S0064
S0017 --> S0065
S0017 --> S0078
S0017 --> S0125
S0017 --> S0126
S0017 --> S0201
S0018 --> S0019
S0018 --> S0025
S0018 --> S0026
S0018 --> S0055
S0018 --> S0056
S0018 --> S0130
S0018 --> S0179
S0018 --> S0214
S0019 --> S0020
S0019 --> S0022
S0019 --> S0026
S0019 --> S0027
S0019 --> S0034
S0019 --> S0043
S0019 --> S0067
S0019 --> S0131
S0019 --> S0173
S0019 --> S0178
S0019 --> S0179
S0019 --> S0202
S0019 --> S0205
S0019 --> S0214
S0019 --> S0218
S0020 --> S0021
S0020 --> S0022
S0020 --> S0023
S0020 --> S0026
S0020 --> S0027
S0020 --> S0032
S0020 --> S0067
S0020 --> S0177
S0020 --> S0179
S0020 --> S0180
S0020 --> S0183
S0020 --> S0185
S0020 --> S0197
S0020 --> S0218
S0020 --> S0219
S0021 --> S0033
S0021 --> S0034
S0021 --> S0197
S0021 --> S0202
S0022 --> S0023
S0022 --> S0027
S0022 --> S0028
S0022 --> S0067
S0022 --> S0134
S0022 --> S0177
S0022 --> S0179
S0022 --> S0183
S0022 --> S0205
S0023 --> S0030
S0023 --> S0036
S0023 --> S0133
S0023 --> S0179
S0025 --> S0052
S0025 --> S0187
S0025 --> S0197
S0025 --> S0210
S0025 --> S0250
S0026 --> S0208
S0026 --> S0209
S0026 --> S0210
S0027 --> S0028
S0028 --> S0044
S0028 --> S0045
S0028 --> S0176
S0028 --> S0203
S0028 --> S0206
S0028 --> S0208
S0029 --> S0030
S0029 --> S0032
S0029 --> S0033
S0029 --> S0034
S0029 --> S0035
S0029 --> S0043
S0029 --> S0181
S0029 --> S0188
S0029 --> S0195
S0029 --> S0198
S0029 --> S0203
S0029 --> S0206
S0029 --> S0208
S0029 --> S0211
S0029 --> S0215
S0029 --> S0216
S0029 --> S0217
S0030 --> S0036
S0030 --> S0198
S0030 --> S0211
S0032 --> S0038
S0032 --> S0177
S0032 --> S0181
S0032 --> S0198
S0032 --> S0211
S0032 --> S0214
S0032 --> S0215
S0032 --> S0217
S0033 --> S0034
S0033 --> S0035
S0033 --> S0039
S0033 --> S0040
S0033 --> S0042
S0033 --> S0186
S0034 --> S0035
S0034 --> S0038
S0034 --> S0039
S0034 --> S0040
S0034 --> S0042
S0034 --> S0182
S0034 --> S0185
S0034 --> S0191
S0034 --> S0195
S0034 --> S0199
S0034 --> S0204
S0034 --> S0207
S0034 --> S0209
S0034 --> S0212
S0034 --> S0228
S0035 --> S0036
S0035 --> S0038
S0035 --> S0039
S0035 --> S0044
S0035 --> S0045
S0035 --> S0184
S0035 --> S0186
S0035 --> S0191
S0035 --> S0195
S0035 --> S0199
S0035 --> S0220
S0035 --> S0225
S0035 --> S0248
S0036 --> S0182
S0036 --> S0186
S0036 --> S0199
S0036 --> S0212
S0036 --> S0248
S0038 --> S0039
S0038 --> S0186
S0038 --> S0191
S0038 --> S0199
S0039 --> S0040
S0039 --> S0042
S0039 --> S0043
S0039 --> S0184
S0039 --> S0189
S0039 --> S0190
S0039 --> S0191
S0039 --> S0199
S0039 --> S0207
S0039 --> S0209
S0039 --> S0228
S0040 --> S0228
S0042 --> S0043
S0042 --> S0044
S0042 --> S0045
S0042 --> S0185
S0042 --> S0189
S0042 --> S0190
S0042 --> S0192
S0043 --> S0189
S0043 --> S0190
S0043 --> S0192
S0045 --> S0195
S0045 --> S0196
S0052 --> S0054
S0052 --> S0352
S0055 --> S0056
S0055 --> S0060
S0055 --> S0187
S0056 --> S0187
S0058 --> S0071
S0058 --> S0116
S0059 --> S0070
S0060 --> S0054
S0062 --> S0015
S0062 --> S0065
S0062 --> S0078
S0062 --> S0115
S0062 --> S0172
S0063 --> S0017
S0063 --> S0065
S0063 --> S0124
S0064 --> S0020
S0064 --> S0065
S0064 --> S0126
S0064 --> S0201
S0065 --> S0137
S0065 --> S0138
S0065 --> S0139
S0065 --> S0140
S0065 --> S0141
S0065 --> S0142
S0065 --> S0143
S0066 --> S0019
S0067 --> S0023
S0067 --> S0027
S0067 --> S0043
S0067 --> S0056
S0067 --> S0131
S0067 --> S0132
S0067 --> S0173
S0067 --> S0174
S0067 --> S0176
S0067 --> S0177
S0067 --> S0180
S0067 --> S0183
S0067 --> S0205
S0067 --> S0214
S0068 --> S0069
S0068 --> S0073
S0068 --> S0079
S0068 --> S0093
S0068 --> S0102
S0068 --> S0144
S0068 --> S0145
S0068 --> S0146
S0068 --> S0147
S0068 --> S0148
S0068 --> S0149
S0069 --> S0072
S0069 --> S0074
S0069 --> S0075
S0069 --> S0076
S0069 --> S0080
S0069 --> S0085
S0069 --> S0086
S0069 --> S0087
S0069 --> S0088
S0069 --> S0089
S0069 --> S0090
S0069 --> S0091
S0069 --> S0092
S0069 --> S0093
S0069 --> S0105
S0070 --> S0116
S0072 --> S0104
S0073 --> S0074
S0073 --> S0077
S0073 --> S0082
S0073 --> S0084
S0073 --> S0094
S0073 --> S0103
S0073 --> S0129
S0073 --> S0150
S0073 --> S0160
S0073 --> S0166
S0073 --> S0167
S0073 --> S0168
S0073 --> S0169
S0074 --> S0075
S0074 --> S0079
S0074 --> S0081
S0074 --> S0094
S0074 --> S0106
S0075 --> S0076
S0075 --> S0080
S0075 --> S0081
S0075 --> S0095
S0075 --> S0107
S0075 --> S0155
S0075 --> S0159
S0075 --> S0163
S0076 --> S0077
S0076 --> S0096
S0076 --> S0108
S0077 --> S0078
S0077 --> S0083
S0077 --> S0091
S0077 --> S0097
S0077 --> S0101
S0077 --> S0109
S0077 --> S0113
S0078 --> S0079
S0078 --> S0092
S0078 --> S0098
S0078 --> S0100
S0078 --> S0110
S0078 --> S0112
S0078 --> S0164
S0078 --> S0165
S0078 --> S0172
S0079 --> S0080
S0079 --> S0085
S0079 --> S0099
S0079 --> S0111
S0079 --> S0144
S0079 --> S0145
S0080 --> S0081
S0080 --> S0082
S0080 --> S0084
S0080 --> S0086
S0081 --> S0082
S0081 --> S0083
S0081 --> S0088
S0081 --> S0148
S0081 --> S0157
S0082 --> S0083
S0082 --> S0084
S0082 --> S0087
S0082 --> S0146
S0082 --> S0149
S0083 --> S0084
S0083 --> S0089
S0083 --> S0157
S0084 --> S0090
S0084 --> S0147
S0085 --> S0086
S0085 --> S0087
S0085 --> S0088
S0085 --> S0089
S0085 --> S0090
S0085 --> S0091
S0085 --> S0092
S0085 --> S0093
S0085 --> S0114
S0085 --> S0144
S0085 --> S0145
S0086 --> S0087
S0087 --> S0146
S0087 --> S0149
S0088 --> S0148
S0088 --> S0157
S0089 --> S0149
S0090 --> S0147
S0091 --> S0101
S0091 --> S0113
S0092 --> S0100
S0092 --> S0112
S0093 --> S0094
S0093 --> S0095
S0093 --> S0096
S0093 --> S0097
S0093 --> S0098
S0093 --> S0099
S0093 --> S0100
S0093 --> S0101
S0093 --> S0102
S0093 --> S0103
S0093 --> S0104
S0093 --> S0105
S0093 --> S0114
S0093 --> S0117
S0093 --> S0118
S0093 --> S0119
S0093 --> S0120
S0093 --> S0121
S0093 --> S0122
S0093 --> S0123
S0093 --> S0124
S0093 --> S0125
S0093 --> S0126
S0093 --> S0127
S0093 --> S0128
S0093 --> S0129
S0093 --> S0130
S0093 --> S0135
S0093 --> S0168
S0093 --> S0169
S0093 --> S0170
S0093 --> S0171
S0093 --> S0172
S0094 --> S0095
S0094 --> S0106
S0095 --> S0107
S0095 --> S0155
S0095 --> S0156
S0095 --> S0159
S0095 --> S0161
S0095 --> S0162
S0095 --> S0163
S0095 --> S0166
S0095 --> S0167
S0096 --> S0108
S0097 --> S0109
S0098 --> S0110
S0098 --> S0164
S0098 --> S0165
S0099 --> S0111
S0099 --> S0144
S0099 --> S0145
S0099 --> S0146
S0099 --> S0147
S0099 --> S0148
S0099 --> S0149
S0100 --> S0110
S0100 --> S0112
S0100 --> S0164
S0100 --> S0165
S0101 --> S0113
S0103 --> S0105
S0103 --> S0106
S0103 --> S0107
S0103 --> S0108
S0103 --> S0109
S0103 --> S0110
S0103 --> S0111
S0103 --> S0112
S0103 --> S0113
S0103 --> S0114
S0103 --> S0115
S0103 --> S0116
S0103 --> S0117
S0103 --> S0118
S0103 --> S0119
S0103 --> S0120
S0103 --> S0121
S0103 --> S0122
S0103 --> S0123
S0103 --> S0124
S0103 --> S0125
S0103 --> S0126
S0103 --> S0127
S0103 --> S0128
S0103 --> S0129
S0103 --> S0150
S0103 --> S0160
S0103 --> S0166
S0103 --> S0167
S0103 --> S0168
S0103 --> S0169
S0103 --> S0170
S0103 --> S0171
S0103 --> S0172
S0106 --> S0129
S0110 --> S0164
S0110 --> S0165
S0111 --> S0114
S0111 --> S0144
S0111 --> S0145
S0111 --> S0146
S0111 --> S0147
S0111 --> S0148
S0111 --> S0149
S0111 --> S0157
S0112 --> S0164
S0112 --> S0165
S0114 --> S0144
S0114 --> S0145
S0114 --> S0146
S0114 --> S0147
S0114 --> S0148
S0114 --> S0149
S0114 --> S0157
S0115 --> S0117
S0115 --> S0118
S0115 --> S0119
S0115 --> S0120
S0115 --> S0121
S0115 --> S0122
S0115 --> S0123
S0115 --> S0124
S0115 --> S0125
S0115 --> S0126
S0115 --> S0127
S0115 --> S0128
S0115 --> S0129
S0115 --> S0130
S0117 --> S0136
S0117 --> S0151
S0117 --> S0152
S0127 --> S0136
S0128 --> S0129
S0128 --> S0130
S0128 --> S0151
S0128 --> S0170
S0128 --> S0171
S0128 --> S0172
S0129 --> S0130
S0129 --> S0135
S0129 --> S0136
S0129 --> S0140
S0129 --> S0141
S0129 --> S0142
S0129 --> S0143
S0129 --> S0150
S0129 --> S0154
S0129 --> S0158
S0129 --> S0160
S0129 --> S0168
S0129 --> S0169
S0130 --> S0131
S0130 --> S0132
S0130 --> S0133
S0130 --> S0134
S0130 --> S0135
S0131 --> S0132
S0135 --> S0136
S0135 --> S0137
S0135 --> S0138
S0135 --> S0139
S0135 --> S0140
S0135 --> S0141
S0135 --> S0142
S0135 --> S0143
S0135 --> S0151
S0135 --> S0152
S0135 --> S0155
S0136 --> S0137
S0136 --> S0153
S0140 --> S0156
S0140 --> S0158
S0140 --> S0161
S0140 --> S0162
S0140 --> S0163
S0142 --> S0157
S0143 --> S0144
S0144 --> S0145
S0145 --> S0146
S0146 --> S0147
S0147 --> S0148
S0148 --> S0149
S0149 --> S0150
S0150 --> S0151
S0150 --> S0154
S0150 --> S0158
S0150 --> S0159
S0150 --> S0160
S0150 --> S0164
S0150 --> S0165
S0150 --> S0166
S0150 --> S0167
S0150 --> S0168
S0150 --> S0169
S0150 --> S0170
S0150 --> S0171
S0150 --> S0172
S0151 --> S0152
S0151 --> S0155
S0152 --> S0153
S0152 --> S0159
S0153 --> S0154
S0154 --> S0155
S0154 --> S0160
S0155 --> S0156
S0155 --> S0162
S0155 --> S0163
S0155 --> S0165
S0155 --> S0166
S0155 --> S0167
S0156 --> S0157
S0157 --> S0158
S0157 --> S0160
S0157 --> S0166
S0157 --> S0167
S0158 --> S0159
S0158 --> S0161
S0160 --> S0164
S0160 --> S0165
S0160 --> S0168
S0160 --> S0169
S0163 --> S0166
S0165 --> S0167
S0168 --> S0170
S0170 --> S0171
S0170 --> S0172
S0173 --> S0174
S0173 --> S0176
S0173 --> S0214
S0174 --> S0033
S0174 --> S0034
S0174 --> S0197
S0175 --> S0213
S0176 --> S0029
S0176 --> S0180
S0176 --> S0201
S0177 --> S0033
S0177 --> S0034
S0177 --> S0174
S0177 --> S0180
S0177 --> S0183
S0177 --> S0191
S0177 --> S0197
S0177 --> S0219
S0178 --> S0179
S0179 --> S0182
S0179 --> S0211
S0180 --> S0181
S0180 --> S0191
S0180 --> S0222
S0180 --> S0224
S0181 --> S0191
S0181 --> S0222
S0181 --> S0224
S0182 --> S0265
S0182 --> S0268
S0183 --> S0044
S0183 --> S0045
S0183 --> S0184
S0183 --> S0188
S0184 --> S0044
S0184 --> S0045
S0184 --> S0182
S0184 --> S0189
S0184 --> S0190
S0184 --> S0191
S0184 --> S0192
S0184 --> S0199
S0184 --> S0204
S0184 --> S0207
S0184 --> S0220
S0184 --> S0221
S0185 --> S0044
S0185 --> S0045
S0185 --> S0184
S0185 --> S0209
S0186 --> S0184
S0186 --> S0212
S0186 --> S0225
S0187 --> S0251
S0187 --> S0352
S0188 --> S0044
S0188 --> S0045
S0188 --> S0184
S0188 --> S0221
S0189 --> S0190
S0189 --> S0192
S0189 --> S0209
S0190 --> S0054
S0190 --> S0193
S0191 --> S0223
S0191 --> S0224
S0191 --> S0225
S0192 --> S0182
S0192 --> S0194
S0192 --> S0199
S0192 --> S0209
S0192 --> S0236
S0193 --> S0054
S0193 --> S0194
S0194 --> S0054
S0195 --> S0182
S0195 --> S0191
S0195 --> S0192
S0195 --> S0196
S0195 --> S0199
S0195 --> S0212
S0196 --> S0199
S0196 --> S0204
S0196 --> S0207
S0196 --> S0220
S0197 --> S0187
S0197 --> S0198
S0197 --> S0210
S0197 --> S0214
S0197 --> S0215
S0197 --> S0216
S0197 --> S0217
S0197 --> S0218
S0197 --> S0219
S0197 --> S0249
S0197 --> S0265
S0198 --> S0187
S0198 --> S0199
S0198 --> S0214
S0198 --> S0215
S0198 --> S0216
S0198 --> S0217
S0198 --> S0221
S0198 --> S0226
S0198 --> S0227
S0198 --> S0249
S0198 --> S0265
S0199 --> S0054
S0199 --> S0220
S0199 --> S0221
S0199 --> S0226
S0199 --> S0227
S0199 --> S0249
S0201 --> S0180
S0202 --> S0203
S0202 --> S0204
S0203 --> S0204
S0205 --> S0206
S0205 --> S0207
S0206 --> S0207
S0208 --> S0209
S0208 --> S0226
S0208 --> S0227
S0209 --> S0226
S0209 --> S0227
S0210 --> S0226
S0210 --> S0227
S0211 --> S0182
S0212 --> S0182
S0212 --> S0248
S0213 --> S0214
S0215 --> S0216
S0215 --> S0217
S0216 --> S0217
S0218 --> S0220
S0219 --> S0191
S0219 --> S0220
S0219 --> S0224
S0219 --> S0225
S0222 --> S0223
S0224 --> S0225
S0226 --> S0227
S0228 --> S0266
S0236 --> S0746
S0244 --> S0245
S0244 --> S0246
S0245 --> S0270
S0245 --> S0273
S0246 --> S0263
S0249 --> S0250
S0249 --> S0252
S0249 --> S0254
S0250 --> S0251
S0250 --> S0252
S0250 --> S0253
S0251 --> S0252
S0251 --> S0253
S0252 --> S0253
S0252 --> S0254
S0252 --> S0319
S0253 --> S0254
S0253 --> S0319
S0254 --> S0255
S0255 --> S0341
S0262 --> S0271
S0262 --> S0347
S0262 --> S0348
S0263 --> S0264
S0263 --> S0265
S0263 --> S0268
S0264 --> S0268
S0264 --> S0309
S0265 --> S0268
S0266 --> S0269
S0266 --> S0272
S0266 --> S0871
S0266 --> S0872
S0268 --> S0271
S0268 --> S0272
S0268 --> S0274
S0270 --> S0273
S0272 --> S0322
S0272 --> S0345
S0272 --> S0805
S0272 --> S0853
S0272 --> S0856
S0272 --> S1415
S0274 --> S0275
S0274 --> S0295
S0275 --> S0276
S0275 --> S0279
S0275 --> S0280
S0276 --> S0279
S0276 --> S0280
S0277 --> S0278
S0278 --> S0279
S0278 --> S0280
S0279 --> S0280
S0280 --> S0281
S0280 --> S0282
S0280 --> S0283
S0280 --> S0284
S0280 --> S0285
S0280 --> S0286
S0281 --> S0282
S0281 --> S0283
S0281 --> S0284
S0281 --> S0285
S0282 --> S0283
S0282 --> S0284
S0282 --> S0285
S0283 --> S0284
S0283 --> S0285
S0284 --> S0285
S0285 --> S0286
S0286 --> S0287
S0287 --> S0288
S0287 --> S0289
S0288 --> S0290
S0288 --> S0294
S0288 --> S0295
S0288 --> S0296
S0288 --> S0305
S0288 --> S1448
S0288 --> S1492
S0289 --> S0292
S0289 --> S0298
S0290 --> S0294
S0291 --> S0331
S0293 --> S0304
S0294 --> S0295
S0294 --> S0297
S0295 --> S0296
S0295 --> S0299
S0295 --> S0300
S0296 --> S0299
S0296 --> S0300
S0297 --> S0300
S0298 --> S0315
S0298 --> S0317
S0300 --> S0310
S0300 --> S0312
S0305 --> S0306
S0306 --> S0307
S0306 --> S0308
S0309 --> S0316
S0310 --> S0311
S0310 --> S0312
S0311 --> S0313
S0312 --> S0314
S0313 --> S0314
S0313 --> S0318
S0314 --> S0318
S0315 --> S0317
S0319 --> S0320
S0320 --> S0321
S0322 --> S0345
S0323 --> S0818
S0327 --> S0817
S0330 --> S0332
S0331 --> S0333
S0331 --> S0334
S0331 --> S0335
S0331 --> S0336
S0331 --> S0337
S0331 --> S0338
S0331 --> S0339
S0331 --> S0340
S0331 --> S0341
S0341 --> S0933
S0341 --> S0934
S0341 --> S0940
S0341 --> S1339
S0341 --> S1340
S0341 --> S1341
S0341 --> S1447
S0341 --> S1448
S0341 --> S1449
S0341 --> S1450
S0341 --> S1451
S0341 --> S1491
S0341 --> S1493
S0342 --> S0343
S0343 --> S0354
S0343 --> S0355
S0345 --> S0733
S0345 --> S0766
S0345 --> S0770
S0345 --> S0805
S0349 --> S0570
S0349 --> S0858
S0349 --> S0862
S0354 --> S0349
S0355 --> S0809
S0355 --> S0864
S0356 --> S1340
S0356 --> S1341
S0358 --> S0941
S0358 --> S0952
S0361 --> S0814
S0364 --> S0837
S0364 --> S1043
S0366 --> S0367
S0368 --> S0731
S0368 --> S0785
S0368 --> S0934
S0370 --> S0837
S0371 --> S0746
S0372 --> S0952
S0378 --> S0952
S0379 --> S1341
S0380 --> S0932
S0392 --> S0788
S0392 --> S1330
S0451 --> S0456
S0456 --> S0457
S0495 --> S0496
S0496 --> S0497
S0496 --> S0503
S0497 --> S0502
S0502 --> S0503
S0514 --> S0515
S0515 --> S0516
S0516 --> S0517
S0517 --> S0518
S0518 --> S0519
S0519 --> S0520
S0520 --> S0521
S0521 --> S0522
S0522 --> S0523
S0523 --> S0524
S0524 --> S0525
S0525 --> S0526
S0526 --> S0529
S0527 --> S0528
S0529 --> S0530
S0530 --> S0531
S0531 --> S0532
S0532 --> S0533
S0533 --> S0534
S0534 --> S0535
S0535 --> S0536
S0536 --> S0537
S0537 --> S0538
S0538 --> S0539
S0539 --> S0540
S0540 --> S0541
S0541 --> S0542
S0542 --> S0543
S0543 --> S0544
S0544 --> S0545
S0545 --> S0546
S0546 --> S0547
S0547 --> S0548
S0548 --> S0549
S0549 --> S0550
S0550 --> S0551
S0551 --> S0552
S0552 --> S0553
S0553 --> S0554
S0554 --> S0555
S0555 --> S0556
S0556 --> S0557
S0556 --> S0731
S0557 --> S0558
S0558 --> S0559
S0559 --> S0560
S0560 --> S0561
S0561 --> S0562
S0562 --> S0563
S0563 --> S0564
S0564 --> S0565
S0565 --> S0566
S0566 --> S0577
S0566 --> S0583
S0567 --> S0805
S0567 --> S0807
S0567 --> S0808
S0567 --> S0809
S0567 --> S0820
S0567 --> S0872
S0568 --> S0569
S0569 --> S0578
S0570 --> S0741
S0571 --> S0572
S0572 --> S0573
S0573 --> S0574
S0574 --> S0575
S0575 --> S0576
S0576 --> S0592
S0577 --> S0568
S0578 --> S0571
S0583 --> S0584
S0584 --> S0585
S0585 --> S0586
S0586 --> S0587
S0587 --> S0588
S0588 --> S0589
S0589 --> S0590
S0590 --> S0591
S0591 --> S0598
S0592 --> S0593
S0593 --> S0594
S0594 --> S0595
S0595 --> S0596
S0596 --> S0597
S0598 --> S0599
S0599 --> S0600
S0600 --> S0601
S0601 --> S0602
S0602 --> S0603
S0603 --> S0604
S0604 --> S0605
S0605 --> S0606
S0606 --> S0607
S0607 --> S0608
S0608 --> S0609
S0609 --> S0610
S0610 --> S0611
S0611 --> S0612
S0612 --> S0613
S0613 --> S0614
S0614 --> S0615
S0615 --> S0616
S0616 --> S0617
S0617 --> S0618
S0618 --> S0619
S0619 --> S0620
S0620 --> S0621
S0621 --> S0622
S0622 --> S0623
S0623 --> S0624
S0624 --> S0625
S0625 --> S0626
S0626 --> S0627
S0627 --> S0628
S0628 --> S0629
S0629 --> S0630
S0630 --> S0631
S0631 --> S0632
S0632 --> S0633
S0633 --> S0634
S0634 --> S0635
S0635 --> S0636
S0636 --> S0637
S0637 --> S0638
S0638 --> S0639
S0639 --> S0640
S0640 --> S0641
S0641 --> S0642
S0642 --> S0643
S0643 --> S0644
S0644 --> S0645
S0645 --> S0646
S0646 --> S0647
S0647 --> S0648
S0648 --> S0649
S0649 --> S0650
S0649 --> S1043
S0650 --> S0651
S0651 --> S0652
S0652 --> S0653
S0653 --> S0654
S0654 --> S0655
S0655 --> S0656
S0656 --> S0657
S0657 --> S0658
S0658 --> S0659
S0659 --> S0660
S0660 --> S0661
S0661 --> S0662
S0662 --> S0663
S0662 --> S1043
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
S0819 --> S1339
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
S0842 --> S1431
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
S0878 --> S1431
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
S0906 --> S1431
S0908 --> S0909
S0909 --> S0910
S0909 --> S0947
S0912 --> S0913
S0914 --> S0915
S0914 --> S0916
S0915 --> S0916
S0915 --> S0917
S0915 --> S0918
S0915 --> S0963
S0916 --> S0917
S0917 --> S0919
S0918 --> S0919
S0920 --> S0921
S0920 --> S0922
S0920 --> S0964
S0921 --> S0922
S0921 --> S0954
S0921 --> S0964
S0922 --> S0964
S0925 --> S0953
S0926 --> S0947
S0926 --> S0959
S0926 --> S1432
S0927 --> S0971
S0927 --> S0992
S0927 --> S1031
S0927 --> S1032
S0927 --> S1033
S0927 --> S1034
S0928 --> S0936
S0929 --> S0948
S0929 --> S0949
S0930 --> S0956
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
S0943 --> S1408
S0943 --> S1446
S0943 --> S1447
S0948 --> S0950
S0949 --> S0950
S0950 --> S0955
S0955 --> S0970
S0956 --> S0958
S0957 --> S0928
S0957 --> S0979
S0957 --> S1413
S0957 --> S1414
S0958 --> S0979
S0960 --> S0975
S0960 --> S0977
S0960 --> S1123
S0965 --> S1432
S0970 --> S0991
S0971 --> S0992
S0971 --> S1031
S0971 --> S1032
S0971 --> S1033
S0971 --> S1034
S0975 --> S0976
S0975 --> S1005
S0976 --> S0978
S0976 --> S1003
S0976 --> S1018
S0976 --> S1122
S0977 --> S0976
S0978 --> S0990
S0978 --> S0996
S0978 --> S1003
S0978 --> S1004
S0978 --> S1009
S0978 --> S1012
S0990 --> S0996
S0990 --> S1012
S0990 --> S1017
S0992 --> S1031
S0992 --> S1032
S0992 --> S1033
S0992 --> S1034
S0996 --> S1004
S0996 --> S1006
S1003 --> S1004
S1004 --> S1005
S1004 --> S1006
S1006 --> S1007
S1007 --> S1008
S1007 --> S1015
S1008 --> S1009
S1008 --> S1036
S1008 --> S1037
S1009 --> S1010
S1009 --> S1018
S1010 --> S1011
S1010 --> S1039
S1011 --> S1012
S1011 --> S1013
S1011 --> S1016
S1012 --> S1013
S1012 --> S1017
S1013 --> S1014
S1013 --> S1019
S1013 --> S1020
S1014 --> S1015
S1014 --> S1019
S1015 --> S1016
S1016 --> S1039
S1017 --> S1016
S1018 --> S1021
S1019 --> S1020
S1020 --> S1035
S1020 --> S1038
S1020 --> S1040
S1021 --> S1022
S1021 --> S1035
S1021 --> S1036
S1021 --> S1037
S1031 --> S1033
S1031 --> S1034
S1031 --> S1044
S1032 --> S1033
S1032 --> S1044
S1032 --> S1045
S1034 --> S1044
S1034 --> S1045
S1037 --> S1038
S1037 --> S1040
S1039 --> S1041
S1040 --> S1041
S1041 --> S1042
S1042 --> S1120
S1044 --> S1045
S1046 --> S1048
S1046 --> S1049
S1046 --> S1054
S1046 --> S1058
S1046 --> S1106
S1048 --> S1058
S1048 --> S1061
S1048 --> S1064
S1048 --> S1079
S1049 --> S1058
S1049 --> S1080
S1054 --> S1066
S1054 --> S1068
S1054 --> S1073
S1054 --> S1111
S1054 --> S1114
S1054 --> S1115
S1058 --> S1061
S1058 --> S1066
S1058 --> S1068
S1058 --> S1070
S1061 --> S1064
S1061 --> S1070
S1061 --> S1079
S1064 --> S1070
S1064 --> S1105
S1066 --> S1097
S1068 --> S1073
S1068 --> S1078
S1070 --> S1079
S1070 --> S1086
S1070 --> S1094
S1073 --> S1078
S1073 --> S1088
S1073 --> S1093
S1073 --> S1097
S1078 --> S1088
S1078 --> S1089
S1078 --> S1093
S1079 --> S1086
S1079 --> S1094
S1079 --> S1105
S1080 --> S1098
S1080 --> S1105
S1083 --> S1046
S1083 --> S1049
S1083 --> S1054
S1083 --> S1409
S1083 --> S1410
S1083 --> S1411
S1083 --> S1412
S1086 --> S1094
S1086 --> S1103
S1088 --> S1093
S1088 --> S1097
S1094 --> S1103
S1098 --> S1104
S1111 --> S1114
S1114 --> S1115
S1114 --> S1118
S1115 --> S1118
S1120 --> S1121
S1123 --> S1124
S1124 --> S1125
S1125 --> S1126
S1126 --> S1127
S1330 --> S1331
S1330 --> S1332
S1330 --> S1333
S1330 --> S1334
S1330 --> S1335
S1333 --> S1336
S1335 --> S1337
S1335 --> S1338
S1376 --> S1408
S1381 --> S1491
S1381 --> S1493
S1408 --> S1446
S1409 --> S1440
S1409 --> S1469
S1410 --> S1417
S1410 --> S1486
S1411 --> S1442
S1411 --> S1455
S1411 --> S1470
S1412 --> S1441
S1412 --> S1457
S1412 --> S1471
S1413 --> S1418
S1415 --> S1435
S1417 --> S1421
S1417 --> S1439
S1417 --> S1443
S1417 --> S1445
S1417 --> S1452
S1417 --> S1453
S1417 --> S1454
S1417 --> S1456
S1417 --> S1461
S1417 --> S1465
S1417 --> S1468
S1417 --> S1472
S1417 --> S1474
S1417 --> S1475
S1417 --> S1476
S1417 --> S1477
S1417 --> S1479
S1417 --> S1480
S1417 --> S1481
S1417 --> S1482
S1417 --> S1483
S1417 --> S1484
S1417 --> S1485
S1417 --> S1487
S1417 --> S1488
S1418 --> S1419
S1418 --> S1420
S1419 --> S1422
S1420 --> S1423
S1421 --> S1433
S1421 --> S1438
S1421 --> S1467
S1422 --> S1434
S1423 --> S1436
S1437 --> S1526
S1444 --> S1526
S1448 --> S1492
S1456 --> S1458
S1456 --> S1464
S1458 --> S1460
S1459 --> S1463
S1461 --> S1462
S1463 --> S1473
S1464 --> S1466
S1473 --> S1478
S1478 --> S1527
S1490 --> S1528
S1494 --> S1495
S1495 --> S1496
S1496 --> S1497
S1497 --> S1498
S1498 --> S1499
S1499 --> S1500
S1500 --> S1501
S1501 --> S1502
S1502 --> S1503
S1503 --> S1504
S1504 --> S1529
S1526 --> S1459
S1527 --> S1490
S1528 --> S1494
S1529 --> S1530
S1530 --> S1531
S1531 --> S1532
S1532 --> S1533
S1533 --> S1534
S1534 --> S1535
S1535 --> S1536
S1536 --> S1537
S1537 --> S1538
S1538 --> S1539
S1539 --> S1540
S1540 --> S1541
S1541 --> S1542
S1542 --> S1543
S1543 --> S1544
S1544 --> S1545
S1545 --> S1546
S1546 --> S1547
S1547 --> S1548
S1548 --> S1549
S1549 --> S1550
S1590 --> S1591
S1593 --> S1595
S1593 --> S1597
S1593 --> S1598
S1594 --> S1595
S1594 --> S1597
S1594 --> S1598
S1595 --> S1597
S1595 --> S1598
S1597 --> S1598
```

## 节点链接

| 节点 | 分区 | 文档 |
|---|---|---|
| SPEC-0001 | archive | [0001-bootstrap-cargo-workspace.md](0001-bootstrap-cargo-workspace.md) |
| SPEC-0002 | archive | [0002-source-span-foundation.md](0002-source-span-foundation.md) |
| SPEC-0003 | archive | [0003-structured-diagnostics.md](0003-structured-diagnostics.md) |
| SPEC-0004 | archive | [0004-indexed-ast-foundation.md](0004-indexed-ast-foundation.md) |
| SPEC-0005 | archive | [0005-language-fixture-harness.md](0005-language-fixture-harness.md) |
| SPEC-0006 | archive | [0006-deterministic-lexer.md](0006-deterministic-lexer.md) |
| SPEC-0007 | archive | [0007-pratt-expression-parser.md](0007-pratt-expression-parser.md) |
| SPEC-0008 | archive | [0008-declaration-parser.md](0008-declaration-parser.md) |
| SPEC-0009 | archive | [0009-block-statement-parser.md](0009-block-statement-parser.md) |
| SPEC-0010 | archive | [0010-lambda-literal-parser.md](0010-lambda-literal-parser.md) |
| SPEC-0011 | archive | [0011-implicit-unit-return.md](0011-implicit-unit-return.md) |
| SPEC-0012 | archive | [0012-callable-parameter-and-call-argument-parser.md](0012-callable-parameter-and-call-argument-parser.md) |
| SPEC-0013 | archive | [0013-local-val-destructuring-parser.md](0013-local-val-destructuring-parser.md) |
| SPEC-0014 | archive | [0014-complete-file-parser.md](0014-complete-file-parser.md) |
| SPEC-0015 | archive | [0015-package-import-parser.md](0015-package-import-parser.md) |
| SPEC-0016 | archive | [0016-control-flow-parser.md](0016-control-flow-parser.md) |
| SPEC-0017 | archive | [0017-class-family-parser.md](0017-class-family-parser.md) |
| SPEC-0018 | archive | [0018-single-file-name-resolution.md](0018-single-file-name-resolution.md) |
| SPEC-0019 | archive | [0019-basic-type-checking.md](0019-basic-type-checking.md) |
| SPEC-0020 | archive | [0020-nominal-generic-interface-types.md](0020-nominal-generic-interface-types.md) |
| SPEC-0021 | archive | [0021-when-exhaustiveness-smart-cast.md](0021-when-exhaustiveness-smart-cast.md) |
| SPEC-0022 | archive | [0022-copyable-structural-destructuring.md](0022-copyable-structural-destructuring.md) |
| SPEC-0023 | archive | [0023-sequential-container-types.md](0023-sequential-container-types.md) |
| SPEC-0025 | archive | [0025-multifile-package-import-name-resolution.md](0025-multifile-package-import-name-resolution.md) |
| SPEC-0026 | archive | [0026-associated-constant-evaluation.md](0026-associated-constant-evaluation.md) |
| SPEC-0027 | archive | [0027-variable-ownership-use-after-move.md](0027-variable-ownership-use-after-move.md) |
| SPEC-0028 | archive | [0028-conditional-copy-structural-move.md](0028-conditional-copy-structural-move.md) |
| SPEC-0029 | archive | [0029-call-loans-drop-points.md](0029-call-loans-drop-points.md) |
| SPEC-0030 | archive | [0030-sequential-container-element-ownership.md](0030-sequential-container-element-ownership.md) |
| SPEC-0032 | archive | [0032-move-closure-transferable.md](0032-move-closure-transferable.md) |
| SPEC-0033 | archive | [0033-typed-ssa-ir-verifier.md](0033-typed-ssa-ir-verifier.md) |
| SPEC-0034 | archive | [0034-scalar-control-flow-llvm-lowering.md](0034-scalar-control-flow-llvm-lowering.md) |
| SPEC-0035 | archive | [0035-aggregate-class-allocation-drop.md](0035-aggregate-class-allocation-drop.md) |
| SPEC-0036 | archive | [0036-sequential-container-runtime.md](0036-sequential-container-runtime.md) |
| SPEC-0038 | archive | [0038-closure-environment-codegen.md](0038-closure-environment-codegen.md) |
| SPEC-0039 | archive | [0039-native-object-entry-link.md](0039-native-object-entry-link.md) |
| SPEC-0040 | archive | [0040-dwarf-line-tables-lldb.md](0040-dwarf-line-tables-lldb.md) |
| SPEC-0042 | archive | [0042-standard-library-bootstrap.md](0042-standard-library-bootstrap.md) |
| SPEC-0043 | archive | [0043-standard-error-abort.md](0043-standard-error-abort.md) |
| SPEC-0044 | archive | [0044-standard-pair-result.md](0044-standard-pair-result.md) |
| SPEC-0045 | archive | [0045-shared-rc-owner.md](0045-shared-rc-owner.md) |
| SPEC-0052 | archive | [0052-minimal-project-manifest-source-set.md](0052-minimal-project-manifest-source-set.md) |
| SPEC-0054 | archive | [0054-local-project-build-run.md](0054-local-project-build-run.md) |
| SPEC-0055 | archive | [0055-single-document-lsp-diagnostics.md](0055-single-document-lsp-diagnostics.md) |
| SPEC-0056 | archive | [0056-single-document-definition.md](0056-single-document-definition.md) |
| SPEC-0057 | archive | [0057-conservative-source-formatter.md](0057-conservative-source-formatter.md) |
| SPEC-0058 | archive | [0058-textmate-grammar.md](0058-textmate-grammar.md) |
| SPEC-0059 | archive | [0059-tree-sitter-grammar.md](0059-tree-sitter-grammar.md) |
| SPEC-0060 | archive | [0060-machine-readable-diagnostics.md](0060-machine-readable-diagnostics.md) |
| SPEC-0062 | archive | [0062-top-level-declaration-separators.md](0062-top-level-declaration-separators.md) |
| SPEC-0063 | archive | [0063-postfix-error-propagation-parser.md](0063-postfix-error-propagation-parser.md) |
| SPEC-0064 | archive | [0064-interface-delegation-parser.md](0064-interface-delegation-parser.md) |
| SPEC-0065 | archive | [0065-parser-module-decomposition.md](0065-parser-module-decomposition.md) |
| SPEC-0066 | archive | [0066-numeric-literal-suffixes.md](0066-numeric-literal-suffixes.md) |
| SPEC-0067 | archive | [0067-callable-type-checking.md](0067-callable-type-checking.md) |
| SPEC-0068 | archive | [0068-frontend-adversarial-matrix.md](0068-frontend-adversarial-matrix.md) |
| SPEC-0069 | archive | [0069-parser-entry-adversarial-matrix.md](0069-parser-entry-adversarial-matrix.md) |
| SPEC-0070 | archive | [0070-tree-sitter-word-contract.md](0070-tree-sitter-word-contract.md) |
| SPEC-0071 | archive | [0071-textmate-lexical-contract.md](0071-textmate-lexical-contract.md) |
| SPEC-0072 | archive | [0072-pratt-operator-matrix.md](0072-pratt-operator-matrix.md) |
| SPEC-0073 | archive | [0073-lexer-boundary-matrix.md](0073-lexer-boundary-matrix.md) |
| SPEC-0074 | archive | [0074-parser-token-inventory-matrix.md](0074-parser-token-inventory-matrix.md) |
| SPEC-0075 | archive | [0075-parser-lexical-owner-placement-matrix.md](0075-parser-lexical-owner-placement-matrix.md) |
| SPEC-0076 | archive | [0076-parser-diagnostic-witness-matrix.md](0076-parser-diagnostic-witness-matrix.md) |
| SPEC-0077 | archive | [0077-parser-trivia-invariance-matrix.md](0077-parser-trivia-invariance-matrix.md) |
| SPEC-0078 | archive | [0078-parser-line-break-boundary-matrix.md](0078-parser-line-break-boundary-matrix.md) |
| SPEC-0079 | archive | [0079-parser-prefix-truncation-matrix.md](0079-parser-prefix-truncation-matrix.md) |
| SPEC-0080 | archive | [0080-parser-token-omission-matrix.md](0080-parser-token-omission-matrix.md) |
| SPEC-0081 | archive | [0081-parser-lexical-poison-replacement-matrix.md](0081-parser-lexical-poison-replacement-matrix.md) |
| SPEC-0082 | archive | [0082-parser-token-duplication-matrix.md](0082-parser-token-duplication-matrix.md) |
| SPEC-0083 | archive | [0083-parser-lexical-poison-insertion-matrix.md](0083-parser-lexical-poison-insertion-matrix.md) |
| SPEC-0084 | archive | [0084-parser-adjacent-token-transposition-matrix.md](0084-parser-adjacent-token-transposition-matrix.md) |
| SPEC-0085 | archive | [0085-parser-entry-prefix-truncation-matrix.md](0085-parser-entry-prefix-truncation-matrix.md) |
| SPEC-0086 | archive | [0086-parser-entry-token-omission-matrix.md](0086-parser-entry-token-omission-matrix.md) |
| SPEC-0087 | archive | [0087-parser-entry-token-duplication-matrix.md](0087-parser-entry-token-duplication-matrix.md) |
| SPEC-0088 | archive | [0088-parser-entry-lexical-poison-replacement-matrix.md](0088-parser-entry-lexical-poison-replacement-matrix.md) |
| SPEC-0089 | archive | [0089-parser-entry-lexical-poison-insertion-matrix.md](0089-parser-entry-lexical-poison-insertion-matrix.md) |
| SPEC-0090 | archive | [0090-parser-entry-adjacent-token-transposition-matrix.md](0090-parser-entry-adjacent-token-transposition-matrix.md) |
| SPEC-0091 | archive | [0091-parser-entry-trivia-invariance-matrix.md](0091-parser-entry-trivia-invariance-matrix.md) |
| SPEC-0092 | archive | [0092-parser-entry-line-break-boundary-matrix.md](0092-parser-entry-line-break-boundary-matrix.md) |
| SPEC-0093 | archive | [0093-parser-entry-adversarial-output-invariants.md](0093-parser-entry-adversarial-output-invariants.md) |
| SPEC-0094 | archive | [0094-parser-token-inventory-output-invariants.md](0094-parser-token-inventory-output-invariants.md) |
| SPEC-0095 | archive | [0095-parser-lexical-owner-output-invariants.md](0095-parser-lexical-owner-output-invariants.md) |
| SPEC-0096 | archive | [0096-parser-diagnostic-witness-output-invariants.md](0096-parser-diagnostic-witness-output-invariants.md) |
| SPEC-0097 | archive | [0097-parser-trivia-output-invariants.md](0097-parser-trivia-output-invariants.md) |
| SPEC-0098 | archive | [0098-parser-line-break-output-invariants.md](0098-parser-line-break-output-invariants.md) |
| SPEC-0099 | archive | [0099-parser-file-mutation-output-invariants.md](0099-parser-file-mutation-output-invariants.md) |
| SPEC-0100 | archive | [0100-parser-entry-line-break-output-invariants.md](0100-parser-entry-line-break-output-invariants.md) |
| SPEC-0101 | archive | [0101-parser-entry-trivia-output-invariants.md](0101-parser-entry-trivia-output-invariants.md) |
| SPEC-0102 | archive | [0102-frontend-adversarial-output-invariants.md](0102-frontend-adversarial-output-invariants.md) |
| SPEC-0103 | archive | [0103-lexer-boundary-output-invariants.md](0103-lexer-boundary-output-invariants.md) |
| SPEC-0104 | archive | [0104-pratt-operator-output-invariants.md](0104-pratt-operator-output-invariants.md) |
| SPEC-0105 | archive | [0105-parser-entry-adversarial-lexer-invariants.md](0105-parser-entry-adversarial-lexer-invariants.md) |
| SPEC-0106 | archive | [0106-parser-token-inventory-lexer-invariants.md](0106-parser-token-inventory-lexer-invariants.md) |
| SPEC-0107 | archive | [0107-parser-lexical-owner-lexer-invariants.md](0107-parser-lexical-owner-lexer-invariants.md) |
| SPEC-0108 | archive | [0108-parser-diagnostic-witness-lexer-invariants.md](0108-parser-diagnostic-witness-lexer-invariants.md) |
| SPEC-0109 | archive | [0109-parser-trivia-lexer-invariants.md](0109-parser-trivia-lexer-invariants.md) |
| SPEC-0110 | archive | [0110-parser-line-break-lexer-invariants.md](0110-parser-line-break-lexer-invariants.md) |
| SPEC-0111 | archive | [0111-parser-file-mutation-lexer-invariants.md](0111-parser-file-mutation-lexer-invariants.md) |
| SPEC-0112 | archive | [0112-parser-entry-line-break-lexer-invariants.md](0112-parser-entry-line-break-lexer-invariants.md) |
| SPEC-0113 | archive | [0113-parser-entry-trivia-lexer-invariants.md](0113-parser-entry-trivia-lexer-invariants.md) |
| SPEC-0114 | archive | [0114-parser-entry-mutation-lexer-invariants.md](0114-parser-entry-mutation-lexer-invariants.md) |
| SPEC-0115 | archive | [0115-fixture-frontend-output-invariants.md](0115-fixture-frontend-output-invariants.md) |
| SPEC-0116 | archive | [0116-grammar-bridge-frontend-invariants.md](0116-grammar-bridge-frontend-invariants.md) |
| SPEC-0117 | archive | [0117-parser-expression-suite-output-invariants.md](0117-parser-expression-suite-output-invariants.md) |
| SPEC-0118 | archive | [0118-parser-declaration-suite-output-invariants.md](0118-parser-declaration-suite-output-invariants.md) |
| SPEC-0119 | archive | [0119-parser-block-suite-output-invariants.md](0119-parser-block-suite-output-invariants.md) |
| SPEC-0120 | archive | [0120-parser-lambda-suite-output-invariants.md](0120-parser-lambda-suite-output-invariants.md) |
| SPEC-0121 | archive | [0121-parser-call-argument-suite-output-invariants.md](0121-parser-call-argument-suite-output-invariants.md) |
| SPEC-0122 | archive | [0122-parser-local-destructuring-suite-output-invariants.md](0122-parser-local-destructuring-suite-output-invariants.md) |
| SPEC-0123 | archive | [0123-parser-control-flow-suite-output-invariants.md](0123-parser-control-flow-suite-output-invariants.md) |
| SPEC-0124 | archive | [0124-parser-error-propagation-suite-output-invariants.md](0124-parser-error-propagation-suite-output-invariants.md) |
| SPEC-0125 | archive | [0125-parser-class-family-suite-output-invariants.md](0125-parser-class-family-suite-output-invariants.md) |
| SPEC-0126 | archive | [0126-parser-interface-delegation-suite-output-invariants.md](0126-parser-interface-delegation-suite-output-invariants.md) |
| SPEC-0127 | archive | [0127-parser-implicit-unit-suite-output-invariants.md](0127-parser-implicit-unit-suite-output-invariants.md) |
| SPEC-0128 | archive | [0128-parser-file-suite-output-invariants.md](0128-parser-file-suite-output-invariants.md) |
| SPEC-0129 | archive | [0129-lexer-core-suite-output-invariants.md](0129-lexer-core-suite-output-invariants.md) |
| SPEC-0130 | archive | [0130-name-resolution-frontend-input-invariants.md](0130-name-resolution-frontend-input-invariants.md) |
| SPEC-0131 | archive | [0131-type-checking-frontend-input-invariants.md](0131-type-checking-frontend-input-invariants.md) |
| SPEC-0132 | archive | [0132-callable-type-frontend-input-invariants.md](0132-callable-type-frontend-input-invariants.md) |
| SPEC-0133 | archive | [0133-container-type-frontend-input-invariants.md](0133-container-type-frontend-input-invariants.md) |
| SPEC-0134 | archive | [0134-copyability-type-frontend-input-invariants.md](0134-copyability-type-frontend-input-invariants.md) |
| SPEC-0135 | archive | [0135-parser-internal-lexer-input-invariants.md](0135-parser-internal-lexer-input-invariants.md) |
| SPEC-0136 | archive | [0136-frontend-internal-error-determinism.md](0136-frontend-internal-error-determinism.md) |
| SPEC-0137 | archive | [0137-parser-invalid-lexeme-stream-matrix.md](0137-parser-invalid-lexeme-stream-matrix.md) |
| SPEC-0138 | archive | [0138-parser-invalid-lexical-owner-matrix.md](0138-parser-invalid-lexical-owner-matrix.md) |
| SPEC-0139 | archive | [0139-parser-invalid-recovery-diagnostic-matrix.md](0139-parser-invalid-recovery-diagnostic-matrix.md) |
| SPEC-0140 | archive | [0140-parser-lexer-diagnostic-anchor-contract.md](0140-parser-lexer-diagnostic-anchor-contract.md) |
| SPEC-0141 | archive | [0141-parser-lexer-diagnostic-stream-identity.md](0141-parser-lexer-diagnostic-stream-identity.md) |
| SPEC-0142 | archive | [0142-parser-lexer-poison-diagnostic-coverage.md](0142-parser-lexer-poison-diagnostic-coverage.md) |
| SPEC-0143 | archive | [0143-parser-lexer-diagnostic-anchor-uniqueness.md](0143-parser-lexer-diagnostic-anchor-uniqueness.md) |
| SPEC-0144 | archive | [0144-parser-suffix-truncation-matrices.md](0144-parser-suffix-truncation-matrices.md) |
| SPEC-0145 | archive | [0145-parser-interior-deletion-matrices.md](0145-parser-interior-deletion-matrices.md) |
| SPEC-0146 | archive | [0146-parser-scalar-duplication-matrices.md](0146-parser-scalar-duplication-matrices.md) |
| SPEC-0147 | archive | [0147-parser-scalar-transposition-matrices.md](0147-parser-scalar-transposition-matrices.md) |
| SPEC-0148 | archive | [0148-parser-scalar-replacement-matrices.md](0148-parser-scalar-replacement-matrices.md) |
| SPEC-0149 | archive | [0149-parser-scalar-insertion-matrices.md](0149-parser-scalar-insertion-matrices.md) |
| SPEC-0150 | archive | [0150-lexer-large-input-mode-depth-stress.md](0150-lexer-large-input-mode-depth-stress.md) |
| SPEC-0151 | archive | [0151-parser-large-flat-recovery-stress.md](0151-parser-large-flat-recovery-stress.md) |
| SPEC-0152 | archive | [0152-parser-recursion-budget-boundaries.md](0152-parser-recursion-budget-boundaries.md) |
| SPEC-0153 | archive | [0153-parser-caller-stack-isolation.md](0153-parser-caller-stack-isolation.md) |
| SPEC-0154 | archive | [0154-lexer-small-stack-stress.md](0154-lexer-small-stack-stress.md) |
| SPEC-0155 | archive | [0155-parser-owner-rich-stress.md](0155-parser-owner-rich-stress.md) |
| SPEC-0156 | archive | [0156-parser-string-poison-stress.md](0156-parser-string-poison-stress.md) |
| SPEC-0157 | archive | [0157-parser-standalone-poison-matrices.md](0157-parser-standalone-poison-matrices.md) |
| SPEC-0158 | archive | [0158-parser-standalone-poison-stress.md](0158-parser-standalone-poison-stress.md) |
| SPEC-0159 | archive | [0159-parser-lexical-owner-recursion-boundaries.md](0159-parser-lexical-owner-recursion-boundaries.md) |
| SPEC-0160 | archive | [0160-lexer-long-invalid-lexeme-stress.md](0160-lexer-long-invalid-lexeme-stress.md) |
| SPEC-0161 | archive | [0161-parser-long-lexical-error-bridge.md](0161-parser-long-lexical-error-bridge.md) |
| SPEC-0162 | archive | [0162-parser-mixed-long-lexical-error-stream.md](0162-parser-mixed-long-lexical-error-stream.md) |
| SPEC-0163 | archive | [0163-parser-mixed-long-recoverable-error-stream.md](0163-parser-mixed-long-recoverable-error-stream.md) |
| SPEC-0164 | archive | [0164-parser-long-utf8-line-recovery.md](0164-parser-long-utf8-line-recovery.md) |
| SPEC-0165 | archive | [0165-parser-long-utf8-nested-line-recovery.md](0165-parser-long-utf8-nested-line-recovery.md) |
| SPEC-0166 | archive | [0166-parser-long-utf8-char-line-recovery.md](0166-parser-long-utf8-char-line-recovery.md) |
| SPEC-0167 | archive | [0167-parser-long-invalid-number-boundaries.md](0167-parser-long-invalid-number-boundaries.md) |
| SPEC-0168 | archive | [0168-parser-long-block-comment-line-breaks.md](0168-parser-long-block-comment-line-breaks.md) |
| SPEC-0169 | archive | [0169-parser-long-line-comment-boundaries.md](0169-parser-long-line-comment-boundaries.md) |
| SPEC-0170 | archive | [0170-parser-large-file-header-stress.md](0170-parser-large-file-header-stress.md) |
| SPEC-0171 | archive | [0171-parser-large-qualified-header-paths.md](0171-parser-large-qualified-header-paths.md) |
| SPEC-0172 | archive | [0172-parser-large-file-header-separators.md](0172-parser-large-file-header-separators.md) |
| SPEC-0173 | archive | [0173-lambda-parameter-contract-facts.md](0173-lambda-parameter-contract-facts.md) |
| SPEC-0174 | archive | [0174-overload-lambda-candidate-isolation.md](0174-overload-lambda-candidate-isolation.md) |
| SPEC-0175 | archive | [0175-call-argument-lambda-boundary.md](0175-call-argument-lambda-boundary.md) |
| SPEC-0176 | archive | [0176-borrow-default-parameter-contracts.md](0176-borrow-default-parameter-contracts.md) |
| SPEC-0177 | archive | [0177-generic-callable-instantiation.md](0177-generic-callable-instantiation.md) |
| SPEC-0178 | archive | [0178-jump-target-checking.md](0178-jump-target-checking.md) |
| SPEC-0179 | archive | [0179-sequential-iteration-typed-plan.md](0179-sequential-iteration-typed-plan.md) |
| SPEC-0180 | archive | [0180-instance-receiver-typed-facts.md](0180-instance-receiver-typed-facts.md) |
| SPEC-0181 | archive | [0181-instance-receiver-ownership.md](0181-instance-receiver-ownership.md) |
| SPEC-0182 | archive | [0182-sequential-for-lowering.md](0182-sequential-for-lowering.md) |
| SPEC-0183 | archive | [0183-constructor-typed-facts.md](0183-constructor-typed-facts.md) |
| SPEC-0184 | archive | [0184-nominal-construction-lowering.md](0184-nominal-construction-lowering.md) |
| SPEC-0185 | archive | [0185-declarative-type-roots-codegen.md](0185-declarative-type-roots-codegen.md) |
| SPEC-0186 | archive | [0186-target-layout-preflight.md](0186-target-layout-preflight.md) |
| SPEC-0187 | archive | [0187-multifile-lsp-diagnostics-definition.md](0187-multifile-lsp-diagnostics-definition.md) |
| SPEC-0188 | archive | [0188-constructor-ownership-effects.md](0188-constructor-ownership-effects.md) |
| SPEC-0189 | archive | [0189-standard-println-output.md](0189-standard-println-output.md) |
| SPEC-0190 | archive | [0190-public-single-file-build-run.md](0190-public-single-file-build-run.md) |
| SPEC-0191 | archive | [0191-instance-receiver-lowering.md](0191-instance-receiver-lowering.md) |
| SPEC-0192 | archive | [0192-general-string-runtime.md](0192-general-string-runtime.md) |
| SPEC-0193 | archive | [0193-conventional-zero-argument-main.md](0193-conventional-zero-argument-main.md) |
| SPEC-0194 | archive | [0194-parameterized-main-argv.md](0194-parameterized-main-argv.md) |
| SPEC-0195 | archive | [0195-interprocedural-borrow-lowering.md](0195-interprocedural-borrow-lowering.md) |
| SPEC-0196 | archive | [0196-nullable-handle-lowering.md](0196-nullable-handle-lowering.md) |
| SPEC-0197 | archive | [0197-multifile-type-checking.md](0197-multifile-type-checking.md) |
| SPEC-0198 | archive | [0198-multifile-ownership-checking.md](0198-multifile-ownership-checking.md) |
| SPEC-0199 | archive | [0199-multifile-native-lowering.md](0199-multifile-native-lowering.md) |
| SPEC-0201 | archive | [0201-instance-receiver-mode-parser.md](0201-instance-receiver-mode-parser.md) |
| SPEC-0202 | archive | [0202-nullable-when-flow-facts.md](0202-nullable-when-flow-facts.md) |
| SPEC-0203 | archive | [0203-nullable-when-ownership.md](0203-nullable-when-ownership.md) |
| SPEC-0204 | archive | [0204-pointer-nullable-when-lowering.md](0204-pointer-nullable-when-lowering.md) |
| SPEC-0205 | archive | [0205-non-null-assertion-facts.md](0205-non-null-assertion-facts.md) |
| SPEC-0206 | archive | [0206-non-null-assertion-ownership.md](0206-non-null-assertion-ownership.md) |
| SPEC-0207 | archive | [0207-pointer-non-null-assertion-lowering.md](0207-pointer-non-null-assertion-lowering.md) |
| SPEC-0208 | archive | [0208-constant-materialization-ownership.md](0208-constant-materialization-ownership.md) |
| SPEC-0209 | archive | [0209-associated-constant-lowering.md](0209-associated-constant-lowering.md) |
| SPEC-0210 | archive | [0210-multifile-associated-constants.md](0210-multifile-associated-constants.md) |
| SPEC-0211 | archive | [0211-sequential-iteration-ownership.md](0211-sequential-iteration-ownership.md) |
| SPEC-0212 | archive | [0212-borrowed-sequential-iteration-ssa.md](0212-borrowed-sequential-iteration-ssa.md) |
| SPEC-0213 | archive | [0213-trailing-lambda-call-parser.md](0213-trailing-lambda-call-parser.md) |
| SPEC-0214 | archive | [0214-implicit-it-lambda-parameter.md](0214-implicit-it-lambda-parameter.md) |
| SPEC-0215 | archive | [0215-lambda-body-result-drop-facts.md](0215-lambda-body-result-drop-facts.md) |
| SPEC-0216 | archive | [0216-control-result-drop-facts.md](0216-control-result-drop-facts.md) |
| SPEC-0217 | archive | [0217-lambda-value-parameter-drop-facts.md](0217-lambda-value-parameter-drop-facts.md) |
| SPEC-0218 | archive | [0218-compilation-unit-assignment-facts.md](0218-compilation-unit-assignment-facts.md) |
| SPEC-0219 | archive | [0219-compilation-unit-runtime-field-layout-facts.md](0219-compilation-unit-runtime-field-layout-facts.md) |
| SPEC-0220 | archive | [0220-compilation-unit-pointer-nullable-storage-lowering.md](0220-compilation-unit-pointer-nullable-storage-lowering.md) |
| SPEC-0221 | archive | [0221-move-only-empty-enum-case-lowering.md](0221-move-only-empty-enum-case-lowering.md) |
| SPEC-0222 | archive | [0222-static-self-value-delivery-facts.md](0222-static-self-value-delivery-facts.md) |
| SPEC-0223 | archive | [0223-static-self-value-delivery-lowering.md](0223-static-self-value-delivery-lowering.md) |
| SPEC-0224 | archive | [0224-dependent-inherited-owner-recipes.md](0224-dependent-inherited-owner-recipes.md) |
| SPEC-0225 | archive | [0225-parameter-growing-runtime-type-cycles.md](0225-parameter-growing-runtime-type-cycles.md) |
| SPEC-0226 | archive | [0226-unit-constant-materialization-ownership.md](0226-unit-constant-materialization-ownership.md) |
| SPEC-0227 | archive | [0227-unit-constant-native-lowering.md](0227-unit-constant-native-lowering.md) |
| SPEC-0228 | archive | [0228-linux-x86-64-native-host.md](0228-linux-x86-64-native-host.md) |
| SPEC-0229 | archive | [0229-extended-numeric-literal-values.md](0229-extended-numeric-literal-values.md) |
| SPEC-0230 | archive | [0230-recursive-boxed-enum-native.md](0230-recursive-boxed-enum-native.md) |
| SPEC-0231 | archive | [0231-contextual-type-ref-trials.md](0231-contextual-type-ref-trials.md) |
| SPEC-0232 | archive | [0232-ownership-primitive-type-facts.md](0232-ownership-primitive-type-facts.md) |
| SPEC-0233 | archive | [0233-parser-compiler-contracts.md](0233-parser-compiler-contracts.md) |
| SPEC-0234 | archive | [0234-block-newline-continuation.md](0234-block-newline-continuation.md) |
| SPEC-0235 | archive | [0235-approved-language-rules.md](0235-approved-language-rules.md) |
| SPEC-0236 | archive | [0236-explicit-string-clone.md](0236-explicit-string-clone.md) |
| SPEC-0237 | archive | [0237-local-integration.md](0237-local-integration.md) |
| SPEC-0238 | archive | [0238-guide-litmus-gate.md](0238-guide-litmus-gate.md) |
| SPEC-0239 | archive | [0239-linux-ci-gates.md](0239-linux-ci-gates.md) |
| SPEC-0240 | archive | [0240-integer-bitwise-execution.md](0240-integer-bitwise-execution.md) |
| SPEC-0241 | archive | [0241-return-control-operands.md](0241-return-control-operands.md) |
| SPEC-0242 | archive | [0242-automatic-borrow-call-migration.md](0242-automatic-borrow-call-migration.md) |
| SPEC-0243 | archive | [0243-receiver-two-phase-borrows.md](0243-receiver-two-phase-borrows.md) |
| SPEC-0244 | archive | [0244-root-ownership-primitives.md](0244-root-ownership-primitives.md) |
| SPEC-0245 | archive | [0245-resource-deinit.md](0245-resource-deinit.md) |
| SPEC-0246 | archive | [0246-direct-field-replace.md](0246-direct-field-replace.md) |
| SPEC-0247 | archive | [0247-multifile-baseline.md](0247-multifile-baseline.md) |
| SPEC-0248 | archive | [0248-unit-container-storage.md](0248-unit-container-storage.md) |
| SPEC-0249 | archive | [0249-owned-unit-borrowed-handoff.md](0249-owned-unit-borrowed-handoff.md) |
| SPEC-0250 | archive | [0250-unit-name-snapshot.md](0250-unit-name-snapshot.md) |
| SPEC-0251 | archive | [0251-lsp-unit-name-snapshot.md](0251-lsp-unit-name-snapshot.md) |
| SPEC-0252 | archive | [0252-basic-unit-ownership-driver.md](0252-basic-unit-ownership-driver.md) |
| SPEC-0253 | archive | [0253-single-file-analysis-facade.md](0253-single-file-analysis-facade.md) |
| SPEC-0254 | archive | [0254-const-owned-unit-borrowed-handoff.md](0254-const-owned-unit-borrowed-handoff.md) |
| SPEC-0255 | archive | [0255-neutral-lowering-support.md](0255-neutral-lowering-support.md) |
| SPEC-0256 | archive | [0256-current-tutorial.md](0256-current-tutorial.md) |
| SPEC-0257 | archive | [0257-bounded-integration-composition.md](0257-bounded-integration-composition.md) |
| SPEC-0258 | archive | [0258-direct-workspace-dependencies.md](0258-direct-workspace-dependencies.md) |
| SPEC-0259 | archive | [0259-recoverable-llvm-emission.md](0259-recoverable-llvm-emission.md) |
| SPEC-0260 | archive | [0260-shared-unit-source-query.md](0260-shared-unit-source-query.md) |
| SPEC-0261 | archive | [0261-finite-iteration-fact-validation.md](0261-finite-iteration-fact-validation.md) |
| SPEC-0262 | archive | [0262-current-tutorial-plan-coverage.md](0262-current-tutorial-plan-coverage.md) |
| SPEC-0263 | archive | [0263-unit-field-mutability.md](0263-unit-field-mutability.md) |
| SPEC-0264 | archive | [0264-unit-direct-field-borrow.md](0264-unit-direct-field-borrow.md) |
| SPEC-0265 | archive | [0265-unit-iteration-facts.md](0265-unit-iteration-facts.md) |
| SPEC-0266 | archive | [0266-native-sanitizer-wiring.md](0266-native-sanitizer-wiring.md) |
| SPEC-0267 | archive | [0267-editor-corpus-gate.md](0267-editor-corpus-gate.md) |
| SPEC-0268 | archive | [0268-unit-iteration-native.md](0268-unit-iteration-native.md) |
| SPEC-0269 | archive | [0269-generated-resource-programs.md](0269-generated-resource-programs.md) |
| SPEC-0270 | archive | [0270-local-owner-binding-transfer.md](0270-local-owner-binding-transfer.md) |
| SPEC-0271 | archive | [0271-tour-combination-coverage.md](0271-tour-combination-coverage.md) |
| SPEC-0272 | archive | [0272-preview-candidate-package.md](0272-preview-candidate-package.md) |
| SPEC-0273 | archive | [0273-control-body-resource-cleanup.md](0273-control-body-resource-cleanup.md) |
| SPEC-0274 | archive | [0274-argv-word-frequency.md](0274-argv-word-frequency.md) |
| SPEC-0275 | archive | [0275-unit-generic-container-signatures.md](0275-unit-generic-container-signatures.md) |
| SPEC-0276 | archive | [0276-unit-generic-body-type-normalization.md](0276-unit-generic-body-type-normalization.md) |
| SPEC-0277 | archive | [0277-p2-evidence-test-alignment.md](0277-p2-evidence-test-alignment.md) |
| SPEC-0278 | archive | [0278-borrowed-closure-escape-verification.md](0278-borrowed-closure-escape-verification.md) |
| SPEC-0279 | archive | [0279-runtime-length-container-native.md](0279-runtime-length-container-native.md) |
| SPEC-0280 | archive | [0280-mutable-list-add.md](0280-mutable-list-add.md) |
| SPEC-0281 | archive | [0281-mutable-list-clear.md](0281-mutable-list-clear.md) |
| SPEC-0282 | archive | [0282-mutable-list-remove-at.md](0282-mutable-list-remove-at.md) |
| SPEC-0283 | archive | [0283-mutable-list-remove-last.md](0283-mutable-list-remove-last.md) |
| SPEC-0284 | archive | [0284-mutable-list-remove-first.md](0284-mutable-list-remove-first.md) |
| SPEC-0285 | archive | [0285-mutable-list-insert-at.md](0285-mutable-list-insert-at.md) |
| SPEC-0286 | archive | [0286-unit-local-destructuring.md](0286-unit-local-destructuring.md) |
| SPEC-0287 | archive | [0287-m2b-and-map-type-system.md](0287-m2b-and-map-type-system.md) |
| SPEC-0288 | archive | [0288-map-native-execution.md](0288-map-native-execution.md) |
| SPEC-0289 | archive | [0289-n1a-range-carrier.md](0289-n1a-range-carrier.md) |
| SPEC-0290 | archive | [0290-pr69-regression-repair.md](0290-pr69-regression-repair.md) |
| SPEC-0291 | archive | [0291-readonly-map-construction.md](0291-readonly-map-construction.md) |
| SPEC-0293 | archive | [0293-pr-code-ci-reuse.md](0293-pr-code-ci-reuse.md) |
| SPEC-0294 | archive | [0294-map-put-control-exit.md](0294-map-put-control-exit.md) |
| SPEC-0295 | archive | [0295-map-argv-word-frequency.md](0295-map-argv-word-frequency.md) |
| SPEC-0296 | archive | [0296-owned-null-comparison-cleanup.md](0296-owned-null-comparison-cleanup.md) |
| SPEC-0297 | archive | [0297-map-key-return-cleanup.md](0297-map-key-return-cleanup.md) |
| SPEC-0298 | archive | [0298-range-binding-local-control-flow.md](0298-range-binding-local-control-flow.md) |
| SPEC-0299 | archive | [0299-owned-map-result-borrow.md](0299-owned-map-result-borrow.md) |
| SPEC-0300 | archive | [0300-single-map-loop-owner-carry.md](0300-single-map-loop-owner-carry.md) |
| SPEC-0302 | archive | [0302-evidence-retention.md](0302-evidence-retention.md) |
| SPEC-0303 | archive | [0303-development-document-ownership.md](0303-development-document-ownership.md) |
| SPEC-0304 | archive | [0304-spec-archive-inventory.md](0304-spec-archive-inventory.md) |
| SPEC-0305 | archive | [0305-multi-parameter-borrow-result.md](0305-multi-parameter-borrow-result.md) |
| SPEC-0306 | archive | [0306-mixed-value-borrow-result.md](0306-mixed-value-borrow-result.md) |
| SPEC-0307 | archive | [0307-synchronous-borrow-result-arguments.md](0307-synchronous-borrow-result-arguments.md) |
| SPEC-0308 | archive | [0308-generic-string-consumer-regression.md](0308-generic-string-consumer-regression.md) |
| SPEC-0309 | archive | [0309-borrow-value-class-fields.md](0309-borrow-value-class-fields.md) |
| SPEC-0310 | archive | [0310-single-map-conditional-break.md](0310-single-map-conditional-break.md) |
| SPEC-0311 | archive | [0311-single-map-conditional-continue.md](0311-single-map-conditional-continue.md) |
| SPEC-0312 | archive | [0312-owned-source-conditional-continue.md](0312-owned-source-conditional-continue.md) |
| SPEC-0313 | archive | [0313-single-map-conditional-return.md](0313-single-map-conditional-return.md) |
| SPEC-0314 | archive | [0314-owned-source-conditional-return.md](0314-owned-source-conditional-return.md) |
| SPEC-0315 | archive | [0315-range-int-comparisons.md](0315-range-int-comparisons.md) |
| SPEC-0316 | archive | [0316-single-readonly-value-methods.md](0316-single-readonly-value-methods.md) |
| SPEC-0317 | archive | [0317-range-normal-short-circuit.md](0317-range-normal-short-circuit.md) |
| SPEC-0318 | archive | [0318-map-return-operand-last-use.md](0318-map-return-operand-last-use.md) |
| SPEC-0319 | archive | [0319-final-type-admission-diagnostics.md](0319-final-type-admission-diagnostics.md) |
| SPEC-0320 | archive | [0320-enum-case-borrow-categories.md](0320-enum-case-borrow-categories.md) |
| SPEC-0321 | archive | [0321-mutable-list-element-delivery.md](0321-mutable-list-element-delivery.md) |
| SPEC-0322 | archive | [0322-preview-libxml2-host-compatibility.md](0322-preview-libxml2-host-compatibility.md) |
| SPEC-0323 | archive | [0323-final-admission-static-recovery.md](0323-final-admission-static-recovery.md) |
| SPEC-0324 | archive | [0324-final-admission-user-messages.md](0324-final-admission-user-messages.md) |
| SPEC-0325 | archive | [0325-simple-variable-assignment-types.md](0325-simple-variable-assignment-types.md) |
| SPEC-0326 | archive | [0326-closed-control-branch-join.md](0326-closed-control-branch-join.md) |
| SPEC-0327 | archive | [0327-checked-integer-conversions.md](0327-checked-integer-conversions.md) |
| SPEC-0328 | archive | [0328-integer-range-values.md](0328-integer-range-values.md) |
| SPEC-0329 | archive | [0329-integer-range-iteration.md](0329-integer-range-iteration.md) |
| SPEC-0330 | archive | [0330-while-conservative-flow.md](0330-while-conservative-flow.md) |
| SPEC-0331 | archive | [0331-map-borrowed-iteration.md](0331-map-borrowed-iteration.md) |
| SPEC-0332 | archive | [0332-rc-nullable-while-regression.md](0332-rc-nullable-while-regression.md) |
| SPEC-0333 | archive | [0333-static-map-callers.md](0333-static-map-callers.md) |
| SPEC-0342 | archive | [0342-companion-block-syntax.md](0342-companion-block-syntax.md) |
| SPEC-0343 | archive | [0343-top-level-const-only.md](0343-top-level-const-only.md) |
| SPEC-0344 | archive | [0344-site-content-sync.md](0344-site-content-sync.md) |
| SPEC-0345 | archive | [0345-preview-version-manager.md](0345-preview-version-manager.md) |
| SPEC-0346 | archive | [0346-textmate-contexts.md](0346-textmate-contexts.md) |
| SPEC-0347 | archive | [0347-local-kovenlings.md](0347-local-kovenlings.md) |
| SPEC-0348 | archive | [0348-api-documentation.md](0348-api-documentation.md) |
| SPEC-0349 | archive | [0349-builtin-result-and-check.md](0349-builtin-result-and-check.md) |
| SPEC-0350 | archive | [0350-ownership-refinement-nullable-pilot.md](0350-ownership-refinement-nullable-pilot.md) |
| SPEC-0351 | archive | [0351-llvm-install-bounds.md](0351-llvm-install-bounds.md) |
| SPEC-0352 | archive | [0352-source-set-export.md](0352-source-set-export.md) |
| SPEC-0353 | archive | [0353-lsp-formatting.md](0353-lsp-formatting.md) |
| SPEC-0354 | archive | [0354-conformance-corpus.md](0354-conformance-corpus.md) |
| SPEC-0355 | archive | [0355-abort-output.md](0355-abort-output.md) |
| SPEC-0356 | archive | [0356-refine-when-family.md](0356-refine-when-family.md) |
| SPEC-0357 | archive | [0357-string-when-ownership-facts.md](0357-string-when-ownership-facts.md) |
| SPEC-0358 | archive | [0358-refine-assignment-inout.md](0358-refine-assignment-inout.md) |
| SPEC-0359 | archive | [0359-refine-rc.md](0359-refine-rc.md) |
| SPEC-0360 | archive | [0360-string-when-refinement.md](0360-string-when-refinement.md) |
| SPEC-0361 | archive | [0361-refine-generic-value-class.md](0361-refine-generic-value-class.md) |
| SPEC-0362 | archive | [0362-refine-pending-arguments.md](0362-refine-pending-arguments.md) |
| SPEC-0363 | archive | [0363-closure-scope-escape.md](0363-closure-scope-escape.md) |
| SPEC-0364 | archive | [0364-refine-closures.md](0364-refine-closures.md) |
| SPEC-0365 | archive | [0365-closure-return-facts.md](0365-closure-return-facts.md) |
| SPEC-0366 | archive | [0366-text-io-guide.md](0366-text-io-guide.md) |
| SPEC-0367 | archive | [0367-string-length-invariant.md](0367-string-length-invariant.md) |
| SPEC-0368 | archive | [0368-text-byte-foundation.md](0368-text-byte-foundation.md) |
| SPEC-0369 | archive | [0369-final-debug-artifacts.md](0369-final-debug-artifacts.md) |
| SPEC-0370 | archive | [0370-refine-lambda-bodies.md](0370-refine-lambda-bodies.md) |
| SPEC-0371 | archive | [0371-refine-integer-range-text.md](0371-refine-integer-range-text.md) |
| SPEC-0372 | archive | [0372-refine-generic-class-enum.md](0372-refine-generic-class-enum.md) |
| SPEC-0373 | archive | [0373-refine-destructuring-range-for.md](0373-refine-destructuring-range-for.md) |
| SPEC-0374 | archive | [0374-refine-ownership-primitives-const.md](0374-refine-ownership-primitives-const.md) |
| SPEC-0375 | archive | [0375-refine-sequential-containers.md](0375-refine-sequential-containers.md) |
| SPEC-0376 | archive | [0376-refine-container-for-generate.md](0376-refine-container-for-generate.md) |
| SPEC-0377 | archive | [0377-refine-box-map.md](0377-refine-box-map.md) |
| SPEC-0378 | archive | [0378-refine-class-fields-rc-and-null-views.md](0378-refine-class-fields-rc-and-null-views.md) |
| SPEC-0379 | archive | [0379-refine-reassignment-and-move-enum-when.md](0379-refine-reassignment-and-move-enum-when.md) |
| SPEC-0380 | archive | [0380-refine-deinit-nested-fields-and-box-payloads.md](0380-refine-deinit-nested-fields-and-box-payloads.md) |
| SPEC-0381 | archive | [0381-refine-default-routing-and-legacy-retirement.md](0381-refine-default-routing-and-legacy-retirement.md) |
| SPEC-0382 | archive | [0382-refine-map-ops-and-primitive-retirement.md](0382-refine-map-ops-and-primitive-retirement.md) |
| SPEC-0383 | archive | [0383-refine-final-legacy-retirement.md](0383-refine-final-legacy-retirement.md) |
| SPEC-0384 | archive | [0384-refine-legacy-module-retirement.md](0384-refine-legacy-module-retirement.md) |
| SPEC-0385 | archive | [0385-refine-deinit-borrow-heap-nullable-if-string-field-retirement.md](0385-refine-deinit-borrow-heap-nullable-if-string-field-retirement.md) |
| SPEC-0386 | archive | [0386-refine-inout-delegation-object-destructuring-retirement.md](0386-refine-inout-delegation-object-destructuring-retirement.md) |
| SPEC-0387 | archive | [0387-refine-string-clone-box-value-field-when-retirement.md](0387-refine-string-clone-box-value-field-when-retirement.md) |
| SPEC-0388 | archive | [0388-refine-numeric-for-runtime-container-map-get-consume-retirement.md](0388-refine-numeric-for-runtime-container-map-get-consume-retirement.md) |
| SPEC-0389 | archive | [0389-refine-known-function-shared-capture-container-element-retirement.md](0389-refine-known-function-shared-capture-container-element-retirement.md) |
| SPEC-0390 | archive | [0390-prebuilt-ci-toolchain.md](0390-prebuilt-ci-toolchain.md) |
| SPEC-0391 | archive | [0391-codegen-test-diagnostics.md](0391-codegen-test-diagnostics.md) |
| SPEC-0392 | archive | [0392-compiler-layered-review.md](0392-compiler-layered-review.md) |
| SPEC-0393 | archive | [0393-refine-range-borrow-result-rc-closure-retirement.md](0393-refine-range-borrow-result-rc-closure-retirement.md) |
| SPEC-0394 | archive | [0394-refine-string-clone-retirement.md](0394-refine-string-clone-retirement.md) |
| SPEC-0395 | archive | [0395-refine-nullable-while-retirement.md](0395-refine-nullable-while-retirement.md) |
| SPEC-0396 | archive | [0396-refine-map-iteration-retirement.md](0396-refine-map-iteration-retirement.md) |
| SPEC-0397 | archive | [0397-refine-nullable-map-and-closure-retirement.md](0397-refine-nullable-map-and-closure-retirement.md) |
| SPEC-0398 | archive | [0398-refine-nullable-string-and-field-if-retirement.md](0398-refine-nullable-string-and-field-if-retirement.md) |
| SPEC-0399 | archive | [0399-refine-heap-nullable-if-and-compatibility-retirement.md](0399-refine-heap-nullable-if-and-compatibility-retirement.md) |
| SPEC-0400 | archive | [0400-refine-unit-lower-dead-carrier-retirement.md](0400-refine-unit-lower-dead-carrier-retirement.md) |
| SPEC-0401 | archive | [0401-refine-unit-lower-rc-if-and-field-root-retirement.md](0401-refine-unit-lower-rc-if-and-field-root-retirement.md) |
| SPEC-0402 | archive | [0402-refine-unit-lower-shell-modules-and-iteration-state-retirement.md](0402-refine-unit-lower-shell-modules-and-iteration-state-retirement.md) |
| SPEC-0403 | archive | [0403-refine-unit-lower-dead-fields-and-provider-retirement.md](0403-refine-unit-lower-dead-fields-and-provider-retirement.md) |
| SPEC-0404 | archive | [0404-refine-unit-lower-shell-modules-and-duplicate-helpers-retirement.md](0404-refine-unit-lower-shell-modules-and-duplicate-helpers-retirement.md) |
| SPEC-0405 | archive | [0405-refine-dead-helpers-and-test-entry-gates-retirement.md](0405-refine-dead-helpers-and-test-entry-gates-retirement.md) |
| SPEC-0406 | archive | [0406-refine-unit-lower-shell-modules-and-operator-helpers-retirement.md](0406-refine-unit-lower-shell-modules-and-operator-helpers-retirement.md) |
| SPEC-0407 | archive | [0407-refine-unit-lower-deinit-cfg-and-support-helpers-retirement.md](0407-refine-unit-lower-deinit-cfg-and-support-helpers-retirement.md) |
| SPEC-0408 | archive | [0408-refine-ssa-type-query-shells-and-null-literal-helpers-retirement.md](0408-refine-ssa-type-query-shells-and-null-literal-helpers-retirement.md) |
| SPEC-0409 | archive | [0409-refine-deinit-and-build-receipt-shells-retirement.md](0409-refine-deinit-and-build-receipt-shells-retirement.md) |
| SPEC-0410 | archive | [0410-refine-delegated-receiver-and-build-subset-shells-retirement.md](0410-refine-delegated-receiver-and-build-subset-shells-retirement.md) |
| SPEC-0411 | archive | [0411-refine-ssa-integer-range-unit-lower-and-bounded-route-shells-retirement.md](0411-refine-ssa-integer-range-unit-lower-and-bounded-route-shells-retirement.md) |
| SPEC-0412 | archive | [0412-refine-render-verify-and-map-frontend-shells-retirement.md](0412-refine-render-verify-and-map-frontend-shells-retirement.md) |
| SPEC-0413 | archive | [0413-refine-verify-operation-ownership-and-content-flow-shells-retirement.md](0413-refine-verify-operation-ownership-and-content-flow-shells-retirement.md) |
| SPEC-0414 | archive | [0414-refine-model-constant-and-lower-frontend-shells-retirement.md](0414-refine-model-constant-and-lower-frontend-shells-retirement.md) |
| SPEC-0415 | archive | [0415-refine-lower-frontend-map-iteration-and-field-borrow-shells-retirement.md](0415-refine-lower-frontend-map-iteration-and-field-borrow-shells-retirement.md) |
| SPEC-0416 | archive | [0416-refine-lowering-support-map-source-and-iteration-shells-retirement.md](0416-refine-lowering-support-map-source-and-iteration-shells-retirement.md) |
| SPEC-0417 | archive | [0417-refine-verify-render-and-build-shells-retirement.md](0417-refine-verify-render-and-build-shells-retirement.md) |
| SPEC-0418 | archive | [0418-refine-receipt-subset-and-frontend-shells-retirement.md](0418-refine-receipt-subset-and-frontend-shells-retirement.md) |
| SPEC-0419 | archive | [0419-refine-lower-frontend-and-map-iteration-shells-retirement.md](0419-refine-lower-frontend-and-map-iteration-shells-retirement.md) |
| SPEC-0420 | archive | [0420-refine-support-verify-receipt-and-drops-shells-retirement.md](0420-refine-support-verify-receipt-and-drops-shells-retirement.md) |
| SPEC-0421 | archive | [0421-refine-unit-lower-map-source-and-iteration-shells-retirement.md](0421-refine-unit-lower-map-source-and-iteration-shells-retirement.md) |
| SPEC-0422 | archive | [0422-refine-emit-verify-instances-and-closure-shells-retirement.md](0422-refine-emit-verify-instances-and-closure-shells-retirement.md) |
| SPEC-0423 | archive | [0423-map-iteration-refine-build-unit-plan-and-nullable-shells-retirement.md](0423-map-iteration-refine-build-unit-plan-and-nullable-shells-retirement.md) |
| SPEC-0424 | archive | [0424-borrow-result-orchestrate-nullable-cleanup-and-frontend-shells-retirement.md](0424-borrow-result-orchestrate-nullable-cleanup-and-frontend-shells-retirement.md) |
| SPEC-0425 | archive | [0425-nullable-if-map-iteration-outer-while-unit-lower-and-refine-shells-retirement.md](0425-nullable-if-map-iteration-outer-while-unit-lower-and-refine-shells-retirement.md) |
| SPEC-0426 | archive | [0426-unit-lower-map-iteration-map-consume-container-and-unit-plan-shells-retirement.md](0426-unit-lower-map-iteration-map-consume-container-and-unit-plan-shells-retirement.md) |
| SPEC-0427 | archive | [0427-map-iteration-nullable-borrowed-cleanup-refine-and-frontend-shells-retirement.md](0427-map-iteration-nullable-borrowed-cleanup-refine-and-frontend-shells-retirement.md) |
| SPEC-0428 | archive | [0428-model-render-verify-provider-refine-and-frontend-shells-retirement.md](0428-model-render-verify-provider-refine-and-frontend-shells-retirement.md) |
| SPEC-0429 | archive | [0429-map-iteration-closure-verify-map-source-and-unit-lower-shells-retirement.md](0429-map-iteration-closure-verify-map-source-and-unit-lower-shells-retirement.md) |
| SPEC-0430 | archive | [0430-outer-borrowed-unit-lower-verify-operation-and-frontend-shells-retirement.md](0430-outer-borrowed-unit-lower-verify-operation-and-frontend-shells-retirement.md) |
| SPEC-0431 | archive | [0431-loop-control-field-replace-range-identity-nullable-nominal-and-borrow-shells-retirement.md](0431-loop-control-field-replace-range-identity-nullable-nominal-and-borrow-shells-retirement.md) |
| SPEC-0432 | archive | [0432-source-owner-local-storage-string-clone-checkpoint-carrier-facts-and-closure-tests-shells-retirement.md](0432-source-owner-local-storage-string-clone-checkpoint-carrier-facts-and-closure-tests-shells-retirement.md) |
| SPEC-0433 | archive | [0433-refine-receipt-ci-tests-verify-closure-escape-and-verify-operation-map-tests-shells-retirement.md](0433-refine-receipt-ci-tests-verify-closure-escape-and-verify-operation-map-tests-shells-retirement.md) |
| SPEC-0434 | archive | [0434-verify-operation-verify-ownership-and-unit-lower-closure-tests-shells-retirement.md](0434-verify-operation-verify-ownership-and-unit-lower-closure-tests-shells-retirement.md) |
| SPEC-0435 | archive | [0435-unit-lower-result-tests-lower-frontend-guard-and-instances-tests-shells-retirement.md](0435-unit-lower-result-tests-lower-frontend-guard-and-instances-tests-shells-retirement.md) |
| SPEC-0436 | archive | [0436-unit-lower-borrow-orchestrate-field-verify-root-exchange-and-frontend-tests-shells-retirement.md](0436-unit-lower-borrow-orchestrate-field-verify-root-exchange-and-frontend-tests-shells-retirement.md) |
| SPEC-0437 | archive | [0437-lambda-preflight-outer-while-guard-key-return-conditional-facts-ownership-primitive-local-carrier-and-source-closure-shells-retirement.md](0437-lambda-preflight-outer-while-guard-key-return-conditional-facts-ownership-primitive-local-carrier-and-source-closure-shells-retirement.md) |
| SPEC-0438 | archive | [0438-outer-borrowed-while-handoff-exits-carrier-borrowed-cleanup-formed-temporary-and-presence-source-shells-retirement.md](0438-outer-borrowed-while-handoff-exits-carrier-borrowed-cleanup-formed-temporary-and-presence-source-shells-retirement.md) |
| SPEC-0439 | archive | [0439-numeric-iteration-map-consume-map-iteration-resource-verify-source-and-presence-identity-shells-retirement.md](0439-numeric-iteration-map-consume-map-iteration-resource-verify-source-and-presence-identity-shells-retirement.md) |
| SPEC-0440 | archive | [0440-rc-nullable-while-queries-same-guard-loop-control-and-instances-shells-retirement.md](0440-rc-nullable-while-queries-same-guard-loop-control-and-instances-shells-retirement.md) |
| SPEC-0441 | archive | [0441-container-lowering-and-remaining-lower-frontend-shells-retirement.md](0441-container-lowering-and-remaining-lower-frontend-shells-retirement.md) |
| SPEC-0442 | archive | [0442-range-container-unit-plan-borrowed-generate-and-source-forms-shells-retirement.md](0442-range-container-unit-plan-borrowed-generate-and-source-forms-shells-retirement.md) |
| SPEC-0443 | archive | [0443-owned-source-return-range-short-circuit-local-arguments-nested-and-temporary-exits-shells-retirement.md](0443-owned-source-return-range-short-circuit-local-arguments-nested-and-temporary-exits-shells-retirement.md) |
| SPEC-0444 | archive | [0444-loan-observer-receiver-named-temporary-and-finite-literal-tests-shells-retirement.md](0444-loan-observer-receiver-named-temporary-and-finite-literal-tests-shells-retirement.md) |
| SPEC-0445 | archive | [0445-temporary-loan-binding-parent-child-products-and-range-view-source-tests-shells-retirement.md](0445-temporary-loan-binding-parent-child-products-and-range-view-source-tests-shells-retirement.md) |
| SPEC-0446 | archive | [0446-range-local-control-assertions-support-comparison-boundary-and-receiver-shells-retirement.md](0446-range-local-control-assertions-support-comparison-boundary-and-receiver-shells-retirement.md) |
| SPEC-0447 | archive | [0447-unit-lower-receiver-sequential-for-nullable-unit-enum-and-entry-contract-tests-shells-retirement.md](0447-unit-lower-receiver-sequential-for-nullable-unit-enum-and-entry-contract-tests-shells-retirement.md) |
| SPEC-0448 | archive | [0448-map-provider-exits-pipeline-leaf-tests-batch-retirement.md](0448-map-provider-exits-pipeline-leaf-tests-batch-retirement.md) |
| SPEC-0449 | archive | [0449-remaining-test-domains-leaf-shells-batch-retirement.md](0449-remaining-test-domains-leaf-shells-batch-retirement.md) |
| SPEC-0450 | archive | [0450-next-layer-leaf-and-sibling-shells-batch-retirement.md](0450-next-layer-leaf-and-sibling-shells-batch-retirement.md) |
| SPEC-0451 | archive | [0451-cross-parent-leaf-test-shells-batch-retirement.md](0451-cross-parent-leaf-test-shells-batch-retirement.md) |
| SPEC-0452 | archive | [0452-lang-codegen-non-ssa-leaf-and-sibling-shells-batch-retirement.md](0452-lang-codegen-non-ssa-leaf-and-sibling-shells-batch-retirement.md) |
| SPEC-0453 | archive | [0453-lang-codegen-remaining-leaf-and-llvm-shells-batch-retirement.md](0453-lang-codegen-remaining-leaf-and-llvm-shells-batch-retirement.md) |
| SPEC-0454 | archive | [0454-refine-untriggered-linear-scalars.md](0454-refine-untriggered-linear-scalars.md) |
| SPEC-0455 | archive | [0455-refine-owned-nullable-when.md](0455-refine-owned-nullable-when.md) |
| SPEC-0456 | archive | [0456-runtime-buffer-responsibility-and-size-debt.md](0456-runtime-buffer-responsibility-and-size-debt.md) |
| SPEC-0457 | archive | [0457-native-entry-tests-and-size-debt.md](0457-native-entry-tests-and-size-debt.md) |
| SPEC-0458 | archive | [0458-ssa-verifier-responsibility-and-size-debt.md](0458-ssa-verifier-responsibility-and-size-debt.md) |
| SPEC-0459 | archive | [0459-ssa-domain-tests-and-size-debt.md](0459-ssa-domain-tests-and-size-debt.md) |
| SPEC-0460 | archive | [0460-verifier-borrowed-call-and-place-tests.md](0460-verifier-borrowed-call-and-place-tests.md) |
| SPEC-0461 | archive | [0461-model-error-and-numeric-source-identity.md](0461-model-error-and-numeric-source-identity.md) |
| SPEC-0462 | archive | [0462-refine-call-and-control-merge-responsibility.md](0462-refine-call-and-control-merge-responsibility.md) |
| SPEC-0463 | archive | [0463-ownership-operation-and-lowering-domains.md](0463-ownership-operation-and-lowering-domains.md) |
| SPEC-0464 | archive | [0464-native-interface-and-receiver-test-domains.md](0464-native-interface-and-receiver-test-domains.md) |
| SPEC-0465 | archive | [0465-llvm-instruction-dispatch-families.md](0465-llvm-instruction-dispatch-families.md) |
| SPEC-0466 | archive | [0466-name-resolver-expression-domain.md](0466-name-resolver-expression-domain.md) |
| SPEC-0467 | archive | [0467-type-container-and-lambda-domains.md](0467-type-container-and-lambda-domains.md) |
| SPEC-0468 | archive | [0468-lexer-and-call-recovery-test-domains.md](0468-lexer-and-call-recovery-test-domains.md) |
| SPEC-0469 | archive | [0469-expression-and-resource-exchange-test-domains.md](0469-expression-and-resource-exchange-test-domains.md) |
| SPEC-0470 | archive | [0470-type-table-and-typed-file-domains.md](0470-type-table-and-typed-file-domains.md) |
| SPEC-0471 | archive | [0471-unit-signature-types-and-body-product.md](0471-unit-signature-types-and-body-product.md) |
| SPEC-0472 | archive | [0472-unit-canonical-delegation-and-ownership-product.md](0472-unit-canonical-delegation-and-ownership-product.md) |
| SPEC-0473 | archive | [0473-drop-expression-and-unit-place-access.md](0473-drop-expression-and-unit-place-access.md) |
| SPEC-0474 | archive | [0474-single-ownership-lifecycle-and-declarations.md](0474-single-ownership-lifecycle-and-declarations.md) |
| SPEC-0475 | archive | [0475-fixture-discovery-execution-and-contracts.md](0475-fixture-discovery-execution-and-contracts.md) |
| SPEC-0476 | archive | [0476-conditional-leaf-instance-replay-domain.md](0476-conditional-leaf-instance-replay-domain.md) |
| SPEC-0477 | archive | [0477-parser-formatter-difftest.md](0477-parser-formatter-difftest.md) |
| SPEC-0478 | archive | [0478-independent-block-difftest.md](0478-independent-block-difftest.md) |
| SPEC-0479 | archive | [0479-explicit-block-and-crossline-lambda.md](0479-explicit-block-and-crossline-lambda.md) |
| SPEC-0480 | archive | [0480-surface-syntax-incremental-gate.md](0480-surface-syntax-incremental-gate.md) |
| SPEC-0481 | archive | [0481-tree-sitter-difftest.md](0481-tree-sitter-difftest.md) |
| SPEC-0482 | archive | [0482-lexer-reference-difftest.md](0482-lexer-reference-difftest.md) |
| SPEC-0483 | archive | [0483-f3d-reference-difftest.md](0483-f3d-reference-difftest.md) |
| SPEC-0484 | archive | [0484-f3e-file-difftest.md](0484-f3e-file-difftest.md) |
| SPEC-0485 | archive | [0485-f3c-expression-difftest.md](0485-f3c-expression-difftest.md) |
| SPEC-0486 | archive | [0486-parser-observation-adapter.md](0486-parser-observation-adapter.md) |
| SPEC-0487 | archive | [0487-f4c-formatter-roundtrip-expansion.md](0487-f4c-formatter-roundtrip-expansion.md) |
| SPEC-0488 | archive | [0488-tree-sitter-drift-closure.md](0488-tree-sitter-drift-closure.md) |
| SPEC-0489 | archive | [0489-f2a-paired-paren-recovery-prototype.md](0489-f2a-paired-paren-recovery-prototype.md) |
| SPEC-0490 | archive | [0490-f6-angle-group-machine-proof.md](0490-f6-angle-group-machine-proof.md) |
| SPEC-0491 | archive | [0491-tree-sitter-remaining-drift-closure.md](0491-tree-sitter-remaining-drift-closure.md) |
| SPEC-0492 | archive | [0492-f6-ordinary-groups-machine-proof.md](0492-f6-ordinary-groups-machine-proof.md) |
| SPEC-0493 | archive | [0493-f4b-tree-sitter-difftest-ci.md](0493-f4b-tree-sitter-difftest-ci.md) |
| SPEC-0494 | archive | [0494-f5-syntax-gate-script.md](0494-f5-syntax-gate-script.md) |
| SPEC-0495 | archive | [0495-e2-two-source-ci-shadow-pilot.md](0495-e2-two-source-ci-shadow-pilot.md) |
| SPEC-0496 | archive | [0496-formal-e2-ci-gate-switch.md](0496-formal-e2-ci-gate-switch.md) |
| SPEC-0497 | archive | [0497-parallel-targeted-tests-ci.md](0497-parallel-targeted-tests-ci.md) |
| SPEC-0498 | archive | [0498-f6-group-owners-machine-proof.md](0498-f6-group-owners-machine-proof.md) |
| SPEC-0499 | archive | [0499-f6-adjacent-poison-machine-proof.md](0499-f6-adjacent-poison-machine-proof.md) |
| SPEC-0500 | archive | [0500-f6-pratt-precedence-machine-proof.md](0500-f6-pratt-precedence-machine-proof.md) |
| SPEC-0501 | archive | [0501-ts05-block-separator-closure.md](0501-ts05-block-separator-closure.md) |
| SPEC-0502 | archive | [0502-macos-limited-debug-ci.md](0502-macos-limited-debug-ci.md) |
| SPEC-0503 | archive | [0503-d10-and-scalar-multicore-ci-gate.md](0503-d10-and-scalar-multicore-ci-gate.md) |
| SPEC-0504 | archive | [0504-f5-syntax-gate-ci.md](0504-f5-syntax-gate-ci.md) |
| SPEC-0505 | archive | [0505-f6-lexeme-stream-machine-proof.md](0505-f6-lexeme-stream-machine-proof.md) |
| SPEC-0506 | archive | [0506-f6-diagnostic-anchor-machine-proof.md](0506-f6-diagnostic-anchor-machine-proof.md) |
| SPEC-0507 | archive | [0507-f6-strict-call-trial-machine-proof.md](0507-f6-strict-call-trial-machine-proof.md) |
| SPEC-0508 | archive | [0508-f6-stops-lattice-machine-proof.md](0508-f6-stops-lattice-machine-proof.md) |
| SPEC-0509 | archive | [0509-f6-lambda-trial-machine-proof.md](0509-f6-lambda-trial-machine-proof.md) |
| SPEC-0510 | archive | [0510-f6-lexical-owner-events-machine-proof.md](0510-f6-lexical-owner-events-machine-proof.md) |
| SPEC-0511 | archive | [0511-lsp-workspace-manifest-and-diagnostic-context.md](0511-lsp-workspace-manifest-and-diagnostic-context.md) |
| SPEC-0512 | archive | [0512-f6-when-boundary-machine-proof.md](0512-f6-when-boundary-machine-proof.md) |
| SPEC-0513 | archive | [0513-f6-supertypes-boundary-machine-proof.md](0513-f6-supertypes-boundary-machine-proof.md) |
| SPEC-0514 | archive | [0514-f6-block-boundary-machine-proof.md](0514-f6-block-boundary-machine-proof.md) |
| SPEC-0515 | archive | [0515-f6-postfix-boundary-machine-proof.md](0515-f6-postfix-boundary-machine-proof.md) |
| SPEC-0516 | archive | [0516-f6-file-modifiers-machine-proof.md](0516-f6-file-modifiers-machine-proof.md) |
| SPEC-0517 | archive | [0517-f6-destructuring-machine-proof.md](0517-f6-destructuring-machine-proof.md) |
| SPEC-0518 | archive | [0518-f6-type-ref-machine-proof.md](0518-f6-type-ref-machine-proof.md) |
| SPEC-0519 | archive | [0519-f6-lambda-body-machine-proof.md](0519-f6-lambda-body-machine-proof.md) |
| SPEC-0520 | archive | [0520-f6-borrow-result-and-head-machine-proof.md](0520-f6-borrow-result-and-head-machine-proof.md) |
| SPEC-0521 | archive | [0521-f6-declaration-machine-proof.md](0521-f6-declaration-machine-proof.md) |
| SPEC-0522 | archive | [0522-f6-operator-machine-proof.md](0522-f6-operator-machine-proof.md) |
| SPEC-0523 | archive | [0523-f6-expression-machine-proof.md](0523-f6-expression-machine-proof.md) |
| SPEC-0524 | archive | [0524-f6-class-machine-proof.md](0524-f6-class-machine-proof.md) |
| SPEC-0525 | archive | [0525-f6-core-machine-proof.md](0525-f6-core-machine-proof.md) |
| SPEC-0526 | archive | [0526-f6-boundary-machine-proof.md](0526-f6-boundary-machine-proof.md) |
| SPEC-0527 | archive | [0527-dwarf-local-variables-and-parameters.md](0527-dwarf-local-variables-and-parameters.md) |
| SPEC-0528 | archive | [0528-dwarf-string-variables.md](0528-dwarf-string-variables.md) |
| SPEC-0529 | archive | [0529-f6-when-compound-machine-proof.md](0529-f6-when-compound-machine-proof.md) |
| SPEC-0530 | archive | [0530-f6-declaration-recovery-machine-proof.md](0530-f6-declaration-recovery-machine-proof.md) |
| SPEC-0531 | archive | [0531-f6-lexer-modes-machine-proof.md](0531-f6-lexer-modes-machine-proof.md) |
| SPEC-0532 | archive | [0532-f6-lexer-numeric-words-machine-proof.md](0532-f6-lexer-numeric-words-machine-proof.md) |
| SPEC-0533 | archive | [0533-f6-source-index-machine-proof.md](0533-f6-source-index-machine-proof.md) |
| SPEC-0534 | archive | [0534-f6-formatting-machine-proof.md](0534-f6-formatting-machine-proof.md) |
| SPEC-0535 | archive | [0535-f6-diagnostic-machine-proof.md](0535-f6-diagnostic-machine-proof.md) |
| SPEC-0536 | archive | [0536-f6-name-resolution-machine-proof.md](0536-f6-name-resolution-machine-proof.md) |
| SPEC-0537 | archive | [0537-f6-argument-mapping-machine-proof.md](0537-f6-argument-mapping-machine-proof.md) |
| SPEC-0538 | archive | [0538-f6-literal-value-machine-proof.md](0538-f6-literal-value-machine-proof.md) |
| SPEC-0539 | archive | [0539-f6-capture-rules-machine-proof.md](0539-f6-capture-rules-machine-proof.md) |
| SPEC-0540 | archive | [0540-f6-integer-range-machine-proof.md](0540-f6-integer-range-machine-proof.md) |
| SPEC-0541 | archive | [0541-f6-constant-value-machine-proof.md](0541-f6-constant-value-machine-proof.md) |
| SPEC-0542 | archive | [0542-f6-place-overlap-machine-proof.md](0542-f6-place-overlap-machine-proof.md) |
| SPEC-0543 | archive | [0543-f6-borrow-return-machine-proof.md](0543-f6-borrow-return-machine-proof.md) |
| SPEC-0544 | archive | [0544-f6-loan-conflict-machine-proof.md](0544-f6-loan-conflict-machine-proof.md) |
| SPEC-0545 | archive | [0545-f6-expression-use-machine-proof.md](0545-f6-expression-use-machine-proof.md) |
| SPEC-0546 | archive | [0546-f6-source-authority-machine-proof.md](0546-f6-source-authority-machine-proof.md) |
| SPEC-0547 | archive | [0547-f6-flow-effects-machine-proof.md](0547-f6-flow-effects-machine-proof.md) |
| SPEC-0548 | archive | [0548-f6-nullable-when-machine-proof.md](0548-f6-nullable-when-machine-proof.md) |
| SPEC-0549 | archive | [0549-f6-when-prefix-jumps-machine-proof.md](0549-f6-when-prefix-jumps-machine-proof.md) |
| SPEC-0550 | archive | [0550-f6-result-source-machine-proof.md](0550-f6-result-source-machine-proof.md) |
| SPEC-0551 | archive | [0551-f6-handoff-gate-machine-proof.md](0551-f6-handoff-gate-machine-proof.md) |
| SPEC-0552 | archive | [0552-f6-constant-graph-machine-proof.md](0552-f6-constant-graph-machine-proof.md) |
| SPEC-0553 | archive | [0553-f6-loop-no-carry-machine-proof.md](0553-f6-loop-no-carry-machine-proof.md) |
| SPEC-0554 | archive | [0554-f6-borrow-last-use-machine-proof.md](0554-f6-borrow-last-use-machine-proof.md) |
| SPEC-0555 | archive | [0555-f6-element-index-machine-proof.md](0555-f6-element-index-machine-proof.md) |
| SPEC-0556 | archive | [0556-f6-extension-binding-machine-proof.md](0556-f6-extension-binding-machine-proof.md) |
| SPEC-0557 | archive | [0557-f6-final-admission-machine-proof.md](0557-f6-final-admission-machine-proof.md) |
| SPEC-0558 | archive | [0558-f6-display-completion-machine-proof.md](0558-f6-display-completion-machine-proof.md) |
| SPEC-0559 | archive | [0559-f6-range-type-uses-machine-proof.md](0559-f6-range-type-uses-machine-proof.md) |
| SPEC-0560 | archive | [0560-f6-unit-recovery-machine-proof.md](0560-f6-unit-recovery-machine-proof.md) |
| SPEC-0561 | archive | [0561-f6-canonical-table-machine-proof.md](0561-f6-canonical-table-machine-proof.md) |
| SPEC-0562 | archive | [0562-f6-cleanup-condition-machine-proof.md](0562-f6-cleanup-condition-machine-proof.md) |
| SPEC-0563 | archive | [0563-f6-callable-provenance-machine-proof.md](0563-f6-callable-provenance-machine-proof.md) |
| SPEC-0564 | archive | [0564-f6-constant-evaluation-machine-proof.md](0564-f6-constant-evaluation-machine-proof.md) |
| SPEC-0565 | archive | [0565-f6-map-iteration-machine-proof.md](0565-f6-map-iteration-machine-proof.md) |
| SPEC-0566 | archive | [0566-f6-declaration-index-machine-proof.md](0566-f6-declaration-index-machine-proof.md) |
| SPEC-0567 | archive | [0567-v1-release-evidence.md](0567-v1-release-evidence.md) |
| SPEC-0568 | archive | [0568-f6-lsp-semantic-tokens-machine-proof.md](0568-f6-lsp-semantic-tokens-machine-proof.md) |
| SPEC-0569 | archive | [0569-f6-lsp-rename-machine-proof.md](0569-f6-lsp-rename-machine-proof.md) |
| SPEC-0570 | archive | [0570-result-must-use.md](0570-result-must-use.md) |
| SPEC-0571 | archive | [0571-f6-lsp-signature-help-machine-proof.md](0571-f6-lsp-signature-help-machine-proof.md) |
| SPEC-0572 | archive | [0572-f6-lsp-workspace-manifest-machine-proof.md](0572-f6-lsp-workspace-manifest-machine-proof.md) |
| SPEC-0573 | archive | [0573-f6-lsp-source-set-machine-proof.md](0573-f6-lsp-source-set-machine-proof.md) |
| SPEC-0574 | archive | [0574-f6-lsp-symbols-machine-proof.md](0574-f6-lsp-symbols-machine-proof.md) |
| SPEC-0575 | archive | [0575-f6-lsp-scope-query-machine-proof.md](0575-f6-lsp-scope-query-machine-proof.md) |
| SPEC-0576 | archive | [0576-f6-lsp-code-actions-machine-proof.md](0576-f6-lsp-code-actions-machine-proof.md) |
| SPEC-0577 | archive | [0577-f6-lsp-position-adapter-machine-proof.md](0577-f6-lsp-position-adapter-machine-proof.md) |
| SPEC-0578 | archive | [0578-f6-lsp-diagnostic-adapter-machine-proof.md](0578-f6-lsp-diagnostic-adapter-machine-proof.md) |
| SPEC-0583 | archive | [0583-f6-cli-args-machine-proof.md](0583-f6-cli-args-machine-proof.md) |
| SPEC-0584 | archive | [0584-f6-cli-diagnostic-escape-machine-proof.md](0584-f6-cli-diagnostic-escape-machine-proof.md) |
| SPEC-0585 | archive | [0585-f6-cli-run-control-machine-proof.md](0585-f6-cli-run-control-machine-proof.md) |
| SPEC-0586 | archive | [0586-f6-cli-project-manifest-machine-proof.md](0586-f6-cli-project-manifest-machine-proof.md) |
| SPEC-0587 | archive | [0587-f6-cli-format-args-machine-proof.md](0587-f6-cli-format-args-machine-proof.md) |
| SPEC-0588 | archive | [0588-f6-cli-check-args-machine-proof.md](0588-f6-cli-check-args-machine-proof.md) |
| SPEC-0589 | archive | [0589-f6-cli-native-args-machine-proof.md](0589-f6-cli-native-args-machine-proof.md) |
| SPEC-0590 | archive | [0590-f6-cli-project-args-machine-proof.md](0590-f6-cli-project-args-machine-proof.md) |
| SPEC-0591 | archive | [0591-f6-cli-doc-source-set-machine-proof.md](0591-f6-cli-doc-source-set-machine-proof.md) |
| SPEC-0592 | archive | [0592-f6-lsp-definition-machine-proof.md](0592-f6-lsp-definition-machine-proof.md) |
| SPEC-0593 | archive | [0593-f6-lsp-navigation-extras-machine-proof.md](0593-f6-lsp-navigation-extras-machine-proof.md) |
| SPEC-0594 | archive | [0594-f6-lsp-ide-features-machine-proof.md](0594-f6-lsp-ide-features-machine-proof.md) |
| SPEC-0595 | archive | [0595-f6-lsp-completion-machine-proof.md](0595-f6-lsp-completion-machine-proof.md) |
| SPEC-0596 | archive | [0596-f6-lsp-unit-session-machine-proof.md](0596-f6-lsp-unit-session-machine-proof.md) |
| SPEC-0597 | archive | [0597-f6-lsp-server-machine-proof.md](0597-f6-lsp-server-machine-proof.md) |
| SPEC-0598 | archive | [0598-f6-cli-root-overlap-machine-proof.md](0598-f6-cli-root-overlap-machine-proof.md) |
| SPEC-0599 | archive | [0599-f6-cli-bootstrap-paths-machine-proof.md](0599-f6-cli-bootstrap-paths-machine-proof.md) |
| SPEC-0600 | archive | [0600-f6-cli-standard-root-machine-proof.md](0600-f6-cli-standard-root-machine-proof.md) |
| SPEC-0601 | archive | [0601-f6-cli-build-plan-args-machine-proof.md](0601-f6-cli-build-plan-args-machine-proof.md) |
| SPEC-0602 | archive | [0602-f6-cli-linker-outcome-machine-proof.md](0602-f6-cli-linker-outcome-machine-proof.md) |
| SPEC-0603 | archive | [0603-f6-cli-artifact-staging-machine-proof.md](0603-f6-cli-artifact-staging-machine-proof.md) |
| SPEC-0604 | archive | [0604-f6-cli-unit-entry-selection-machine-proof.md](0604-f6-cli-unit-entry-selection-machine-proof.md) |
| SPEC-0605 | archive | [0605-f6-cli-experimental-d10-machine-proof.md](0605-f6-cli-experimental-d10-machine-proof.md) |
| SPEC-0606 | archive | [0606-f6-cli-project-path-guard-machine-proof.md](0606-f6-cli-project-path-guard-machine-proof.md) |
| SPEC-0607 | archive | [0607-f6-cli-discovery-filter-machine-proof.md](0607-f6-cli-discovery-filter-machine-proof.md) |
| SPEC-0608 | archive | [0608-f6-cli-machine-diag-machine-proof.md](0608-f6-cli-machine-diag-machine-proof.md) |
| SPEC-0609 | archive | [0609-f6-cli-unit-intake-gate-machine-proof.md](0609-f6-cli-unit-intake-gate-machine-proof.md) |
| SPEC-0610 | archive | [0610-f6-cli-subcommand-dispatch-machine-proof.md](0610-f6-cli-subcommand-dispatch-machine-proof.md) |
| SPEC-0611 | archive | [0611-f6-cli-experimental-d10-split-machine-proof.md](0611-f6-cli-experimental-d10-split-machine-proof.md) |
| SPEC-0612 | archive | [0612-f6-cli-resource-intake-machine-proof.md](0612-f6-cli-resource-intake-machine-proof.md) |
| SPEC-0613 | archive | [0613-f6-cli-manifest-header-machine-proof.md](0613-f6-cli-manifest-header-machine-proof.md) |
| SPEC-0614 | archive | [0614-f6-cli-doc-param-mode-machine-proof.md](0614-f6-cli-doc-param-mode-machine-proof.md) |
| SPEC-0615 | archive | [0615-f6-cli-stderr-join-machine-proof.md](0615-f6-cli-stderr-join-machine-proof.md) |
| SPEC-0616 | archive | [0616-f6-cli-signal-exit-status-machine-proof.md](0616-f6-cli-signal-exit-status-machine-proof.md) |
| SPEC-0617 | archive | [0617-f6-cli-root-segment-guard-machine-proof.md](0617-f6-cli-root-segment-guard-machine-proof.md) |
| SPEC-0618 | archive | [0618-f6-cli-temp-dir-retry-machine-proof.md](0618-f6-cli-temp-dir-retry-machine-proof.md) |
| SPEC-0619 | archive | [0619-f6-cli-output-preflight-machine-proof.md](0619-f6-cli-output-preflight-machine-proof.md) |
| SPEC-0620 | archive | [0620-f6-cli-linker-driver-args-machine-proof.md](0620-f6-cli-linker-driver-args-machine-proof.md) |
| SPEC-0621 | archive | [0621-f6-cli-standard-register-retry-machine-proof.md](0621-f6-cli-standard-register-retry-machine-proof.md) |
| SPEC-0622 | archive | [0622-f6-cli-debug-bundle-machine-proof.md](0622-f6-cli-debug-bundle-machine-proof.md) |
| SPEC-0623 | archive | [0623-f6-cli-parent-dir-fallback-machine-proof.md](0623-f6-cli-parent-dir-fallback-machine-proof.md) |
| SPEC-0624 | archive | [0624-f6-cli-stage-reserve-retry-machine-proof.md](0624-f6-cli-stage-reserve-retry-machine-proof.md) |
| SPEC-0625 | archive | [0625-f6-cli-native-build-args-machine-proof.md](0625-f6-cli-native-build-args-machine-proof.md) |
| SPEC-0626 | archive | [0626-f6-cli-native-run-args-machine-proof.md](0626-f6-cli-native-run-args-machine-proof.md) |
| SPEC-0627 | archive | [0627-f6-cli-build-cleanup-status-machine-proof.md](0627-f6-cli-build-cleanup-status-machine-proof.md) |
| SPEC-0628 | archive | [0628-f6-cli-d10-output-locator-machine-proof.md](0628-f6-cli-d10-output-locator-machine-proof.md) |
| SPEC-0629 | archive | [0629-f6-cli-project-ko-guard-machine-proof.md](0629-f6-cli-project-ko-guard-machine-proof.md) |
| SPEC-0630 | archive | [0630-f6-cli-physical-root-overlap-machine-proof.md](0630-f6-cli-physical-root-overlap-machine-proof.md) |
| SPEC-0631 | archive | [0631-f6-cli-selector-guard-machine-proof.md](0631-f6-cli-selector-guard-machine-proof.md) |
| SPEC-0632 | archive | [0632-f6-cli-package-component-machine-proof.md](0632-f6-cli-package-component-machine-proof.md) |
| SPEC-0633 | archive | [0633-f6-cli-d10-admission-failure-machine-proof.md](0633-f6-cli-d10-admission-failure-machine-proof.md) |
| SPEC-0634 | archive | [0634-f6-codegen-inline-nullable-machine-proof.md](0634-f6-codegen-inline-nullable-machine-proof.md) |
| SPEC-0635 | archive | [0635-f6-codegen-type-ownership-machine-proof.md](0635-f6-codegen-type-ownership-machine-proof.md) |
| SPEC-0636 | archive | [0636-f6-codegen-call-abi-machine-proof.md](0636-f6-codegen-call-abi-machine-proof.md) |
| SPEC-0637 | archive | [0637-f6-codegen-layout-align-machine-proof.md](0637-f6-codegen-layout-align-machine-proof.md) |
| SPEC-0638 | archive | [0638-f6-codegen-verify-type-rules-machine-proof.md](0638-f6-codegen-verify-type-rules-machine-proof.md) |
| SPEC-0639 | archive | [0639-f6-codegen-llvm-int-width-machine-proof.md](0639-f6-codegen-llvm-int-width-machine-proof.md) |
| SPEC-0640 | archive | [0640-f6-codegen-tagged-union-storage-machine-proof.md](0640-f6-codegen-tagged-union-storage-machine-proof.md) |
| SPEC-0641 | archive | [0641-f6-codegen-e2-occurrence-bounds-machine-proof.md](0641-f6-codegen-e2-occurrence-bounds-machine-proof.md) |
| SPEC-0642 | archive | [0642-f6-codegen-deinit-signature-gate-machine-proof.md](0642-f6-codegen-deinit-signature-gate-machine-proof.md) |
| SPEC-0643 | archive | [0643-f6-codegen-callable-view-admission-machine-proof.md](0643-f6-codegen-callable-view-admission-machine-proof.md) |
| SPEC-0644 | archive | [0644-f6-codegen-named-type-identity-machine-proof.md](0644-f6-codegen-named-type-identity-machine-proof.md) |
| SPEC-0645 | archive | [0645-f6-codegen-closure-capture-slots-machine-proof.md](0645-f6-codegen-closure-capture-slots-machine-proof.md) |
| SPEC-0646 | archive | [0646-f6-codegen-decimal-buffer-bound-machine-proof.md](0646-f6-codegen-decimal-buffer-bound-machine-proof.md) |
| SPEC-0647 | archive | [0647-f6-codegen-map-container-admission-machine-proof.md](0647-f6-codegen-map-container-admission-machine-proof.md) |
| SPEC-0648 | archive | [0648-f6-codegen-inout-alias-disjointness-machine-proof.md](0648-f6-codegen-inout-alias-disjointness-machine-proof.md) |
| SPEC-0649 | archive | [0649-f6-codegen-scoped-effect-gate-machine-proof.md](0649-f6-codegen-scoped-effect-gate-machine-proof.md) |
| SPEC-0650 | archive | [0650-f6-codegen-dominance-order-gate-machine-proof.md](0650-f6-codegen-dominance-order-gate-machine-proof.md) |
| SPEC-0651 | archive | [0651-f6-codegen-carry-column-dedup-machine-proof.md](0651-f6-codegen-carry-column-dedup-machine-proof.md) |
| SPEC-0652 | archive | [0652-f6-codegen-ssa-aggregate-union-gate-machine-proof.md](0652-f6-codegen-ssa-aggregate-union-gate-machine-proof.md) |
| SPEC-0653 | archive | [0653-f6-codegen-range-view-admission-machine-proof.md](0653-f6-codegen-range-view-admission-machine-proof.md) |
| SPEC-0654 | archive | [0654-f6-codegen-string-ownership-operand-machine-proof.md](0654-f6-codegen-string-ownership-operand-machine-proof.md) |
| SPEC-0655 | archive | [0655-f6-codegen-direct-field-disjoint-machine-proof.md](0655-f6-codegen-direct-field-disjoint-machine-proof.md) |
| SPEC-0656 | archive | [0656-f6-codegen-reborrow-end-gate-machine-proof.md](0656-f6-codegen-reborrow-end-gate-machine-proof.md) |
| SPEC-0657 | archive | [0657-f6-codegen-element-swap-gate-machine-proof.md](0657-f6-codegen-element-swap-gate-machine-proof.md) |
| SPEC-0658 | archive | [0658-f6-codegen-receiver-field-gate-machine-proof.md](0658-f6-codegen-receiver-field-gate-machine-proof.md) |
| SPEC-0659 | archive | [0659-f6-codegen-root-exchange-gate-machine-proof.md](0659-f6-codegen-root-exchange-gate-machine-proof.md) |
| SPEC-0660 | archive | [0660-f6-codegen-closure-root-take-machine-proof.md](0660-f6-codegen-closure-root-take-machine-proof.md) |
| SPEC-0661 | archive | [0661-f6-codegen-borrow-return-gate-machine-proof.md](0661-f6-codegen-borrow-return-gate-machine-proof.md) |
| SPEC-0662 | archive | [0662-f6-codegen-scoped-worker-gate-machine-proof.md](0662-f6-codegen-scoped-worker-gate-machine-proof.md) |
| SPEC-0663 | archive | [0663-f6-codegen-runtime-drop-glue-machine-proof.md](0663-f6-codegen-runtime-drop-glue-machine-proof.md) |
| SPEC-0664 | archive | [0664-f6-codegen-scalar-op-contract-machine-proof.md](0664-f6-codegen-scalar-op-contract-machine-proof.md) |
| SPEC-0665 | archive | [0665-f6-codegen-storage-op-contract-machine-proof.md](0665-f6-codegen-storage-op-contract-machine-proof.md) |
| SPEC-0666 | archive | [0666-f6-codegen-text-op-contract-machine-proof.md](0666-f6-codegen-text-op-contract-machine-proof.md) |
| SPEC-0667 | archive | [0667-f6-codegen-abi-boundary-binding-machine-proof.md](0667-f6-codegen-abi-boundary-binding-machine-proof.md) |
| SPEC-0668 | archive | [0668-f6-codegen-function-header-gate-machine-proof.md](0668-f6-codegen-function-header-gate-machine-proof.md) |
| SPEC-0669 | archive | [0669-f6-codegen-provider-lease-gate-machine-proof.md](0669-f6-codegen-provider-lease-gate-machine-proof.md) |
| SPEC-0670 | archive | [0670-f6-codegen-invariant-loop-phase-machine-proof.md](0670-f6-codegen-invariant-loop-phase-machine-proof.md) |
| SPEC-0671 | archive | [0671-f6-codegen-nested-carrier-gate-machine-proof.md](0671-f6-codegen-nested-carrier-gate-machine-proof.md) |
| SPEC-0672 | archive | [0672-f6-codegen-rhs-join-gate-machine-proof.md](0672-f6-codegen-rhs-join-gate-machine-proof.md) |
| SPEC-0673 | archive | [0673-f6-codegen-ownership-consume-gate-machine-proof.md](0673-f6-codegen-ownership-consume-gate-machine-proof.md) |
| SPEC-0674 | archive | [0674-f6-codegen-exclusive-loan-conflict-machine-proof.md](0674-f6-codegen-exclusive-loan-conflict-machine-proof.md) |
| SPEC-0675 | archive | [0675-f6-codegen-closure-escape-gate-machine-proof.md](0675-f6-codegen-closure-escape-gate-machine-proof.md) |
| SPEC-0676 | archive | [0676-f6-codegen-integer-fits-bound-machine-proof.md](0676-f6-codegen-integer-fits-bound-machine-proof.md) |
| SPEC-0677 | archive | [0677-f6-codegen-container-access-contract-machine-proof.md](0677-f6-codegen-container-access-contract-machine-proof.md) |
| SPEC-0678 | archive | [0678-f6-codegen-loan-mutation-contract-machine-proof.md](0678-f6-codegen-loan-mutation-contract-machine-proof.md) |
| SPEC-0681 | archive | [0681-box-value-place.md](0681-box-value-place.md) |
| SPEC-0682 | archive | [0682-projected-copyable-get-or-null.md](0682-projected-copyable-get-or-null.md) |
| SPEC-0685 | archive | [0685-box-native-payload.md](0685-box-native-payload.md) |
| SPEC-0689 | archive | [0689-box-unbox-ownership.md](0689-box-unbox-ownership.md) |
| SPEC-0691 | archive | [0691-box-payload-tour.md](0691-box-payload-tour.md) |
| SPEC-0693 | archive | [0693-rc-inline-payload-projection.md](0693-rc-inline-payload-projection.md) |
| SPEC-0700 | archive | [0700-parse-setting-tour.md](0700-parse-setting-tour.md) |
| SPEC-0701 | archive | [0701-box-unbox-ssa.md](0701-box-unbox-ssa.md) |
| SPEC-0719 | archive | [0719-inout-mutable-list-field-append.md](0719-inout-mutable-list-field-append.md) |
| SPEC-0722 | archive | [0722-preview-uninstall-consistency.md](0722-preview-uninstall-consistency.md) |
| SPEC-0727 | archive | [0727-result-sequence-success.md](0727-result-sequence-success.md) |
| SPEC-0731 | archive | [0731-public-text-segmentation.md](0731-public-text-segmentation.md) |
| SPEC-0732 | archive | [0732-result-entry-oracle-unit.md](0732-result-entry-oracle-unit.md) |
| SPEC-0733 | archive | [0733-preview-manager-initialization.md](0733-preview-manager-initialization.md) |
| SPEC-0737 | archive | [0737-text-records-tour.md](0737-text-records-tour.md) |
| SPEC-0740 | archive | [0740-copyable-value-class-result-success.md](0740-copyable-value-class-result-success.md) |
| SPEC-0741 | archive | [0741-result-must-use-tour.md](0741-result-must-use-tour.md) |
| SPEC-0742 | archive | [0742-inline-nullable-value-class-result-field.md](0742-inline-nullable-value-class-result-field.md) |
| SPEC-0745 | archive | [0745-preview-management-lifecycle-evidence.md](0745-preview-management-lifecycle-evidence.md) |
| SPEC-0746 | archive | [0746-active-result-string-clone.md](0746-active-result-string-clone.md) |
| SPEC-0747 | archive | [0747-inline-nullable-boolean-char-equality.md](0747-inline-nullable-boolean-char-equality.md) |
| SPEC-0749 | archive | [0749-direct-result-value-field-projection.md](0749-direct-result-value-field-projection.md) |
| SPEC-0750 | archive | [0750-formal-release-lifecycle-gate.md](0750-formal-release-lifecycle-gate.md) |
| SPEC-0751 | archive | [0751-active-nominal-payload-display.md](0751-active-nominal-payload-display.md) |
| SPEC-0752 | archive | [0752-refined-floating-value-field-projection.md](0752-refined-floating-value-field-projection.md) |
| SPEC-0756 | archive | [0756-copyable-enum-result-success.md](0756-copyable-enum-result-success.md) |
| SPEC-0758 | archive | [0758-named-nullable-scalar-elvis.md](0758-named-nullable-scalar-elvis.md) |
| SPEC-0760 | archive | [0760-copyable-map-lookup-elvis.md](0760-copyable-map-lookup-elvis.md) |
| SPEC-0764 | archive | [0764-recursive-class-refine-storage.md](0764-recursive-class-refine-storage.md) |
| SPEC-0766 | archive | [0766-preview-archive-snapshot-path.md](0766-preview-archive-snapshot-path.md) |
| SPEC-0770 | archive | [0770-preview-malformed-package-diagnostics.md](0770-preview-malformed-package-diagnostics.md) |
| SPEC-0778 | archive | [0778-unit-nullable-storage.md](0778-unit-nullable-storage.md) |
| SPEC-0779 | archive | [0779-borrowed-nullable-class-argument.md](0779-borrowed-nullable-class-argument.md) |
| SPEC-0781 | archive | [0781-nullable-unit-result-success.md](0781-nullable-unit-result-success.md) |
| SPEC-0784 | archive | [0784-result-nullable-unit-construction.md](0784-result-nullable-unit-construction.md) |
| SPEC-0785 | archive | [0785-nullable-string-result-success.md](0785-nullable-string-result-success.md) |
| SPEC-0788 | archive | [0788-floating-local-compound-assignment.md](0788-floating-local-compound-assignment.md) |
| SPEC-0789 | archive | [0789-nullable-string-result-error-identity.md](0789-nullable-string-result-error-identity.md) |
| SPEC-0797 | archive | [0797-copyable-nullable-unit-result.md](0797-copyable-nullable-unit-result.md) |
| SPEC-0805 | archive | [0805-preview-offline-verification.md](0805-preview-offline-verification.md) |
| SPEC-0807 | archive | [0807-conformance-entry-command-evidence.md](0807-conformance-entry-command-evidence.md) |
| SPEC-0808 | archive | [0808-conformance-project-transform-evidence.md](0808-conformance-project-transform-evidence.md) |
| SPEC-0809 | archive | [0809-conformance-abort-oracle.md](0809-conformance-abort-oracle.md) |
| SPEC-0811 | archive | [0811-offline-release-evidence.md](0811-offline-release-evidence.md) |
| SPEC-0812 | archive | [0812-linux-program-sanitizer-evidence.md](0812-linux-program-sanitizer-evidence.md) |
| SPEC-0813 | archive | [0813-actions-release-provenance.md](0813-actions-release-provenance.md) |
| SPEC-0814 | archive | [0814-copyable-value-class-equality.md](0814-copyable-value-class-equality.md) |
| SPEC-0815 | archive | [0815-inline-nullable-integer-equality.md](0815-inline-nullable-integer-equality.md) |
| SPEC-0816 | archive | [0816-result-propagation-tour.md](0816-result-propagation-tour.md) |
| SPEC-0817 | archive | [0817-integer-convert-or-null.md](0817-integer-convert-or-null.md) |
| SPEC-0818 | archive | [0818-static-companion-native.md](0818-static-companion-native.md) |
| SPEC-0819 | archive | [0819-checked-integer-arithmetic.md](0819-checked-integer-arithmetic.md) |
| SPEC-0820 | archive | [0820-conformance-primary-diagnostic-ranges.md](0820-conformance-primary-diagnostic-ranges.md) |
| SPEC-0821 | archive | [0821-copyable-enum-map-keys.md](0821-copyable-enum-map-keys.md) |
| SPEC-0822 | archive | [0822-nested-and-concrete-enum-result.md](0822-nested-and-concrete-enum-result.md) |
| SPEC-0823 | archive | [0823-string-enum-map-keys.md](0823-string-enum-map-keys.md) |
| SPEC-0824 | archive | [0824-result-payload-display-interpolation.md](0824-result-payload-display-interpolation.md) |
| SPEC-0825 | archive | [0825-active-result-carrier-return.md](0825-active-result-carrier-return.md) |
| SPEC-0826 | archive | [0826-enum-value-display-interpolation.md](0826-enum-value-display-interpolation.md) |
| SPEC-0827 | archive | [0827-move-only-enum-value-map-keys.md](0827-move-only-enum-value-map-keys.md) |
| SPEC-0828 | archive | [0828-copyable-enum-value-class-field.md](0828-copyable-enum-value-class-field.md) |
| SPEC-0829 | archive | [0829-copyable-enum-inline-value-map-keys.md](0829-copyable-enum-inline-value-map-keys.md) |
| SPEC-0830 | archive | [0830-active-result-error-display.md](0830-active-result-error-display.md) |
| SPEC-0831 | archive | [0831-path-join.md](0831-path-join.md) |
| SPEC-0832 | archive | [0832-standard-pair-to.md](0832-standard-pair-to.md) |
| SPEC-0833 | archive | [0833-value-class-enum-map-keys.md](0833-value-class-enum-map-keys.md) |
| SPEC-0834 | archive | [0834-copyable-enum-value-equality.md](0834-copyable-enum-value-equality.md) |
| SPEC-0836 | archive | [0836-inline-value-payload-equality.md](0836-inline-value-payload-equality.md) |
| SPEC-0837 | archive | [0837-unbound-top-level-function-reference.md](0837-unbound-top-level-function-reference.md) |
| SPEC-0838 | archive | [0838-result-success-sequential-iteration.md](0838-result-success-sequential-iteration.md) |
| SPEC-0839 | archive | [0839-owned-nullable-string-continuation.md](0839-owned-nullable-string-continuation.md) |
| SPEC-0840 | archive | [0840-sequential-element-string-field-borrow.md](0840-sequential-element-string-field-borrow.md) |
| SPEC-0841 | archive | [0841-aggregate-get-or-null-elvis.md](0841-aggregate-get-or-null-elvis.md) |
| SPEC-0842 | archive | [0842-unbuffered-stdout.md](0842-unbuffered-stdout.md) |
| SPEC-0843 | archive | [0843-map-range-elvis.md](0843-map-range-elvis.md) |
| SPEC-0844 | archive | [0844-concrete-generic-value-map-key.md](0844-concrete-generic-value-map-key.md) |
| SPEC-0845 | archive | [0845-map-nominal-elvis.md](0845-map-nominal-elvis.md) |
| SPEC-0846 | archive | [0846-scalar-result-process-entry.md](0846-scalar-result-process-entry.md) |
| SPEC-0847 | archive | [0847-composed-generic-value-map-key.md](0847-composed-generic-value-map-key.md) |
| SPEC-0848 | archive | [0848-concrete-generic-enum-map-key.md](0848-concrete-generic-enum-map-key.md) |
| SPEC-0850 | archive | [0850-program-sanitizer-witness-layout.md](0850-program-sanitizer-witness-layout.md) |
| SPEC-0851 | archive | [0851-preview-archive-file-parent.md](0851-preview-archive-file-parent.md) |
| SPEC-0852 | archive | [0852-concrete-list-field-call-borrow.md](0852-concrete-list-field-call-borrow.md) |
| SPEC-0853 | archive | [0853-preview-command-environment-evidence.md](0853-preview-command-environment-evidence.md) |
| SPEC-0854 | archive | [0854-program-sanitizer-export-command.md](0854-program-sanitizer-export-command.md) |
| SPEC-0855 | archive | [0855-value-class-field-direct-display.md](0855-value-class-field-direct-display.md) |
| SPEC-0856 | archive | [0856-preview-bootstrap-platform-admission.md](0856-preview-bootstrap-platform-admission.md) |
| SPEC-0857 | archive | [0857-map-membership.md](0857-map-membership.md) |
| SPEC-0858 | archive | [0858-unit-result-carrier.md](0858-unit-result-carrier.md) |
| SPEC-0859 | archive | [0859-result-process-entry.md](0859-result-process-entry.md) |
| SPEC-0860 | archive | [0860-nested-enum-equality.md](0860-nested-enum-equality.md) |
| SPEC-0861 | archive | [0861-nominal-result-display.md](0861-nominal-result-display.md) |
| SPEC-0862 | archive | [0862-result-propagation-native.md](0862-result-propagation-native.md) |
| SPEC-0863 | archive | [0863-integer-map-keys.md](0863-integer-map-keys.md) |
| SPEC-0864 | archive | [0864-run-child-exit-forwarding.md](0864-run-child-exit-forwarding.md) |
| SPEC-0865 | archive | [0865-structural-map-keys.md](0865-structural-map-keys.md) |
| SPEC-0866 | archive | [0866-copyable-nominal-result-error.md](0866-copyable-nominal-result-error.md) |
| SPEC-0867 | archive | [0867-result-propagation-payloads.md](0867-result-propagation-payloads.md) |
| SPEC-0868 | archive | [0868-integer-range-map-keys.md](0868-integer-range-map-keys.md) |
| SPEC-0869 | archive | [0869-floating-container-storage.md](0869-floating-container-storage.md) |
| SPEC-0870 | archive | [0870-nullable-scalar-map-values.md](0870-nullable-scalar-map-values.md) |
| SPEC-0871 | archive | [0871-v3-expected-abort-sanitizers.md](0871-v3-expected-abort-sanitizers.md) |
| SPEC-0872 | archive | [0872-v1-run-ok-probe-batches.md](0872-v1-run-ok-probe-batches.md) |
| SPEC-0873 | archive | [0873-copyable-container-get-or-null.md](0873-copyable-container-get-or-null.md) |
| SPEC-0874 | archive | [0874-copyable-get-or-null-unit-enum.md](0874-copyable-get-or-null-unit-enum.md) |
| SPEC-0875 | archive | [0875-v1-run-ok-release-evidence.md](0875-v1-run-ok-release-evidence.md) |
| SPEC-0876 | archive | [0876-result-propagation-in-container-index.md](0876-result-propagation-in-container-index.md) |
| SPEC-0877 | archive | [0877-float-display.md](0877-float-display.md) |
| SPEC-0878 | archive | [0878-unbuffered-stderr.md](0878-unbuffered-stderr.md) |
| SPEC-0879 | archive | [0879-basic-math.md](0879-basic-math.md) |
| SPEC-0880 | archive | [0880-construction-expected-first.md](0880-construction-expected-first.md) |
| SPEC-0881 | archive | [0881-float-constants.md](0881-float-constants.md) |
| SPEC-0882 | archive | [0882-float-integer-conversions.md](0882-float-integer-conversions.md) |
| SPEC-0883 | archive | [0883-char-code-points.md](0883-char-code-points.md) |
| SPEC-0884 | archive | [0884-v2-feature-probes.md](0884-v2-feature-probes.md) |
| SPEC-0885 | archive | [0885-literal-operand-typing.md](0885-literal-operand-typing.md) |
| SPEC-0886 | archive | [0886-text-queries.md](0886-text-queries.md) |
| SPEC-0887 | archive | [0887-guide-box-case-sync.md](0887-guide-box-case-sync.md) |
| SPEC-0888 | archive | [0888-tour-numbers-text.md](0888-tour-numbers-text.md) |
| SPEC-0889 | archive | [0889-thread-result-type.md](0889-thread-result-type.md) |
| SPEC-0890 | archive | [0890-deferred-member-diagnostic.md](0890-deferred-member-diagnostic.md) |
| SPEC-0891 | archive | [0891-copyable-parameter-elvis.md](0891-copyable-parameter-elvis.md) |
| SPEC-0892 | archive | [0892-generic-mutable-list-field-layout.md](0892-generic-mutable-list-field-layout.md) |
| SPEC-0893 | archive | [0893-char-when.md](0893-char-when.md) |
| SPEC-0894 | archive | [0894-f6-codegen-kernel-refresh-alignment.md](0894-f6-codegen-kernel-refresh-alignment.md) |
| SPEC-0895 | archive | [0895-koven-concurrent-package.md](0895-koven-concurrent-package.md) |
| SPEC-0896 | archive | [0896-equatable-bound.md](0896-equatable-bound.md) |
| SPEC-0897 | archive | [0897-equality-capability.md](0897-equality-capability.md) |
| SPEC-0898 | archive | [0898-project-language-version.md](0898-project-language-version.md) |
| SPEC-0899 | archive | [0899-tour-equatable-bound.md](0899-tour-equatable-bound.md) |
| SPEC-0900 | archive | [0900-comparable-bound.md](0900-comparable-bound.md) |
| SPEC-0901 | archive | [0901-fresh-publication-witness.md](0901-fresh-publication-witness.md) |
| SPEC-0902 | archive | [0902-range-tour-cli-import.md](0902-range-tour-cli-import.md) |
| SPEC-0903 | archive | [0903-text-checked-plus-collision.md](0903-text-checked-plus-collision.md) |
| SPEC-0904 | archive | [0904-copyable-get-or-null-elvis.md](0904-copyable-get-or-null-elvis.md) |
| SPEC-0905 | archive | [0905-nullable-result-success.md](0905-nullable-result-success.md) |
| SPEC-0906 | archive | [0906-text-trim.md](0906-text-trim.md) |
| SPEC-0907 | archive | [0907-text-to-char-array.md](0907-text-to-char-array.md) |
| SPEC-0908 | archive | [0908-rc-payload-string-operand.md](0908-rc-payload-string-operand.md) |
| SPEC-0909 | archive | [0909-propagation-pending-call-loans-and-views.md](0909-propagation-pending-call-loans-and-views.md) |
| SPEC-0910 | archive | [0910-v1-program-source-alignment.md](0910-v1-program-source-alignment.md) |
| SPEC-0911 | archive | [0911-compiler-thread-stack.md](0911-compiler-thread-stack.md) |
| SPEC-0912 | archive | [0912-inout-lambda-parameters.md](0912-inout-lambda-parameters.md) |
| SPEC-0913 | archive | [0913-string-builder.md](0913-string-builder.md) |
| SPEC-0914 | archive | [0914-lambda-tail-inference.md](0914-lambda-tail-inference.md) |
| SPEC-0915 | archive | [0915-thread-frontend.md](0915-thread-frontend.md) |
| SPEC-0916 | archive | [0916-lambda-return-inference.md](0916-lambda-return-inference.md) |
| SPEC-0917 | archive | [0917-channel-frontend.md](0917-channel-frontend.md) |
| SPEC-0918 | archive | [0918-thread-lowering.md](0918-thread-lowering.md) |
| SPEC-0919 | archive | [0919-channel-lowering.md](0919-channel-lowering.md) |
| SPEC-0920 | archive | [0920-owned-nullable-elvis-join.md](0920-owned-nullable-elvis-join.md) |
| SPEC-0921 | archive | [0921-call-temporary-elvis-join.md](0921-call-temporary-elvis-join.md) |
| SPEC-0922 | archive | [0922-nested-owned-elvis-join.md](0922-nested-owned-elvis-join.md) |
| SPEC-0923 | archive | [0923-destructuring-nothing-source.md](0923-destructuring-nothing-source.md) |
| SPEC-0924 | archive | [0924-componentless-destructuring-sources.md](0924-componentless-destructuring-sources.md) |
| SPEC-0925 | archive | [0925-v1-program-sanitizers.md](0925-v1-program-sanitizers.md) |
| SPEC-0926 | archive | [0926-file-io.md](0926-file-io.md) |
| SPEC-0927 | archive | [0927-net0-socket-owner-adapter.md](0927-net0-socket-owner-adapter.md) |
| SPEC-0928 | archive | [0928-lsp-project-source-graph.md](0928-lsp-project-source-graph.md) |
| SPEC-0929 | archive | [0929-program-performance-baseline.md](0929-program-performance-baseline.md) |
| SPEC-0930 | archive | [0930-kovenc-test.md](0930-kovenc-test.md) |
| SPEC-0931 | archive | [0931-safe-member.md](0931-safe-member.md) |
| SPEC-0932 | archive | [0932-refine-result-class-and-field-reborrow.md](0932-refine-result-class-and-field-reborrow.md) |
| SPEC-0933 | archive | [0933-conditional-resource-result-propagation.md](0933-conditional-resource-result-propagation.md) |
| SPEC-0934 | archive | [0934-ordinary-class-return-and-string-interpolation.md](0934-ordinary-class-return-and-string-interpolation.md) |
| SPEC-0935 | archive | [0935-enum-payload-consume.md](0935-enum-payload-consume.md) |
| SPEC-0936 | archive | [0936-workspace-discovery.md](0936-workspace-discovery.md) |
| SPEC-0937 | archive | [0937-tour-refresh.md](0937-tour-refresh.md) |
| SPEC-0938 | archive | [0938-std-errors-display.md](0938-std-errors-display.md) |
| SPEC-0940 | archive | [0940-ordinary-receiver-and-result-cleanup-refine.md](0940-ordinary-receiver-and-result-cleanup-refine.md) |
| SPEC-0941 | archive | [0941-refine-array-write-result-field.md](0941-refine-array-write-result-field.md) |
| SPEC-0942 | archive | [0942-stdin-read-line.md](0942-stdin-read-line.md) |
| SPEC-0943 | archive | [0943-conditional-resource-observation.md](0943-conditional-resource-observation.md) |
| SPEC-0944 | archive | [0944-known-limitations.md](0944-known-limitations.md) |
| SPEC-0945 | archive | [0945-result-nullable-string-payload-test.md](0945-result-nullable-string-payload-test.md) |
| SPEC-0946 | archive | [0946-nullable-scalar-class-field.md](0946-nullable-scalar-class-field.md) |
| SPEC-0947 | archive | [0947-try-on-object-member-call.md](0947-try-on-object-member-call.md) |
| SPEC-0948 | archive | [0948-bench-measurement.md](0948-bench-measurement.md) |
| SPEC-0949 | archive | [0949-bench-evidence.md](0949-bench-evidence.md) |
| SPEC-0950 | archive | [0950-check-only.md](0950-check-only.md) |
| SPEC-0951 | archive | [0951-generic-companion-factory.md](0951-generic-companion-factory.md) |
| SPEC-0952 | archive | [0952-nested-field-assignment.md](0952-nested-field-assignment.md) |
| SPEC-0953 | archive | [0953-sanitizer-all-run-ok.md](0953-sanitizer-all-run-ok.md) |
| SPEC-0954 | archive | [0954-nullable-when-and-temporary-safe-member.md](0954-nullable-when-and-temporary-safe-member.md) |
| SPEC-0955 | archive | [0955-frontend-check.md](0955-frontend-check.md) |
| SPEC-0956 | archive | [0956-project-test-compatibility.md](0956-project-test-compatibility.md) |
| SPEC-0957 | archive | [0957-workspace-local-modules.md](0957-workspace-local-modules.md) |
| SPEC-0958 | archive | [0958-test-frontend-reuse.md](0958-test-frontend-reuse.md) |
| SPEC-0959 | archive | [0959-loop-root-stack.md](0959-loop-root-stack.md) |
| SPEC-0960 | archive | [0960-ownership-kernel-shadow.md](0960-ownership-kernel-shadow.md) |
| SPEC-0961 | archive | [0961-element-place-internal-errors.md](0961-element-place-internal-errors.md) |
| SPEC-0962 | archive | [0962-comparable-char-float-string.md](0962-comparable-char-float-string.md) |
| SPEC-0963 | archive | [0963-l11-p27-reconcile.md](0963-l11-p27-reconcile.md) |
| SPEC-0964 | archive | [0964-elvis-value-delivery.md](0964-elvis-value-delivery.md) |
| SPEC-0965 | archive | [0965-directory-list.md](0965-directory-list.md) |
| SPEC-0966 | archive | [0966-trusted-extensions.md](0966-trusted-extensions.md) |
| SPEC-0967 | archive | [0967-lambda-result-inference.md](0967-lambda-result-inference.md) |
| SPEC-0968 | archive | [0968-non-empty-map-of.md](0968-non-empty-map-of.md) |
| SPEC-0969 | archive | [0969-exit-process.md](0969-exit-process.md) |
| SPEC-0970 | archive | [0970-frontend-replay.md](0970-frontend-replay.md) |
| SPEC-0971 | archive | [0971-net1-tcp-stream.md](0971-net1-tcp-stream.md) |
| SPEC-0972 | archive | [0972-foreach-high-level-api.md](0972-foreach-high-level-api.md) |
| SPEC-0973 | archive | [0973-sequential-container-membership.md](0973-sequential-container-membership.md) |
| SPEC-0974 | archive | [0974-math-pow-extensions.md](0974-math-pow-extensions.md) |
| SPEC-0975 | archive | [0975-ownership-shadow-scope-batch1.md](0975-ownership-shadow-scope-batch1.md) |
| SPEC-0976 | archive | [0976-ownership-shadow-fuzz-and-argument-names.md](0976-ownership-shadow-fuzz-and-argument-names.md) |
| SPEC-0977 | archive | [0977-ownership-shadow-ci-gate.md](0977-ownership-shadow-ci-gate.md) |
| SPEC-0978 | archive | [0978-ownership-shadow-loop-report-order.md](0978-ownership-shadow-loop-report-order.md) |
| SPEC-0979 | archive | [0979-member-tests.md](0979-member-tests.md) |
| SPEC-0980 | archive | [0980-collection-algorithms-batch-a.md](0980-collection-algorithms-batch-a.md) |
| SPEC-0981 | archive | [0981-when-sequential-container-in.md](0981-when-sequential-container-in.md) |
| SPEC-0990 | archive | [0990-ownership-shadow-capture-check-order.md](0990-ownership-shadow-capture-check-order.md) |
| SPEC-0991 | archive | [0991-body-replay-cost.md](0991-body-replay-cost.md) |
| SPEC-0992 | archive | [0992-net2-udp-datagram.md](0992-net2-udp-datagram.md) |
| SPEC-0996 | archive | [0996-ownership-shadow-loop-body-lambda-errors.md](0996-ownership-shadow-loop-body-lambda-errors.md) |
| SPEC-1003 | archive | [1003-ownership-shadow-possibly-moved-inout-name.md](1003-ownership-shadow-possibly-moved-inout-name.md) |
| SPEC-1004 | archive | [1004-ownership-shadow-after-loop-state.md](1004-ownership-shadow-after-loop-state.md) |
| SPEC-1005 | archive | [1005-ownership-shadow-folded-member-shared-uses.md](1005-ownership-shadow-folded-member-shared-uses.md) |
| SPEC-1006 | archive | [1006-ownership-shadow-multi-block-loop-condition.md](1006-ownership-shadow-multi-block-loop-condition.md) |
| SPEC-1007 | archive | [1007-ownership-shadow-move-only-field-writes.md](1007-ownership-shadow-move-only-field-writes.md) |
| SPEC-1008 | archive | [1008-ownership-shadow-borrow-local-element-move.md](1008-ownership-shadow-borrow-local-element-move.md) |
| SPEC-1009 | archive | [1009-ownership-shadow-component-move-in-loop.md](1009-ownership-shadow-component-move-in-loop.md) |
| SPEC-1010 | archive | [1010-ownership-shadow-nested-lambdas.md](1010-ownership-shadow-nested-lambdas.md) |
| SPEC-1011 | archive | [1011-ownership-shadow-captured-field-writes.md](1011-ownership-shadow-captured-field-writes.md) |
| SPEC-1012 | archive | [1012-ownership-shadow-loop-lambda-unavailable-capture.md](1012-ownership-shadow-loop-lambda-unavailable-capture.md) |
| SPEC-1013 | archive | [1013-ownership-shadow-captured-exclusive-borrows.md](1013-ownership-shadow-captured-exclusive-borrows.md) |
| SPEC-1014 | archive | [1014-ownership-shadow-captured-element-writes.md](1014-ownership-shadow-captured-element-writes.md) |
| SPEC-1015 | archive | [1015-ownership-shadow-nested-field-writes.md](1015-ownership-shadow-nested-field-writes.md) |
| SPEC-1016 | archive | [1016-ownership-shadow-body-rooted-lambda-writes.md](1016-ownership-shadow-body-rooted-lambda-writes.md) |
| SPEC-1017 | archive | [1017-ownership-shadow-conflicting-capture-unchecked-body.md](1017-ownership-shadow-conflicting-capture-unchecked-body.md) |
| SPEC-1018 | archive | [1018-ownership-shadow-loop-borrow-local-unsupported.md](1018-ownership-shadow-loop-borrow-local-unsupported.md) |
| SPEC-1019 | archive | [1019-ownership-shadow-element-borrow-of-shared-capture.md](1019-ownership-shadow-element-borrow-of-shared-capture.md) |
| SPEC-1020 | archive | [1020-ownership-shadow-move-only-var-capture-replacement.md](1020-ownership-shadow-move-only-var-capture-replacement.md) |
| SPEC-1021 | archive | [1021-loop-borrow-locals-r-loop.md](1021-loop-borrow-locals-r-loop.md) |
| SPEC-1022 | archive | [1022-e3-loop-borrow-locals-native.md](1022-e3-loop-borrow-locals-native.md) |
| SPEC-1031 | archive | [1031-net3-udp-connect-range-write.md](1031-net3-udp-connect-range-write.md) |
| SPEC-1032 | archive | [1032-net3-host-resolution.md](1032-net3-host-resolution.md) |
| SPEC-1033 | archive | [1033-net3-scoped-ipv6.md](1033-net3-scoped-ipv6.md) |
| SPEC-1034 | archive | [1034-net3-timeouts-runtime.md](1034-net3-timeouts-runtime.md) |
| SPEC-1035 | archive | [1035-ownership-shadow-lambda-borrow-calls.md](1035-ownership-shadow-lambda-borrow-calls.md) |
| SPEC-1036 | archive | [1036-ownership-shadow-loop-element-borrow-local.md](1036-ownership-shadow-loop-element-borrow-local.md) |
| SPEC-1037 | archive | [1037-ownership-shadow-borrow-local-consume-and-inout.md](1037-ownership-shadow-borrow-local-consume-and-inout.md) |
| SPEC-1038 | archive | [1038-ownership-shadow-inout-and-mutating-capture-moves.md](1038-ownership-shadow-inout-and-mutating-capture-moves.md) |
| SPEC-1039 | archive | [1039-ownership-shadow-nested-lambda-assignments.md](1039-ownership-shadow-nested-lambda-assignments.md) |
| SPEC-1040 | archive | [1040-ownership-shadow-mutating-capture-exclusive-uses.md](1040-ownership-shadow-mutating-capture-exclusive-uses.md) |
| SPEC-1041 | archive | [1041-ownership-shadow-immutable-and-shared-capture-assign.md](1041-ownership-shadow-immutable-and-shared-capture-assign.md) |
| SPEC-1042 | archive | [1042-ownership-shadow-copyable-index-and-copy-destructure.md](1042-ownership-shadow-copyable-index-and-copy-destructure.md) |
| SPEC-1044 | archive | [1044-net3-remaining-timeouts.md](1044-net3-remaining-timeouts.md) |
| SPEC-1045 | archive | [1045-net3-resolve-timeout.md](1045-net3-resolve-timeout.md) |
| SPEC-1046 | archive | [1046-v2-checked-calls.md](1046-v2-checked-calls.md) |
| SPEC-1047 | archive | [1047-v1-value-and-io.md](1047-v1-value-and-io.md) |
| SPEC-1048 | archive | [1048-v2-loan-cleanup.md](1048-v2-loan-cleanup.md) |
| SPEC-1049 | archive | [1049-v2-shadow-origins.md](1049-v2-shadow-origins.md) |
| SPEC-1050 | archive | [1050-view-map-initializer.md](1050-view-map-initializer.md) |
| SPEC-1051 | archive | [1051-nullable-string-when.md](1051-nullable-string-when.md) |
| SPEC-1052 | archive | [1052-v1-member-receivers.md](1052-v1-member-receivers.md) |
| SPEC-1053 | archive | [1053-v1-fallible-expressions.md](1053-v1-fallible-expressions.md) |
| SPEC-1054 | archive | [1054-v2-element-access.md](1054-v2-element-access.md) |
| SPEC-1055 | archive | [1055-v1-structural-equality.md](1055-v1-structural-equality.md) |
| SPEC-1056 | archive | [1056-v1-result-exits.md](1056-v1-result-exits.md) |
| SPEC-1057 | archive | [1057-v1-nullable-string-narrowing.md](1057-v1-nullable-string-narrowing.md) |
| SPEC-1058 | archive | [1058-v2-call-evaluation.md](1058-v2-call-evaluation.md) |
| SPEC-1059 | archive | [1059-v1-temporary-parent-field.md](1059-v1-temporary-parent-field.md) |
| SPEC-1060 | archive | [1060-v1-nullable-conversion-elvis.md](1060-v1-nullable-conversion-elvis.md) |
| SPEC-1061 | archive | [1061-v2-conditional-handoff.md](1061-v2-conditional-handoff.md) |
| SPEC-1062 | archive | [1062-v1-unit-map-input.md](1062-v1-unit-map-input.md) |
| SPEC-1063 | archive | [1063-v1-nullable-box-fields.md](1063-v1-nullable-box-fields.md) |
| SPEC-1064 | archive | [1064-v2-prepared-resource-evidence.md](1064-v2-prepared-resource-evidence.md) |
| SPEC-1065 | archive | [1065-v1-method-result-arguments.md](1065-v1-method-result-arguments.md) |
| SPEC-1066 | archive | [1066-v2-indexed-arguments.md](1066-v2-indexed-arguments.md) |
| SPEC-1067 | archive | [1067-v1-thread-capture-shadow.md](1067-v1-thread-capture-shadow.md) |
| SPEC-1068 | archive | [1068-v2-held-call-order.md](1068-v2-held-call-order.md) |
| SPEC-1069 | archive | [1069-v1-concrete-enum-field-equality.md](1069-v1-concrete-enum-field-equality.md) |
| SPEC-1070 | archive | [1070-v2-short-circuit-delivery.md](1070-v2-short-circuit-delivery.md) |
| SPEC-1071 | archive | [1071-v1-nested-scalar-elvis.md](1071-v1-nested-scalar-elvis.md) |
| SPEC-1072 | archive | [1072-v1-nullable-unit-element-writes.md](1072-v1-nullable-unit-element-writes.md) |
| SPEC-1073 | archive | [1073-v2-field-call-order.md](1073-v2-field-call-order.md) |
| SPEC-1074 | archive | [1074-v1-result-in-map-iteration.md](1074-v1-result-in-map-iteration.md) |
| SPEC-1075 | archive | [1075-v1-optional-equatable-fields.md](1075-v1-optional-equatable-fields.md) |
| SPEC-1076 | archive | [1076-v1-optional-value-projection.md](1076-v1-optional-value-projection.md) |
| SPEC-1077 | archive | [1077-v1-unit-by-value-call.md](1077-v1-unit-by-value-call.md) |
| SPEC-1078 | archive | [1078-v2-held-field-prefix.md](1078-v2-held-field-prefix.md) |
| SPEC-1079 | archive | [1079-v2-loop-resource-handoffs.md](1079-v2-loop-resource-handoffs.md) |
| SPEC-1080 | archive | [1080-v2-selected-capture.md](1080-v2-selected-capture.md) |
| SPEC-1081 | archive | [1081-v1-temporary-method-propagation.md](1081-v1-temporary-method-propagation.md) |
| SPEC-1082 | archive | [1082-v1-borrowed-nullable-class-when.md](1082-v1-borrowed-nullable-class-when.md) |
| SPEC-1083 | archive | [1083-kernel-shadow-readiness.md](1083-kernel-shadow-readiness.md) |
| SPEC-1084 | archive | [1084-v1-move-closure-unit-borrow.md](1084-v1-move-closure-unit-borrow.md) |
| SPEC-1085 | archive | [1085-v1-list-form-value-snapshots.md](1085-v1-list-form-value-snapshots.md) |
| SPEC-1086 | archive | [1086-v2-short-circuit-initializer.md](1086-v2-short-circuit-initializer.md) |
| SPEC-1087 | archive | [1087-v1-returned-scalar-elvis.md](1087-v1-returned-scalar-elvis.md) |
| SPEC-1088 | archive | [1088-v2-field-copy-order.md](1088-v2-field-copy-order.md) |
| SPEC-1089 | archive | [1089-v2-assignment-evaluation.md](1089-v2-assignment-evaluation.md) |
| SPEC-1090 | archive | [1090-nullable-unit-constructor-fields.md](1090-nullable-unit-constructor-fields.md) |
| SPEC-1091 | archive | [1091-v1-enum-equatable-bounds.md](1091-v1-enum-equatable-bounds.md) |
| SPEC-1092 | archive | [1092-v1-nested-get-or-null.md](1092-v1-nested-get-or-null.md) |
| SPEC-1093 | archive | [1093-v2-nested-field-call-prefix.md](1093-v2-nested-field-call-prefix.md) |
| SPEC-1094 | archive | [1094-v2-short-circuit-guard.md](1094-v2-short-circuit-guard.md) |
| SPEC-1095 | archive | [1095-nullable-unit-assertion.md](1095-nullable-unit-assertion.md) |
| SPEC-1096 | archive | [1096-v1-named-string-selector.md](1096-v1-named-string-selector.md) |
| SPEC-1097 | archive | [1097-v2-indexed-field-origin.md](1097-v2-indexed-field-origin.md) |
| SPEC-1098 | archive | [1098-v2-selected-shared-roots.md](1098-v2-selected-shared-roots.md) |
| SPEC-1099 | archive | [1099-v1-owned-nullable-class-fields.md](1099-v1-owned-nullable-class-fields.md) |
| SPEC-1100 | archive | [1100-v1-terminating-assertion-operands.md](1100-v1-terminating-assertion-operands.md) |
| SPEC-1101 | archive | [1101-v1-temporary-clone-arguments.md](1101-v1-temporary-clone-arguments.md) |
| SPEC-1102 | archive | [1102-v1-diverging-move-only-element-index.md](1102-v1-diverging-move-only-element-index.md) |
| SPEC-1103 | archive | [1103-v2-local-short-circuit-guard.md](1103-v2-local-short-circuit-guard.md) |
| SPEC-1104 | archive | [1104-v2-selected-origin-order.md](1104-v2-selected-origin-order.md) |
| SPEC-1105 | archive | [1105-v2-loop-callback-lifecycle.md](1105-v2-loop-callback-lifecycle.md) |
| SPEC-1106 | archive | [1106-v2-direct-resource-abi.md](1106-v2-direct-resource-abi.md) |
| SPEC-1107 | archive | [1107-v1-field-index-branch-exit.md](1107-v1-field-index-branch-exit.md) |
| SPEC-1108 | archive | [1108-v1-enum-floating-payload-equality.md](1108-v1-enum-floating-payload-equality.md) |
| SPEC-1109 | archive | [1109-synchronous-list-callback-captures.md](1109-synchronous-list-callback-captures.md) |
| SPEC-1110 | archive | [1110-v1-field-index-predicate-exits.md](1110-v1-field-index-predicate-exits.md) |
| SPEC-1111 | archive | [1111-v2-indexed-field-root.md](1111-v2-indexed-field-root.md) |
| SPEC-1112 | archive | [1112-v1-temporary-nullable-value-field.md](1112-v1-temporary-nullable-value-field.md) |
| SPEC-1113 | archive | [1113-array-mutable-list-map-captures.md](1113-array-mutable-list-map-captures.md) |
| SPEC-1114 | archive | [1114-v2-direct-indexed-root.md](1114-v2-direct-indexed-root.md) |
| SPEC-1115 | archive | [1115-v2-element-assign-revisit-root.md](1115-v2-element-assign-revisit-root.md) |
| SPEC-1116 | archive | [1116-floating-inout-and-callback-compound-assignment.md](1116-floating-inout-and-callback-compound-assignment.md) |
| SPEC-1117 | archive | [1117-non-scalar-input-synchronous-map-captures.md](1117-non-scalar-input-synchronous-map-captures.md) |
| SPEC-1118 | archive | [1118-v2-borrow-local-and-field-element-writes.md](1118-v2-borrow-local-and-field-element-writes.md) |
| SPEC-1120 | archive | [1120-v2-copyable-exclusive-place-roots.md](1120-v2-copyable-exclusive-place-roots.md) |
| SPEC-1121 | archive | [1121-v2-copyable-elvis-borrowed-operands.md](1121-v2-copyable-elvis-borrowed-operands.md) |
| SPEC-1122 | archive | [1122-v2-shadow-fuzz-v2-shapes.md](1122-v2-shadow-fuzz-v2-shapes.md) |
| SPEC-1123 | archive | [1123-v2-destructure-and-field-bounded-exhaustive.md](1123-v2-destructure-and-field-bounded-exhaustive.md) |
| SPEC-1124 | archive | [1124-v2-cleanup-summary-and-trace-soundness.md](1124-v2-cleanup-summary-and-trace-soundness.md) |
| SPEC-1125 | archive | [1125-v2-kernel-cfg-differential-and-flags.md](1125-v2-kernel-cfg-differential-and-flags.md) |
| SPEC-1126 | archive | [1126-v2-immediate-release-and-return-flags.md](1126-v2-immediate-release-and-return-flags.md) |
| SPEC-1127 | archive | [1127-v2-receiver-and-return-origin-exhaustive.md](1127-v2-receiver-and-return-origin-exhaustive.md) |
| SPEC-1128 | archive | [1128-v2-graph-validation-contract.md](1128-v2-graph-validation-contract.md) |
| SPEC-1129 | archive | [1129-v2-linear-and-prior-move-contract.md](1129-v2-linear-and-prior-move-contract.md) |
| SPEC-1130 | archive | [1130-v2-cleanup-uniform-conditional-contract.md](1130-v2-cleanup-uniform-conditional-contract.md) |
| SPEC-1131 | archive | [1131-v2-cleanup-origins-contract.md](1131-v2-cleanup-origins-contract.md) |
| SPEC-1132 | archive | [1132-v2-ownership-borrows-and-fields-contract.md](1132-v2-ownership-borrows-and-fields-contract.md) |
| SPEC-1133 | archive | [1133-v2-cleanup-flags-and-verify-contract.md](1133-v2-cleanup-flags-and-verify-contract.md) |
| SPEC-1134 | archive | [1134-v2-field-reborrow-and-values-contract.md](1134-v2-field-reborrow-and-values-contract.md) |
| SPEC-1135 | archive | [1135-inout-and-callback-compound-assignment.md](1135-inout-and-callback-compound-assignment.md) |
| SPEC-1136 | archive | [1136-scalar-synchronous-map-captures.md](1136-scalar-synchronous-map-captures.md) |
| SPEC-1137 | archive | [1137-v1-generic-enum-floating-payload-equality.md](1137-v1-generic-enum-floating-payload-equality.md) |
| SPEC-1138 | archive | [1138-v1-value-class-embedded-floating-enum-equality.md](1138-v1-value-class-embedded-floating-enum-equality.md) |
| SPEC-1139 | archive | [1139-v1-copyable-nominal-elvis-and-signed-float-fallback.md](1139-v1-copyable-nominal-elvis-and-signed-float-fallback.md) |
| SPEC-1140 | archive | [1140-v1-nested-elvis-map-safe-call-field.md](1140-v1-nested-elvis-map-safe-call-field.md) |
| SPEC-1141 | archive | [1141-v1-copyable-char-nominal-nullable-when.md](1141-v1-copyable-char-nominal-nullable-when.md) |
| SPEC-1142 | archive | [1142-v1-copyable-value-class-param-safe-member.md](1142-v1-copyable-value-class-param-safe-member.md) |
| SPEC-1143 | archive | [1143-v1-constructor-null-literal-expected-nullable.md](1143-v1-constructor-null-literal-expected-nullable.md) |
| SPEC-1144 | archive | [1144-v1-floating-nullable-multi-arm-when.md](1144-v1-floating-nullable-multi-arm-when.md) |
| SPEC-1145 | archive | [1145-inout-scalar-compound-assignment.md](1145-inout-scalar-compound-assignment.md) |
| SPEC-1146 | archive | [1146-container-float-and-inout-array-compound-assignment.md](1146-container-float-and-inout-array-compound-assignment.md) |
| SPEC-1147 | archive | [1147-field-compound-assignment.md](1147-field-compound-assignment.md) |
| SPEC-1148 | archive | [1148-v2-return-origin-parameter-contract.md](1148-v2-return-origin-parameter-contract.md) |
| SPEC-1149 | archive | [1149-v2-cleanup-trace-replay-contract.md](1149-v2-cleanup-trace-replay-contract.md) |
| SPEC-1150 | archive | [1150-v2-destructure-edge-contract.md](1150-v2-destructure-edge-contract.md) |
| SPEC-1151 | archive | [1151-v2-ownership-thread-capture-contract.md](1151-v2-ownership-thread-capture-contract.md) |
| SPEC-1152 | archive | [1152-v2-ownership-copyable-and-slot-contract.md](1152-v2-ownership-copyable-and-slot-contract.md) |
| SPEC-1153 | archive | [1153-v2-ownership-analyze-vs-flow-parity.md](1153-v2-ownership-analyze-vs-flow-parity.md) |
| SPEC-1154 | archive | [1154-v2-ownership-loop-order-contract.md](1154-v2-ownership-loop-order-contract.md) |
| SPEC-1155 | archive | [1155-v2-ownership-loan-and-borrow-kind-contract.md](1155-v2-ownership-loan-and-borrow-kind-contract.md) |
| SPEC-1156 | archive | [1156-v2-return-origin-caller-contract.md](1156-v2-return-origin-caller-contract.md) |
| SPEC-1157 | archive | [1157-unit-return-synchronous-map.md](1157-unit-return-synchronous-map.md) |
| SPEC-1158 | archive | [1158-elvis-checked-scalar-conversion-fallback.md](1158-elvis-checked-scalar-conversion-fallback.md) |
| SPEC-1159 | archive | [1159-value-class-return-mutating-callbacks.md](1159-value-class-return-mutating-callbacks.md) |
| SPEC-1160 | archive | [1160-elvis-param-signed-literal-fallback.md](1160-elvis-param-signed-literal-fallback.md) |
| SPEC-1161 | archive | [1161-elvis-param-checked-scalar-conversion-fallback.md](1161-elvis-param-checked-scalar-conversion-fallback.md) |
| SPEC-1162 | archive | [1162-value-construction-expected-nullable.md](1162-value-construction-expected-nullable.md) |
| SPEC-1163 | archive | [1163-safe-member-nullable-value-class-param.md](1163-safe-member-nullable-value-class-param.md) |
| SPEC-1164 | archive | [1164-v2-field-reborrow-perm-contract.md](1164-v2-field-reborrow-perm-contract.md) |
| SPEC-1165 | archive | [1165-v2-field-values-diagnostics-contract.md](1165-v2-field-values-diagnostics-contract.md) |
| SPEC-1166 | archive | [1166-v2-cleanup-origins-merge-contract.md](1166-v2-cleanup-origins-merge-contract.md) |
| SPEC-1167 | archive | [1167-v2-ownership-scoped-loop-contract.md](1167-v2-ownership-scoped-loop-contract.md) |
| SPEC-1168 | archive | [1168-v2-cleanup-uniform-diamond-contract.md](1168-v2-cleanup-uniform-diamond-contract.md) |
| SPEC-1169 | archive | [1169-v2-field-call-shared-field-own-contract.md](1169-v2-field-call-shared-field-own-contract.md) |
| SPEC-1170 | archive | [1170-v2-ownership-element-index-contract.md](1170-v2-ownership-element-index-contract.md) |
| SPEC-1171 | archive | [1171-v2-ownership-closure-escape-move-contract.md](1171-v2-ownership-closure-escape-move-contract.md) |
| SPEC-1172 | archive | [1172-v2-ownership-replace-from-and-fresh-contract.md](1172-v2-ownership-replace-from-and-fresh-contract.md) |
| SPEC-1173 | archive | [1173-v2-ownership-scoped-flow-vs-dag-parity.md](1173-v2-ownership-scoped-flow-vs-dag-parity.md) |
| SPEC-1174 | archive | [1174-v2-ownership-mixed-cyclic-scoped-fuzz.md](1174-v2-ownership-mixed-cyclic-scoped-fuzz.md) |
| SPEC-1175 | archive | [1175-v1-elvis-initialized-local-signed-scalars.md](1175-v1-elvis-initialized-local-signed-scalars.md) |
| SPEC-1176 | archive | [1176-v1-nullable-copyable-nominal-multi-arm-when.md](1176-v1-nullable-copyable-nominal-multi-arm-when.md) |
| SPEC-1177 | archive | [1177-v1-result-nullable-copyable-nominal-ok.md](1177-v1-result-nullable-copyable-nominal-ok.md) |
| SPEC-1178 | archive | [1178-v1-copyable-elvis-result-propagation-fallback.md](1178-v1-copyable-elvis-result-propagation-fallback.md) |
| SPEC-1179 | archive | [1179-v1-result-value-class-error-scalar-unit-ok.md](1179-v1-result-value-class-error-scalar-unit-ok.md) |
| SPEC-1180 | archive | [1180-v1-result-error-value-class-chained-projection.md](1180-v1-result-error-value-class-chained-projection.md) |
| SPEC-1181 | archive | [1181-v1-result-nullable-copyable-nominal-propagation.md](1181-v1-result-nullable-copyable-nominal-propagation.md) |
| SPEC-1182 | archive | [1182-v1-copyable-enum-range-equality.md](1182-v1-copyable-enum-range-equality.md) |
| SPEC-1183 | archive | [1183-v1-copyable-enum-unit-payload-equality.md](1183-v1-copyable-enum-unit-payload-equality.md) |
| SPEC-1184 | archive | [1184-v1-result-nullable-scalar-error-propagation.md](1184-v1-result-nullable-scalar-error-propagation.md) |
| SPEC-1185 | archive | [1185-v1-embedded-enum-unit-payload-equality.md](1185-v1-embedded-enum-unit-payload-equality.md) |
| SPEC-1186 | archive | [1186-v1-nullable-integer-when-range.md](1186-v1-nullable-integer-when-range.md) |
| SPEC-1187 | archive | [1187-v1-copyable-enum-nullable-scalar-float-equality.md](1187-v1-copyable-enum-nullable-scalar-float-equality.md) |
| SPEC-1188 | archive | [1188-v1-closed-generic-enum-unit-nullable-equality.md](1188-v1-closed-generic-enum-unit-nullable-equality.md) |
| SPEC-1189 | archive | [1189-v1-nullable-integer-when-range.md](1189-v1-nullable-integer-when-range.md) |
| SPEC-1190 | archive | [1190-v1-string-when-interpolated-and-borrowed-candidates.md](1190-v1-string-when-interpolated-and-borrowed-candidates.md) |
| SPEC-1191 | archive | [1191-v1-string-when-call-candidates.md](1191-v1-string-when-call-candidates.md) |
| SPEC-1192 | archive | [1192-v1-copyable-parameter-elvis-positions.md](1192-v1-copyable-parameter-elvis-positions.md) |
| SPEC-1193 | archive | [1193-v1-expression-body-owned-elvis.md](1193-v1-expression-body-owned-elvis.md) |
| SPEC-1194 | archive | [1194-v1-nullable-copyable-enum-when.md](1194-v1-nullable-copyable-enum-when.md) |
| SPEC-1195 | archive | [1195-v1-safe-call-closed-builtin-member-l0080.md](1195-v1-safe-call-closed-builtin-member-l0080.md) |
| SPEC-1196 | archive | [1196-v1-safe-unary-integer-operations.md](1196-v1-safe-unary-integer-operations.md) |
| SPEC-1197 | archive | [1197-v1-copyable-value-class-when.md](1197-v1-copyable-value-class-when.md) |
| SPEC-1198 | archive | [1198-v2-receiver-call-and-return-contract.md](1198-v2-receiver-call-and-return-contract.md) |
| SPEC-1199 | archive | [1199-v2-ownership-prior-move-contract.md](1199-v2-ownership-prior-move-contract.md) |
| SPEC-1200 | archive | [1200-v2-destructure-temporary-and-order-contract.md](1200-v2-destructure-temporary-and-order-contract.md) |
| SPEC-1201 | archive | [1201-v2-field-reborrow-multi-arg-contract.md](1201-v2-field-reborrow-multi-arg-contract.md) |
| SPEC-1202 | archive | [1202-v2-field-values-transfer-sequence-contract.md](1202-v2-field-values-transfer-sequence-contract.md) |
| SPEC-1203 | archive | [1203-v2-graph-validation-edges-contract.md](1203-v2-graph-validation-edges-contract.md) |
| SPEC-1204 | archive | [1204-v2-cleanup-replace-and-call-trace-contract.md](1204-v2-cleanup-replace-and-call-trace-contract.md) |
| SPEC-1205 | archive | [1205-v2-ownership-evaluation-order-contract.md](1205-v2-ownership-evaluation-order-contract.md) |
| SPEC-1206 | archive | [1206-v2-return-origin-caller-order-and-wrapper-scope-contract.md](1206-v2-return-origin-caller-order-and-wrapper-scope-contract.md) |
| SPEC-1207 | archive | [1207-v2-ownership-evaluation-order-advanced-contract.md](1207-v2-ownership-evaluation-order-advanced-contract.md) |
| SPEC-1208 | archive | [1208-v2-return-origin-cross-unit-and-param-deep-contract.md](1208-v2-return-origin-cross-unit-and-param-deep-contract.md) |
| SPEC-1209 | archive | [1209-v1-non-null-string-when-borrowed-candidate.md](1209-v1-non-null-string-when-borrowed-candidate.md) |
| SPEC-1210 | archive | [1210-v1-non-null-string-when-literal-concat.md](1210-v1-non-null-string-when-literal-concat.md) |
| SPEC-1211 | archive | [1211-v1-nullable-string-when-arm-narrowing.md](1211-v1-nullable-string-when-arm-narrowing.md) |
| SPEC-1212 | archive | [1212-v1-nullable-string-when-literal-concat.md](1212-v1-nullable-string-when-literal-concat.md) |
| SPEC-1213 | archive | [1213-v1-mutating-map-value-class-return.md](1213-v1-mutating-map-value-class-return.md) |
| SPEC-1214 | archive | [1214-v1-copyable-enum-value-payload-nullable-fields.md](1214-v1-copyable-enum-value-payload-nullable-fields.md) |
| SPEC-1215 | archive | [1215-v1-generic-value-class-nested-nominal-equatable.md](1215-v1-generic-value-class-nested-nominal-equatable.md) |
| SPEC-1216 | archive | [1216-v1-result-nullable-unit-propagation.md](1216-v1-result-nullable-unit-propagation.md) |
| SPEC-1217 | archive | [1217-v1-elvis-scalar-binary-fallback.md](1217-v1-elvis-scalar-binary-fallback.md) |
| SPEC-1218 | archive | [1218-v1-elvis-scalar-unary-bitwise-fallback.md](1218-v1-elvis-scalar-unary-bitwise-fallback.md) |
| SPEC-1219 | archive | [1219-v1-boolean-elvis-logic-and-comparison.md](1219-v1-boolean-elvis-logic-and-comparison.md) |
| SPEC-1220 | archive | [1220-v1-equatable-unit-equality.md](1220-v1-equatable-unit-equality.md) |
| SPEC-1221 | archive | [1221-v1-equatable-integer-range-equality.md](1221-v1-equatable-integer-range-equality.md) |
| SPEC-1222 | archive | [1222-v1-nullable-copyable-nominal-equality.md](1222-v1-nullable-copyable-nominal-equality.md) |
| SPEC-1223 | archive | [1223-v1-nullable-copyable-nominal-equatable-bound.md](1223-v1-nullable-copyable-nominal-equatable-bound.md) |
| SPEC-1224 | archive | [1224-v1-nullable-integer-range-inline-storage.md](1224-v1-nullable-integer-range-inline-storage.md) |
| SPEC-1225 | archive | [1225-v1-nullable-integer-range-equality-and-equatable.md](1225-v1-nullable-integer-range-equality-and-equatable.md) |
| SPEC-1226 | archive | [1226-v1-safe-builtin-to-string-calls.md](1226-v1-safe-builtin-to-string-calls.md) |
| SPEC-1227 | archive | [1227-v1-safe-call-nested-null-branch-args.md](1227-v1-safe-call-nested-null-branch-args.md) |
| SPEC-1228 | archive | [1228-v1-elvis-nullable-scalar-call-args.md](1228-v1-elvis-nullable-scalar-call-args.md) |
| SPEC-1229 | archive | [1229-v1-elvis-string-interpolation.md](1229-v1-elvis-string-interpolation.md) |
| SPEC-1230 | archive | [1230-v1-elvis-if-cond-when-subject.md](1230-v1-elvis-if-cond-when-subject.md) |
| SPEC-1231 | archive | [1231-v1-elvis-closed-string-borrow-arg.md](1231-v1-elvis-closed-string-borrow-arg.md) |
| SPEC-1233 | archive | [1233-v1-elvis-copyable-field-and-expr-arg-fallback.md](1233-v1-elvis-copyable-field-and-expr-arg-fallback.md) |
| SPEC-1234 | archive | [1234-v1-elvis-scalar-binary-conversions-calls-fields.md](1234-v1-elvis-scalar-binary-conversions-calls-fields.md) |
| SPEC-1235 | archive | [1235-v1-elvis-var-init-and-expr-body-equality.md](1235-v1-elvis-var-init-and-expr-body-equality.md) |
| SPEC-1236 | archive | [1236-v1-elvis-var-assignment.md](1236-v1-elvis-var-assignment.md) |
| SPEC-1237 | archive | [1237-v1-elvis-expr-body-if-and-when.md](1237-v1-elvis-expr-body-if-and-when.md) |
| SPEC-1238 | archive | [1238-v1-elvis-scalar-if-fallback.md](1238-v1-elvis-scalar-if-fallback.md) |
| SPEC-1239 | archive | [1239-v1-elvis-scalar-when-fallback.md](1239-v1-elvis-scalar-when-fallback.md) |
| SPEC-1240 | archive | [1240-v1-elvis-non-scalar-if-when-fallback.md](1240-v1-elvis-non-scalar-if-when-fallback.md) |
| SPEC-1241 | archive | [1241-v1-elvis-copyable-control-lhs.md](1241-v1-elvis-copyable-control-lhs.md) |
| SPEC-1242 | archive | [1242-v1-elvis-field-cond-expr-when-subject.md](1242-v1-elvis-field-cond-expr-when-subject.md) |
| SPEC-1243 | archive | [1243-v1-elvis-nested-elvis-in-fallback.md](1243-v1-elvis-nested-elvis-in-fallback.md) |
| SPEC-1244 | archive | [1244-v1-elvis-scalar-call-expr-args.md](1244-v1-elvis-scalar-call-expr-args.md) |
| SPEC-1245 | archive | [1245-v1-elvis-string-concat-operand.md](1245-v1-elvis-string-concat-operand.md) |
| SPEC-1246 | archive | [1246-v1-elvis-if-when-block-val-fallback.md](1246-v1-elvis-if-when-block-val-fallback.md) |
| SPEC-1247 | archive | [1247-v1-boolean-elvis-field-projections.md](1247-v1-boolean-elvis-field-projections.md) |
| SPEC-1248 | archive | [1248-v1-boolean-elvis-nested-checked-elvis.md](1248-v1-boolean-elvis-nested-checked-elvis.md) |
| SPEC-1249 | archive | [1249-chained-owned-call-elvis.md](1249-chained-owned-call-elvis.md) |
| SPEC-1262 | archive | [1262-v1-n02-string-when-concat-candidates.md](1262-v1-n02-string-when-concat-candidates.md) |
| SPEC-1263 | archive | [1263-v1-n02-string-when-local-val-candidates.md](1263-v1-n02-string-when-local-val-candidates.md) |
| SPEC-1264 | archive | [1264-v1-n02-string-when-if-when-candidates.md](1264-v1-n02-string-when-if-when-candidates.md) |
| SPEC-1265 | archive | [1265-v1-n02-string-when-elvis-candidates.md](1265-v1-n02-string-when-elvis-candidates.md) |
| SPEC-1266 | archive | [1266-v1-n02-string-when-diverging-candidates.md](1266-v1-n02-string-when-diverging-candidates.md) |
| SPEC-1267 | archive | [1267-v1-n08-inout-receiver-prefix-string-propagation.md](1267-v1-n08-inout-receiver-prefix-string-propagation.md) |
| SPEC-1268 | archive | [1268-v1-l1-enum-nullable-range-equality.md](1268-v1-l1-enum-nullable-range-equality.md) |
| SPEC-1269 | archive | [1269-v1-l1-enum-nested-value-class-equality.md](1269-v1-l1-enum-nested-value-class-equality.md) |
| SPEC-1270 | archive | [1270-v1-l1-enum-generic-value-class-equality.md](1270-v1-l1-enum-generic-value-class-equality.md) |
| SPEC-1271 | archive | [1271-v1-l1-enum-nullable-value-class-equality.md](1271-v1-l1-enum-nullable-value-class-equality.md) |
| SPEC-1272 | archive | [1272-v1-l1-enum-nullable-range-equatable-bound.md](1272-v1-l1-enum-nullable-range-equatable-bound.md) |
| SPEC-1273 | archive | [1273-v1-l1-enum-nested-nullable-value-class-equatable-bound.md](1273-v1-l1-enum-nested-nullable-value-class-equatable-bound.md) |
| SPEC-1274 | archive | [1274-v1-l1-enum-generic-value-class-equatable-bound.md](1274-v1-l1-enum-generic-value-class-equatable-bound.md) |
| SPEC-1275 | archive | [1275-v1-l1-embedded-enum-range-equatable-bound.md](1275-v1-l1-embedded-enum-range-equatable-bound.md) |
| SPEC-1276 | archive | [1276-v1-l1-generic-enum-range-equatable-bound.md](1276-v1-l1-generic-enum-range-equatable-bound.md) |
| SPEC-1277 | archive | [1277-v1-l1-generic-enum-value-class-payload-equatable.md](1277-v1-l1-generic-enum-value-class-payload-equatable.md) |
| SPEC-1278 | archive | [1278-v1-l1-move-value-class-string-equality.md](1278-v1-l1-move-value-class-string-equality.md) |
| SPEC-1279 | archive | [1279-v1-l1-move-enum-string-equality.md](1279-v1-l1-move-enum-string-equality.md) |
| SPEC-1281 | archive | [1281-v1-l20-signed-literal-elvis-if-when-fallbacks.md](1281-v1-l20-signed-literal-elvis-if-when-fallbacks.md) |
| SPEC-1282 | archive | [1282-v1-l20-nested-elvis-scalar-expression-operands.md](1282-v1-l20-nested-elvis-scalar-expression-operands.md) |
| SPEC-1283 | archive | [1283-v1-n08-inout-receiver-result-propagation.md](1283-v1-n08-inout-receiver-result-propagation.md) |
| SPEC-1284 | archive | [1284-v1-n08-enum-case-string-field-interpolation.md](1284-v1-n08-enum-case-string-field-interpolation.md) |
| SPEC-1285 | archive | [1285-v1-l20-nested-elvis-diverging-rhs.md](1285-v1-l20-nested-elvis-diverging-rhs.md) |
| SPEC-1286 | archive | [1286-v1-l1-value-class-string-display.md](1286-v1-l1-value-class-string-display.md) |
| SPEC-1287 | archive | [1287-v1-l1-generic-value-string-map-keys.md](1287-v1-l1-generic-value-string-map-keys.md) |
| SPEC-1288 | archive | [1288-v1-l1-generic-enum-string-map-keys.md](1288-v1-l1-generic-enum-string-map-keys.md) |
| SPEC-1289 | archive | [1289-v1-l20-map-remove-elvis.md](1289-v1-l20-map-remove-elvis.md) |
| SPEC-1290 | archive | [1290-v1-l1-generic-enum-value-payload-map-keys.md](1290-v1-l1-generic-enum-value-payload-map-keys.md) |
| SPEC-1291 | archive | [1291-v1-l20-chained-map-remove-elvis.md](1291-v1-l20-chained-map-remove-elvis.md) |
| SPEC-1292 | archive | [1292-v1-l20-inout-mutable-map-put-remove-elvis.md](1292-v1-l20-inout-mutable-map-put-remove-elvis.md) |
| SPEC-1293 | archive | [1293-v1-l20-inout-mutable-map-read-ops-subscript-write.md](1293-v1-l20-inout-mutable-map-read-ops-subscript-write.md) |
| SPEC-1294 | archive | [1294-v1-l1-generic-enum-range-map-keys.md](1294-v1-l1-generic-enum-range-map-keys.md) |
| SPEC-1295 | archive | [1295-inout-mutable-list-mutating-ops.md](1295-inout-mutable-list-mutating-ops.md) |
| SPEC-1296 | archive | [1296-mutable-list-field-mutating-ops.md](1296-mutable-list-field-mutating-ops.md) |
| SPEC-1297 | archive | [1297-mutable-list-field-add.md](1297-mutable-list-field-add.md) |
| SPEC-1298 | archive | [1298-inout-mutable-list-index-assignment.md](1298-inout-mutable-list-index-assignment.md) |
| SPEC-1299 | archive | [1299-container-field-index-assignment.md](1299-container-field-index-assignment.md) |
| SPEC-1300 | archive | [1300-v1-l1-move-nullable-string-equality.md](1300-v1-l1-move-nullable-string-equality.md) |
| SPEC-1301 | archive | [1301-v1-l1-move-nullable-value-class-fields-equality.md](1301-v1-l1-move-nullable-value-class-fields-equality.md) |
| SPEC-1302 | archive | [1302-v1-l1-top-level-nullable-move-value-class-equality.md](1302-v1-l1-top-level-nullable-move-value-class-equality.md) |
| SPEC-1303 | archive | [1303-v1-l1-generic-equatable-move-equality.md](1303-v1-l1-generic-equatable-move-equality.md) |
| SPEC-1304 | archive | [1304-v1-l1-move-nullable-equatable-bound.md](1304-v1-l1-move-nullable-equatable-bound.md) |
| SPEC-1305 | archive | [1305-v1-l1-top-level-nullable-move-equatable-bound.md](1305-v1-l1-top-level-nullable-move-equatable-bound.md) |
| SPEC-1306 | archive | [1306-v1-l1-move-value-float-equatable-bound.md](1306-v1-l1-move-value-float-equatable-bound.md) |
| SPEC-1307 | archive | [1307-v1-l1-generic-move-value-equatable-bound.md](1307-v1-l1-generic-move-value-equatable-bound.md) |
| SPEC-1308 | archive | [1308-v1-l1-nullable-move-enum-construction.md](1308-v1-l1-nullable-move-enum-construction.md) |
| SPEC-1309 | archive | [1309-v1-n02-nullable-move-enum-when.md](1309-v1-n02-nullable-move-enum-when.md) |
| SPEC-1318 | archive | [1318-v1-n03-elvis-pure-fallback-operands.md](1318-v1-n03-elvis-pure-fallback-operands.md) |
| SPEC-1319 | archive | [1319-v1-n08-closed-result-payload-propagation.md](1319-v1-n08-closed-result-payload-propagation.md) |
| SPEC-1320 | archive | [1320-v1-l1-mixed-nullable-nominal-equality.md](1320-v1-l1-mixed-nullable-nominal-equality.md) |
| SPEC-1321 | archive | [1321-v1-l20-unit-element-writes.md](1321-v1-l20-unit-element-writes.md) |
| SPEC-1322 | archive | [1322-v1-n03-nullable-inline-boundaries.md](1322-v1-n03-nullable-inline-boundaries.md) |
| SPEC-1323 | archive | [1323-v1-n03-narrowing-after-exit.md](1323-v1-n03-narrowing-after-exit.md) |
| SPEC-1324 | archive | [1324-v1-l1-move-only-equality-early-exit.md](1324-v1-l1-move-only-equality-early-exit.md) |
| SPEC-1325 | archive | [1325-v1-v4-loop-unused-value-drop.md](1325-v1-v4-loop-unused-value-drop.md) |
| SPEC-1326 | archive | [1326-v1-n03-core-readonly-members.md](1326-v1-n03-core-readonly-members.md) |
| SPEC-1327 | archive | [1327-v1-v4-generated-loop-carried.md](1327-v1-v4-generated-loop-carried.md) |
| SPEC-1328 | archive | [1328-v1-l20-container-safe-mutation.md](1328-v1-l20-container-safe-mutation.md) |
| SPEC-1329 | archive | [1329-v1-s3-inplace-sort.md](1329-v1-s3-inplace-sort.md) |
| SPEC-1330 | archive | [1330-e5-second-layered-review.md](1330-e5-second-layered-review.md) |
| SPEC-1331 | archive | [1331-when-else-ownership.md](1331-when-else-ownership.md) |
| SPEC-1332 | archive | [1332-extension-lookup-by-receiver.md](1332-extension-lookup-by-receiver.md) |
| SPEC-1333 | archive | [1333-moveonly-element-reads.md](1333-moveonly-element-reads.md) |
| SPEC-1334 | archive | [1334-narrowed-nullable-moves.md](1334-narrowed-nullable-moves.md) |
| SPEC-1350 | archive | [1350-v1-v4-generated-general-lowering.md](1350-v1-v4-generated-general-lowering.md) |
| SPEC-1351 | archive | [1351-v1-n08-map-payload-size-borrow.md](1351-v1-n08-map-payload-size-borrow.md) |
| SPEC-1360 | archive | [1360-v1-n04-nested-borrowed-callback-captures.md](1360-v1-n04-nested-borrowed-callback-captures.md) |
| SPEC-1361 | archive | [1361-v1-n04-shared-receiver-capture.md](1361-v1-n04-shared-receiver-capture.md) |
| SPEC-1362 | archive | [1362-v1-n04-subject-when-callable-selection.md](1362-v1-n04-subject-when-callable-selection.md) |
| SPEC-1363 | archive | [1363-v1-n04-selected-callable-borrow-argument.md](1363-v1-n04-selected-callable-borrow-argument.md) |
| SPEC-1364 | archive | [1364-v1-n03-owned-null-guard.md](1364-v1-n03-owned-null-guard.md) |
| SPEC-1365 | archive | [1365-v1-n03-narrowed-owner-move.md](1365-v1-n03-narrowed-owner-move.md) |
| SPEC-1366 | archive | [1366-v1-n03-owned-call-result-fields.md](1366-v1-n03-owned-call-result-fields.md) |
| SPEC-1367 | archive | [1367-v1-n03-narrowed-container-for.md](1367-v1-n03-narrowed-container-for.md) |
| SPEC-1368 | archive | [1368-v1-n03-narrowed-container-mutation.md](1368-v1-n03-narrowed-container-mutation.md) |
| SPEC-1369 | archive | [1369-v1-n03-read-only-elvis-fallback.md](1369-v1-n03-read-only-elvis-fallback.md) |
| SPEC-1370 | archive | [1370-v1-l2-value-class-scalar-field-chains.md](1370-v1-l2-value-class-scalar-field-chains.md) |
| SPEC-1371 | archive | [1371-v1-l2-nested-string-field-borrows.md](1371-v1-l2-nested-string-field-borrows.md) |
| SPEC-1372 | archive | [1372-v1-n03-elvis-branch-local-calls.md](1372-v1-n03-elvis-branch-local-calls.md) |
| SPEC-1373 | archive | [1373-v1-n03-nullable-string-field-clone.md](1373-v1-n03-nullable-string-field-clone.md) |
| SPEC-1374 | archive | [1374-v1-n08-result-payload-value-fields.md](1374-v1-n08-result-payload-value-fields.md) |
| SPEC-1375 | archive | [1375-v1-n03-everyday-reads.md](1375-v1-n03-everyday-reads.md) |
| SPEC-1376 | archive | [1376-v1-n03-nullable-when-arms.md](1376-v1-n03-nullable-when-arms.md) |
| SPEC-1377 | archive | [1377-v1-n03-narrowed-object-mutation.md](1377-v1-n03-narrowed-object-mutation.md) |
| SPEC-1378 | archive | [1378-v1-n03-narrowed-captures.md](1378-v1-n03-narrowed-captures.md) |
| SPEC-1379 | archive | [1379-v1-n03-joined-temporaries.md](1379-v1-n03-joined-temporaries.md) |
| SPEC-1380 | archive | [1380-v1-element-field-access.md](1380-v1-element-field-access.md) |
| SPEC-1381 | archive | [1381-readonly-borrow-var-cursor.md](1381-readonly-borrow-var-cursor.md) |
| SPEC-1382 | archive | [1382-v1-n08-result-owned-handles.md](1382-v1-n08-result-owned-handles.md) |
| SPEC-1383 | archive | [1383-v1-n08-result-function-payload.md](1383-v1-n08-result-function-payload.md) |
| SPEC-1384 | archive | [1384-v1-n03-named-elvis-exit.md](1384-v1-n03-named-elvis-exit.md) |
| SPEC-1385 | archive | [1385-v1-n08-generic-result-propagation.md](1385-v1-n08-generic-result-propagation.md) |
| SPEC-1386 | archive | [1386-v1-n03-named-elvis-value.md](1386-v1-n03-named-elvis-value.md) |
| SPEC-1387 | archive | [1387-v1-n03-narrowed-inout-fields.md](1387-v1-n03-narrowed-inout-fields.md) |
| SPEC-1388 | archive | [1388-v1-hashable-map-keys.md](1388-v1-hashable-map-keys.md) |
| SPEC-1389 | archive | [1389-when-map-range-membership.md](1389-when-map-range-membership.md) |
| SPEC-1390 | archive | [1390-v1-enum-equality-layouts.md](1390-v1-enum-equality-layouts.md) |
| SPEC-1391 | archive | [1391-returned-closure-lexical-drop.md](1391-returned-closure-lexical-drop.md) |
| SPEC-1392 | archive | [1392-v1-field-containers.md](1392-v1-field-containers.md) |
| SPEC-1393 | archive | [1393-v1-n03-tested-fields.md](1393-v1-n03-tested-fields.md) |
| SPEC-1394 | archive | [1394-v1-n03-nullable-value-class.md](1394-v1-n03-nullable-value-class.md) |
| SPEC-1395 | archive | [1395-v1-n03-loop-binding-narrowing.md](1395-v1-n03-loop-binding-narrowing.md) |
| SPEC-1396 | archive | [1396-v1-n08-unit-value.md](1396-v1-n08-unit-value.md) |
| SPEC-1397 | archive | [1397-v1-container-equality.md](1397-v1-container-equality.md) |
| SPEC-1398 | archive | [1398-v1-l20-first-last-or-null.md](1398-v1-l20-first-last-or-null.md) |
| SPEC-1399 | archive | [1399-v1-n03-elvis-call-left.md](1399-v1-n03-elvis-call-left.md) |
| SPEC-1400 | archive | [1400-v1-n03-nullable-range-elvis.md](1400-v1-n03-nullable-range-elvis.md) |
| SPEC-1401 | archive | [1401-v1-n03-move-enum-owned-elvis.md](1401-v1-n03-move-enum-owned-elvis.md) |
| SPEC-1402 | archive | [1402-v1-n03-nullable-range-elvis-literal-rhs.md](1402-v1-n03-nullable-range-elvis-literal-rhs.md) |
| SPEC-1403 | archive | [1403-v1-n03-nullable-container-map-elvis.md](1403-v1-n03-nullable-container-map-elvis.md) |
| SPEC-1404 | archive | [1404-v1-n03-nullable-char-safe-code.md](1404-v1-n03-nullable-char-safe-code.md) |
| SPEC-1405 | archive | [1405-v1-n03-nullable-container-map-safe-size.md](1405-v1-n03-nullable-container-map-safe-size.md) |
| SPEC-1406 | archive | [1406-v1-n03-nullable-borrowed-container-map-safe-size.md](1406-v1-n03-nullable-borrowed-container-map-safe-size.md) |
| SPEC-1407 | archive | [1407-v1-n03-nullable-string-range-safe-members.md](1407-v1-n03-nullable-string-range-safe-members.md) |
| SPEC-1409 | archive | [1409-m1-k02-window-four.md](1409-m1-k02-window-four.md) |
| SPEC-1410 | archive | [1410-k02-eligibility.md](1410-k02-eligibility.md) |
| SPEC-1411 | archive | [1411-k03-consecutive-inout.md](1411-k03-consecutive-inout.md) |
| SPEC-1412 | archive | [1412-k04-branch-reinit.md](1412-k04-branch-reinit.md) |
| SPEC-1413 | archive | [1413-package-resolution-contract.md](1413-package-resolution-contract.md) |
| SPEC-1414 | archive | [1414-koven-project-driver.md](1414-koven-project-driver.md) |
| SPEC-1415 | archive | [1415-dual-tool-preview-contract.md](1415-dual-tool-preview-contract.md) |
| SPEC-1417 | archive | [1417-k02-independent-equivalence.md](1417-k02-independent-equivalence.md) |
| SPEC-1418 | archive | [1418-offline-package-resolver.md](1418-offline-package-resolver.md) |
| SPEC-1419 | archive | [1419-pinned-git-snapshot.md](1419-pinned-git-snapshot.md) |
| SPEC-1420 | archive | [1420-offline-registry-source-index.md](1420-offline-registry-source-index.md) |
| SPEC-1421 | archive | [1421-k02-rejected-unit-evidence.md](1421-k02-rejected-unit-evidence.md) |
| SPEC-1422 | archive | [1422-locked-project-driver.md](1422-locked-project-driver.md) |
| SPEC-1423 | archive | [1423-private-registry-consumer.md](1423-private-registry-consumer.md) |
| SPEC-1424 | archive | [1424-v1-survey-repairs.md](1424-v1-survey-repairs.md) |
| SPEC-1430 | archive | [1430-v1-callback-compound-assignment-unit.md](1430-v1-callback-compound-assignment-unit.md) |
| SPEC-1431 | archive | [1431-stream-bytes-char-whitespace.md](1431-stream-bytes-char-whitespace.md) |
| SPEC-1432 | archive | [1432-positioned-file-write-and-sync.md](1432-positioned-file-write-and-sync.md) |
| SPEC-1433 | archive | [1433-k02-takeover-review.md](1433-k02-takeover-review.md) |
| SPEC-1434 | archive | [1434-offline-source-delivery.md](1434-offline-source-delivery.md) |
| SPEC-1435 | archive | [1435-dual-tool-preview.md](1435-dual-tool-preview.md) |
| SPEC-1436 | archive | [1436-registry-publication.md](1436-registry-publication.md) |
| SPEC-1437 | archive | [1437-ledger-reports-and-word-counts.md](1437-ledger-reports-and-word-counts.md) |
| SPEC-1438 | archive | [1438-k02-unit-fallback.md](1438-k02-unit-fallback.md) |
| SPEC-1439 | archive | [1439-k02-entry-parity.md](1439-k02-entry-parity.md) |
| SPEC-1440 | archive | [1440-k02-cost-evidence.md](1440-k02-cost-evidence.md) |
| SPEC-1441 | archive | [1441-k04-native-replay.md](1441-k04-native-replay.md) |
| SPEC-1442 | archive | [1442-k03-native-inout.md](1442-k03-native-inout.md) |
| SPEC-1443 | archive | [1443-k02-multifile.md](1443-k02-multifile.md) |
| SPEC-1444 | archive | [1444-survey-byte-streams.md](1444-survey-byte-streams.md) |
| SPEC-1445 | archive | [1445-k02-whole-move-matrix.md](1445-k02-whole-move-matrix.md) |
| SPEC-1459 | archive | [1459-v1-stream-replay.md](1459-v1-stream-replay.md) |
| SPEC-1463 | archive | [1463-v1-text-replay.md](1463-v1-text-replay.md) |
| SPEC-1473 | archive | [1473-v1-record-replay.md](1473-v1-record-replay.md) |
| SPEC-1478 | archive | [1478-v1-report-replay.md](1478-v1-report-replay.md) |
| SPEC-1490 | archive | [1490-v1-codec-cli-replay.md](1490-v1-codec-cli-replay.md) |
| SPEC-1494 | archive | [1494-v1-ledger-terminal.md](1494-v1-ledger-terminal.md) |
| SPEC-1495 | archive | [1495-v1-period-replay.md](1495-v1-period-replay.md) |
| SPEC-1496 | archive | [1496-v1-terminal-replay.md](1496-v1-terminal-replay.md) |
| SPEC-1497 | archive | [1497-v1-exchange-patterns.md](1497-v1-exchange-patterns.md) |
| SPEC-1498 | archive | [1498-v1-rust-book.md](1498-v1-rust-book.md) |
| SPEC-1499 | archive | [1499-v1-ledger-positions.md](1499-v1-ledger-positions.md) |
| SPEC-1500 | archive | [1500-v1-leveldb-log.md](1500-v1-leveldb-log.md) |
| SPEC-1501 | archive | [1501-v1-clox-repl.md](1501-v1-clox-repl.md) |
| SPEC-1502 | archive | [1502-v1-xsv-join.md](1502-v1-xsv-join.md) |
| SPEC-1503 | archive | [1503-v1-ledger-revaluation.md](1503-v1-ledger-revaluation.md) |
| SPEC-1504 | archive | [1504-v1-ledger-history-jq-files.md](1504-v1-ledger-history-jq-files.md) |
| SPEC-1520 | archive | [1520-v1-s3-iterate-places.md](1520-v1-s3-iterate-places.md) |
| SPEC-1521 | archive | [1521-v1-s3-borrowed-result-reads.md](1521-v1-s3-borrowed-result-reads.md) |
| SPEC-1522 | archive | [1522-v1-n03-excluded-case-payload.md](1522-v1-n03-excluded-case-payload.md) |
| SPEC-1523 | archive | [1523-v1-accepted-source-lowering.md](1523-v1-accepted-source-lowering.md) |
| SPEC-1524 | archive | [1524-v1-recursive-container-storage.md](1524-v1-recursive-container-storage.md) |
| SPEC-1525 | archive | [1525-v1-n03-nullable-owner-fields.md](1525-v1-n03-nullable-owner-fields.md) |
| SPEC-1526 | archive | [1526-v1-program-replay.md](1526-v1-program-replay.md) |
| SPEC-1527 | archive | [1527-v1-input-replay.md](1527-v1-input-replay.md) |
| SPEC-1528 | archive | [1528-v1-stream-costs.md](1528-v1-stream-costs.md) |
| SPEC-1529 | archive | [1529-v1-grouped-reports-and-file-inputs.md](1529-v1-grouped-reports-and-file-inputs.md) |
| SPEC-1530 | archive | [1530-v1-ledger-report-coverage.md](1530-v1-ledger-report-coverage.md) |
| SPEC-1531 | archive | [1531-v1-decimal-and-redirection.md](1531-v1-decimal-and-redirection.md) |
| SPEC-1532 | archive | [1532-v1-schedules-and-bolt-flags.md](1532-v1-schedules-and-bolt-flags.md) |
| SPEC-1533 | archive | [1533-v1-mapreduce-events.md](1533-v1-mapreduce-events.md) |
| SPEC-1534 | archive | [1534-v1-ledger-eval.md](1534-v1-ledger-eval.md) |
| SPEC-1535 | archive | [1535-v1-clox-recording.md](1535-v1-clox-recording.md) |
| SPEC-1536 | archive | [1536-v1-ledger-calls.md](1536-v1-ledger-calls.md) |
| SPEC-1537 | archive | [1537-v1-ledger-context.md](1537-v1-ledger-context.md) |
| SPEC-1538 | archive | [1538-v1-clox-captures.md](1538-v1-clox-captures.md) |
| SPEC-1539 | archive | [1539-v1-collection-outputs.md](1539-v1-collection-outputs.md) |
| SPEC-1540 | archive | [1540-v1-command-http.md](1540-v1-command-http.md) |
| SPEC-1541 | archive | [1541-v1-terminal-search.md](1541-v1-terminal-search.md) |
| SPEC-1542 | archive | [1542-v1-ledger-session.md](1542-v1-ledger-session.md) |
| SPEC-1543 | archive | [1543-v1-command-inputs.md](1543-v1-command-inputs.md) |
| SPEC-1544 | archive | [1544-v1-clox-and-ties.md](1544-v1-clox-and-ties.md) |
| SPEC-1545 | archive | [1545-v1-command-errors.md](1545-v1-command-errors.md) |
| SPEC-1546 | archive | [1546-v1-slice-stats-graph.md](1546-v1-slice-stats-graph.md) |
| SPEC-1547 | archive | [1547-v1-leveldb-snapshot.md](1547-v1-leveldb-snapshot.md) |
| SPEC-1548 | archive | [1548-v1-png-pigz.md](1548-v1-png-pigz.md) |
| SPEC-1549 | archive | [1549-v1-ledger-lots.md](1549-v1-ledger-lots.md) |
| SPEC-1550 | archive | [1550-v1-ledger-matching.md](1550-v1-ledger-matching.md) |
| SPEC-1560 | archive | [1560-v1-single-nullable-layout.md](1560-v1-single-nullable-layout.md) |
| SPEC-1561 | archive | [1561-v1-nullable-owner-delivery.md](1561-v1-nullable-owner-delivery.md) |
| SPEC-1562 | archive | [1562-v1-closure-delivery.md](1562-v1-closure-delivery.md) |
| SPEC-1563 | archive | [1563-v1-place-and-temporary-operands.md](1563-v1-place-and-temporary-operands.md) |
| SPEC-1564 | archive | [1564-v1-exit-joins-and-case-payloads.md](1564-v1-exit-joins-and-case-payloads.md) |
| SPEC-1565 | archive | [1565-v1-generic-value-results.md](1565-v1-generic-value-results.md) |
| SPEC-1566 | archive | [1566-v1-borrow-aliases-and-payload-loans.md](1566-v1-borrow-aliases-and-payload-loans.md) |
| SPEC-1567 | archive | [1567-v1-closure-forwarding-and-capture.md](1567-v1-closure-forwarding-and-capture.md) |
| SPEC-1568 | archive | [1568-v1-remaining-sources.md](1568-v1-remaining-sources.md) |
| SPEC-1569 | archive | [1569-v1-adjacent-gaps.md](1569-v1-adjacent-gaps.md) |
| SPEC-1570 | archive | [1570-v1-bound-mutating-closures.md](1570-v1-bound-mutating-closures.md) |
| SPEC-1571 | archive | [1571-v1-remaining-expressions.md](1571-v1-remaining-expressions.md) |
| SPEC-1572 | archive | [1572-v1-element-receivers.md](1572-v1-element-receivers.md) |
| SPEC-1573 | archive | [1573-v1-loop-closures.md](1573-v1-loop-closures.md) |
| SPEC-1574 | archive | [1574-v1-element-inner-containers.md](1574-v1-element-inner-containers.md) |
| SPEC-1575 | archive | [1575-v1-nullable-value-places.md](1575-v1-nullable-value-places.md) |
| SPEC-1576 | archive | [1576-v1-conditional-owner-drop.md](1576-v1-conditional-owner-drop.md) |
| SPEC-1590 | archive | [1590-koven-math-big-numbers.md](1590-koven-math-big-numbers.md) |
| SPEC-1591 | archive | [1591-standard-sources-on-demand.md](1591-standard-sources-on-demand.md) |
| SPEC-1592 | archive | [1592-enum-payload-elvis-and-borrow-binding.md](1592-enum-payload-elvis-and-borrow-binding.md) |
| SPEC-1593 | archive | [1593-file-sink.md](1593-file-sink.md) |
| SPEC-1594 | archive | [1594-file-source-and-host-info.md](1594-file-source-and-host-info.md) |
| SPEC-1595 | archive | [1595-io-s3-file-metadata-and-directories.md](1595-io-s3-file-metadata-and-directories.md) |
| SPEC-1597 | archive | [1597-io-s4a-error-reasons-and-awaitable-stdin.md](1597-io-s4a-error-reasons-and-awaitable-stdin.md) |
| SPEC-1598 | archive | [1598-io-s4b-path-mutation-and-handle-io.md](1598-io-s4b-path-mutation-and-handle-io.md) |
| SPEC-1600 | archive | [1600-process-invocation-name-and-current-directory.md](1600-process-invocation-name-and-current-directory.md) |
| SPEC-1601 | archive | [1601-process-and-terminal-contract.md](1601-process-and-terminal-contract.md) |
| SPEC-0341 | active | [0341-shared-lowering-core.md](../../specs/active/0341-shared-lowering-core.md) |
| SPEC-1043 | active | [1043-scoped-owned-int-snapshot-relay.md](../../specs/active/1043-scoped-owned-int-snapshot-relay.md) |
| SPEC-1335 | active | [1335-e5-third-layered-review.md](../../specs/active/1335-e5-third-layered-review.md) |
| SPEC-1336 | active | [1336-view-copyable-index.md](../../specs/active/1336-view-copyable-index.md) |
| SPEC-1337 | active | [1337-concurrent-output.md](../../specs/active/1337-concurrent-output.md) |
| SPEC-1338 | active | [1338-file-private-names-enum-when.md](../../specs/active/1338-file-private-names-enum-when.md) |
| SPEC-1339 | active | [1339-signed-min-rem-overflow.md](../../specs/active/1339-signed-min-rem-overflow.md) |
| SPEC-1340 | active | [1340-subjectless-when-narrowing.md](../../specs/active/1340-subjectless-when-narrowing.md) |
| SPEC-1341 | active | [1341-non-equatable-enum-unit-case-when.md](../../specs/active/1341-non-equatable-enum-unit-case-when.md) |
| SPEC-1408 | active | [1408-c1-nullable-lexical-resource.md](../../specs/active/1408-c1-nullable-lexical-resource.md) |
| SPEC-1446 | active | [1446-cf-guarded-complementary-resource.md](../../specs/active/1446-cf-guarded-complementary-resource.md) |
| SPEC-1447 | active | [1447-lp01-two-invariant-outer-return.md](../../specs/active/1447-lp01-two-invariant-outer-return.md) |
| SPEC-1448 | active | [1448-cb-retained-map-choice.md](../../specs/active/1448-cb-retained-map-choice.md) |
| SPEC-1449 | active | [1449-lp01-two-invariant-outer-break.md](../../specs/active/1449-lp01-two-invariant-outer-break.md) |
| SPEC-1450 | active | [1450-lp01-two-invariant-outer-common-borrow.md](../../specs/active/1450-lp01-two-invariant-outer-common-borrow.md) |
| SPEC-1451 | active | [1451-held-loop-reversed-shared-prints.md](../../specs/active/1451-held-loop-reversed-shared-prints.md) |
| SPEC-1452 | active | [1452-k02-resource-relocation.md](../../specs/active/1452-k02-resource-relocation.md) |
| SPEC-1453 | active | [1453-k02-relocation-rejection.md](../../specs/active/1453-k02-relocation-rejection.md) |
| SPEC-1454 | active | [1454-k02-prior-label-role.md](../../specs/active/1454-k02-prior-label-role.md) |
| SPEC-1455 | active | [1455-k03-named-inout.md](../../specs/active/1455-k03-named-inout.md) |
| SPEC-1456 | active | [1456-k02-cleanup-evidence.md](../../specs/active/1456-k02-cleanup-evidence.md) |
| SPEC-1457 | active | [1457-k04-when-cleanup.md](../../specs/active/1457-k04-when-cleanup.md) |
| SPEC-1458 | active | [1458-k02-evidence-consumers.md](../../specs/active/1458-k02-evidence-consumers.md) |
| SPEC-1460 | active | [1460-k02-overlay-restore.md](../../specs/active/1460-k02-overlay-restore.md) |
| SPEC-1461 | active | [1461-k02-diverging-lexical.md](../../specs/active/1461-k02-diverging-lexical.md) |
| SPEC-1462 | active | [1462-k02-diverging-pure.md](../../specs/active/1462-k02-diverging-pure.md) |
| SPEC-1464 | active | [1464-k02-source-coverage.md](../../specs/active/1464-k02-source-coverage.md) |
| SPEC-1465 | active | [1465-k02-fixture-assembly.md](../../specs/active/1465-k02-fixture-assembly.md) |
| SPEC-1466 | active | [1466-k02-paired-reports.md](../../specs/active/1466-k02-paired-reports.md) |
| SPEC-1467 | active | [1467-k02-rejection-review.md](../../specs/active/1467-k02-rejection-review.md) |
| SPEC-1468 | active | [1468-k02-project-build-boundary.md](../../specs/active/1468-k02-project-build-boundary.md) |
| SPEC-1469 | active | [1469-k02-window-lineage.md](../../specs/active/1469-k02-window-lineage.md) |
| SPEC-1470 | active | [1470-k03-second-call-conflict.md](../../specs/active/1470-k03-second-call-conflict.md) |
| SPEC-1471 | active | [1471-k04-when-static-drops.md](../../specs/active/1471-k04-when-static-drops.md) |
| SPEC-1472 | active | [1472-k02-cleanup-symbols.md](../../specs/active/1472-k02-cleanup-symbols.md) |
| SPEC-1474 | active | [1474-k02-cleanup-declarations.md](../../specs/active/1474-k02-cleanup-declarations.md) |
| SPEC-1475 | active | [1475-k02-move-parameter-label.md](../../specs/active/1475-k02-move-parameter-label.md) |
| SPEC-1476 | active | [1476-k02-replay-identity.md](../../specs/active/1476-k02-replay-identity.md) |
| SPEC-1477 | active | [1477-k02-generated-move-oracle.md](../../specs/active/1477-k02-generated-move-oracle.md) |
| SPEC-1479 | active | [1479-k02-review-preflight.md](../../specs/active/1479-k02-review-preflight.md) |
| SPEC-1480 | active | [1480-k02-offline-diagnostic-candidate.md](../../specs/active/1480-k02-offline-diagnostic-candidate.md) |
| SPEC-1481 | active | [1481-k02-named-diagnostic-replay.md](../../specs/active/1481-k02-named-diagnostic-replay.md) |
| SPEC-1482 | active | [1482-k02-whole-transfer-diagnostics.md](../../specs/active/1482-k02-whole-transfer-diagnostics.md) |
| SPEC-1483 | active | [1483-k02-binding-recovery.md](../../specs/active/1483-k02-binding-recovery.md) |
| SPEC-1484 | active | [1484-k02-immediate-releases.md](../../specs/active/1484-k02-immediate-releases.md) |
| SPEC-1485 | active | [1485-k02-diagnostic-order.md](../../specs/active/1485-k02-diagnostic-order.md) |
| SPEC-1486 | active | [1486-k02-fuzz-coverage.md](../../specs/active/1486-k02-fuzz-coverage.md) |
| SPEC-1487 | active | [1487-k02-analysis-identity.md](../../specs/active/1487-k02-analysis-identity.md) |
| SPEC-1488 | active | [1488-k02-selected-targets.md](../../specs/active/1488-k02-selected-targets.md) |
| SPEC-1491 | active | [1491-cursor-direct-borrow-call-rebind.md](../../specs/active/1491-cursor-direct-borrow-call-rebind.md) |
| SPEC-1492 | active | [1492-cb-retained-map-refine.md](../../specs/active/1492-cb-retained-map-refine.md) |
| SPEC-1493 | active | [1493-plain-lexical-borrow-before-cursor.md](../../specs/active/1493-plain-lexical-borrow-before-cursor.md) |
| SPEC-0292 | drafts/v0.43 | [0292-immediate-consuming-sequence.md](../../specs/drafts/v0.43/0292-immediate-consuming-sequence.md) |
| SPEC-0334 | drafts/v0.44 | [0334-nullable-string-map-abi.md](../../specs/drafts/v0.44/0334-nullable-string-map-abi.md) |
| SPEC-0335 | drafts/v0.44 | [0335-map-borrow-caller-proof.md](../../specs/drafts/v0.44/0335-map-borrow-caller-proof.md) |
| SPEC-0336 | drafts/v0.44 | [0336-single-map-callable-results.md](../../specs/drafts/v0.44/0336-single-map-callable-results.md) |
| SPEC-0337 | drafts/v0.44 | [0337-single-map-conditional-owner.md](../../specs/drafts/v0.44/0337-single-map-conditional-owner.md) |
| SPEC-0338 | drafts/v0.44 | [0338-never-condition-evaluation.md](../../specs/drafts/v0.44/0338-never-condition-evaluation.md) |
| SPEC-0339 | drafts/v0.44 | [0339-unit-call-argument-values.md](../../specs/drafts/v0.44/0339-unit-call-argument-values.md) |
| SPEC-0340 | drafts/v0.44 | [0340-nullable-nominal-retest-view.md](../../specs/drafts/v0.44/0340-nullable-nominal-retest-view.md) |

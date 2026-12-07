# Spec 依赖图

> **性质**：生成物（勿手改） · **状态**：current · **读取时机**：追溯 Spec 依赖拓扑时 · **唯一真源**：各 Spec 正文

由 `scripts/gen_spec_dag.py` 生成；只画拓扑结构，不含验收状态；状态见[README](README.md)。
重建时机：guide 版本启用或新增/迁移 draft Spec。
SVG 版本：[dependency-graph.svg](dependency-graph.svg)。

```mermaid
flowchart TD
ARCH(("已完成<br/>archive 596 份"))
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
  S0659["S0659<br/>范围算法教程对齐双入口标准库加载"]
  S0663["S0663<br/>String 与整数 checkedPlus 的同名分派"]
  S0668["S0668<br/>顺序容器 Copyable 标量的 Elvis 回退"]
  S0675["S0675<br/>Result 可空标量成功值的传播"]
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
  S0901["S0901<br/>更新 fresh publication 回滚测试的不支持见证"]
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
S0368 --> S0731
S0368 --> S0785
S0392 --> S0788
S0567 --> S0805
S0567 --> S0807
S0567 --> S0808
S0567 --> S0809
S0567 --> S0820
S0567 --> S0872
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
S0650 --> S0651
S0651 --> S0652
S0652 --> S0653
S0653 --> S0654
S0663 --> S0839
S0668 --> S0841
S0675 --> S0742
S0675 --> S0781
S0675 --> S0797
S0681 --> S0685
S0681 --> S0689
S0685 --> S0691
S0685 --> S0701
S0689 --> S0701
S0727 --> S0838
S0731 --> S0663
S0731 --> S0700
S0731 --> S0737
S0731 --> S0741
S0731 --> S0860
S0740 --> S0742
S0740 --> S0749
S0742 --> S0749
S0745 --> S0750
S0746 --> S0831
S0756 --> S0822
S0756 --> S0824
S0756 --> S0826
S0756 --> S0828
S0760 --> S0668
S0760 --> S0843
S0764 --> S0779
S0766 --> S0770
S0778 --> S0781
S0778 --> S0784
S0778 --> S0797
S0781 --> S0784
S0781 --> S0785
S0781 --> S0797
S0785 --> S0789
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
S0819 --> S0663
S0821 --> S0823
S0821 --> S0827
S0821 --> S0829
S0821 --> S0833
S0821 --> S0848
S0823 --> S0827
S0824 --> S0826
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
S0862 --> S0675
S0862 --> S0727
S0862 --> S0740
S0862 --> S0756
S0862 --> S0822
S0862 --> S0825
S0862 --> S0866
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
S0867 --> S0675
S0867 --> S0727
S0867 --> S0756
S0867 --> S0822
S0867 --> S0824
S0867 --> S0866
S0867 --> S0876
S0868 --> S0821
S0869 --> S0870
S0872 --> S0875
S0873 --> S0668
S0873 --> S0682
S0873 --> S0874
S0873 --> S0876
S0874 --> S0778
S0874 --> S0841
S0875 --> S0884
S0877 --> S0884
S0883 --> S0884
S0889 --> S0895
S0891 --> S0668
S0891 --> S0758
S0891 --> S0760
S0892 --> S0719
S0895 --> S0896
S0896 --> S0897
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
ARCH --> S0634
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
| SPEC-0634 | active | [0634-f6-codegen-inline-nullable-machine-proof.md](active/0634-f6-codegen-inline-nullable-machine-proof.md) |
| SPEC-0635 | active | [0635-f6-codegen-type-ownership-machine-proof.md](active/0635-f6-codegen-type-ownership-machine-proof.md) |
| SPEC-0636 | active | [0636-f6-codegen-call-abi-machine-proof.md](active/0636-f6-codegen-call-abi-machine-proof.md) |
| SPEC-0637 | active | [0637-f6-codegen-layout-align-machine-proof.md](active/0637-f6-codegen-layout-align-machine-proof.md) |
| SPEC-0638 | active | [0638-f6-codegen-verify-type-rules-machine-proof.md](active/0638-f6-codegen-verify-type-rules-machine-proof.md) |
| SPEC-0639 | active | [0639-f6-codegen-llvm-int-width-machine-proof.md](active/0639-f6-codegen-llvm-int-width-machine-proof.md) |
| SPEC-0640 | active | [0640-f6-codegen-tagged-union-storage-machine-proof.md](active/0640-f6-codegen-tagged-union-storage-machine-proof.md) |
| SPEC-0641 | active | [0641-f6-codegen-e2-occurrence-bounds-machine-proof.md](active/0641-f6-codegen-e2-occurrence-bounds-machine-proof.md) |
| SPEC-0642 | active | [0642-f6-codegen-deinit-signature-gate-machine-proof.md](active/0642-f6-codegen-deinit-signature-gate-machine-proof.md) |
| SPEC-0643 | active | [0643-f6-codegen-callable-view-admission-machine-proof.md](active/0643-f6-codegen-callable-view-admission-machine-proof.md) |
| SPEC-0644 | active | [0644-f6-codegen-named-type-identity-machine-proof.md](active/0644-f6-codegen-named-type-identity-machine-proof.md) |
| SPEC-0645 | active | [0645-f6-codegen-closure-capture-slots-machine-proof.md](active/0645-f6-codegen-closure-capture-slots-machine-proof.md) |
| SPEC-0646 | active | [0646-f6-codegen-decimal-buffer-bound-machine-proof.md](active/0646-f6-codegen-decimal-buffer-bound-machine-proof.md) |
| SPEC-0647 | active | [0647-f6-codegen-map-container-admission-machine-proof.md](active/0647-f6-codegen-map-container-admission-machine-proof.md) |
| SPEC-0648 | active | [0648-f6-codegen-inout-alias-disjointness-machine-proof.md](active/0648-f6-codegen-inout-alias-disjointness-machine-proof.md) |
| SPEC-0649 | active | [0649-f6-codegen-scoped-effect-gate-machine-proof.md](active/0649-f6-codegen-scoped-effect-gate-machine-proof.md) |
| SPEC-0650 | active | [0650-f6-codegen-dominance-order-gate-machine-proof.md](active/0650-f6-codegen-dominance-order-gate-machine-proof.md) |
| SPEC-0651 | active | [0651-f6-codegen-carry-column-dedup-machine-proof.md](active/0651-f6-codegen-carry-column-dedup-machine-proof.md) |
| SPEC-0652 | active | [0652-f6-codegen-ssa-aggregate-union-gate-machine-proof.md](active/0652-f6-codegen-ssa-aggregate-union-gate-machine-proof.md) |
| SPEC-0653 | active | [0653-f6-codegen-range-view-admission-machine-proof.md](active/0653-f6-codegen-range-view-admission-machine-proof.md) |
| SPEC-0654 | active | [0654-f6-codegen-string-ownership-operand-machine-proof.md](active/0654-f6-codegen-string-ownership-operand-machine-proof.md) |
| SPEC-0659 | active | [0659-range-tour-cli-import.md](active/0659-range-tour-cli-import.md) |
| SPEC-0663 | active | [0663-text-checked-plus-collision.md](active/0663-text-checked-plus-collision.md) |
| SPEC-0668 | active | [0668-copyable-get-or-null-elvis.md](active/0668-copyable-get-or-null-elvis.md) |
| SPEC-0675 | active | [0675-nullable-result-success.md](active/0675-nullable-result-success.md) |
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
| SPEC-0901 | active | [0901-fresh-publication-witness.md](active/0901-fresh-publication-witness.md) |
| SPEC-0292 | drafts/v0.43 | [0292-immediate-consuming-sequence.md](drafts/v0.43/0292-immediate-consuming-sequence.md) |
| SPEC-0334 | drafts/v0.44 | [0334-nullable-string-map-abi.md](drafts/v0.44/0334-nullable-string-map-abi.md) |
| SPEC-0335 | drafts/v0.44 | [0335-map-borrow-caller-proof.md](drafts/v0.44/0335-map-borrow-caller-proof.md) |
| SPEC-0336 | drafts/v0.44 | [0336-single-map-callable-results.md](drafts/v0.44/0336-single-map-callable-results.md) |
| SPEC-0337 | drafts/v0.44 | [0337-single-map-conditional-owner.md](drafts/v0.44/0337-single-map-conditional-owner.md) |
| SPEC-0338 | drafts/v0.44 | [0338-never-condition-evaluation.md](drafts/v0.44/0338-never-condition-evaluation.md) |
| SPEC-0339 | drafts/v0.44 | [0339-unit-call-argument-values.md](drafts/v0.44/0339-unit-call-argument-values.md) |
| SPEC-0340 | drafts/v0.44 | [0340-nullable-nominal-retest-view.md](drafts/v0.44/0340-nullable-nominal-retest-view.md) |
| 已完成 Spec（596 份） | archive | [archive/specs/README.md](../archive/specs/README.md) |

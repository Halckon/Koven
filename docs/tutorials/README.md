# 当前教程

> **性质**：教程入口 · **状态**：current · **读取时机**：学习可执行的 Koven 示例时 · **唯一真源**：本目录

[当前 Koven tour](koven-tour.md)依据[现行 Guide](../guide/README.md)，以可执行示例展示已验的能力组合。符合 Guide 但原生后端尚不能编译的写法及绕行方式见[已知限制](known-limitations.md)，由 `scripts/check_known_limitations.py` 逐条实测。教程具名示例的源码存放在 Markdown。
`examples.json` 保存这些示例的完整输出合同，`scripts/check_tutorial.py` 使用真实 CLI 验收。
跨文件合同按路径引用本页 fence ID，自动生成现行 project manifest；源码不在 JSON 重复。
定向验收可重复传入 `--example ID`。CI 默认选择 27 个正例和 5 个负例，共 43 组执行合同（第 23 项 `numbers-and-text` 见 SPEC-0888，第 24 项 `equatable-bound` 见 SPEC-0899，第 25–27 项 `safe-call`、`file-io`、`thread-channel` 见 SPEC-0937）。
`parameter-report` 的四组 argv 共用一份三文件源码，每组执行 build、直接运行产物和 run。
`argv-word-frequency` 共九组，第九组核对 32 种词的增长、覆盖与首次顺序。原 17 项由 0262/0268 提供双宿主证据。
原新增5项及当时22项完整选集的双宿主实际证据见 [SPEC-0271](../archive/specs/0271-tour-combination-coverage.md)；PR49实现head已通过双宿主CI。第23项及本轮23项完整选集已在PR50实现head通过双宿主CI，验收见0273。
argv词频及decimal/非法UTF-8边界已在PR52实现head通过双宿主各37条真实命令；
完整字节账本见[0274验收](../archive/specs/0274-argv-word-frequency.md#9-双宿主实际验收与归档2026-10-05)。
Map 两遍改写及新增增长病例已由 [SPEC-0295](../archive/specs/0295-map-argv-word-frequency.md) 的 PR74 实现 head 双宿主各40命令验收，保留原37命令合同；原始字节与最终交付状态见[账本](https://github.com/Halckon/Koven/blob/8c6907c238cc0e040bed4541203e450a5f53552b/docs/development/evidence/map-word-frequency-0295/delivery.json)。
原 `planned-thread` 已由 SPEC-0937 改为可执行的 `thread-channel`，当前没有 planned 示例；`gap-scope-branch`由 [SPEC-0273](../archive/specs/0273-control-body-resource-cleanup.md) 修复并进入实际执行合同。
编排mock测试本身不作为实际CLI证据。
历史教程保留在 archive，不代表当前实现。planned 示例不计入通过。

[集合与借用当前说明](koven-tour.md#collections-and-borrow-results)解释 List/Map、普通借用结果、
`borrow val`、两种 CLI 入口的范围算法导入与单层正常短路。可执行示例的源码和输出以具名 fence
与 `examples.json` 为准。

## 有限覆盖与仍有的差距

| 维度 | 当前代表示例 | 证据或边界 |
|---|---|---|
| 入门值与调用 | hello/strings/branch/function/constant | 原有真实CLI合同 |
| 顶层函数引用与路径拼接 | [双入口探针](koven-tour.md#函数引用与路径拼接) | Guide v0.52 本地候选在 macOS 和 Linux 上以单文件和项目入口通过 |
| 文本记录 | [text-records](koven-tour.md#text-records) | 拆行和分隔字段，按记录报告格式与数值错误 |
| 领域错误 | [parse-setting](koven-tour.md#parse-setting) | 保留行号及原 ParseError，通过嵌套匹配读取字节偏移 |
| 数值转换与回退 | [numbers-and-text](koven-tour.md#numbers-and-text) | 浮点数向零截断，遇到代理区码点时使用替代字符，按顺序查询读数并保留零值 |
| 泛型相等比较 | [equatable-bound](koven-tour.md#equatable-bound) | 逐字段比较值类，核对正负零、NaN 和枚举变体 |
| 数字表达式组合 | [numbers-bitwise](koven-tour.md#numbers-bitwise) | Int radix、分隔符、and、shl计数屏蔽；不覆盖全部宽度与溢出 |
| Borrow与资源作用域 | borrowing/deinit、[scope-cleanup](koven-tour.md#scope-cleanup) | 函数资源逆序清理及caller继续；分支另见gap-scope-branch，不能推定全部ASAP组合 |
| 原地置换与参数处理 | root-replace-swap/parameter-report | root与直接字段replace；空、非空、UTF-8和空字符串argv |
| unit/native资源退出组合 | [unit-loop-cleanup](koven-tour.md#unit-loop-cleanup) | 两文件、临时MutableList、Borrow调用、continue/break/return、元素和局部资源清理；一个具体provider |
| Result 丢弃 | [reject-discarded-result](koven-tour.md#reject-discarded-result) | 校验 `L0171` 的源码范围和处理提示 |
| Result 传播 | [parse-duration](koven-tour.md#parse-duration) | `Long` 成功值格式化成 `String`，失败时保留带字节偏移的原错误 |
| 预期结构化拒绝 | reject-typed/reject-ownership、[reject-immutable-place](koven-tour.md#reject-immutable-place)、[reject-iteration-move](koven-tour.md#reject-iteration-move) | 完整JSON类型、移动、不可变place及迭代活跃借用诊断；非法源码无产物 |
| 分支资源退出 | [gap-scope-branch](koven-tour.md#gap-scope-branch) | 同一历史失败源码加入正常CLI合同，核对内层逆序清理与外层存活；验收见0273 |
| argv词频 | [argv-word-frequency](koven-tour.md#argv-word-frequency) | 三文件、两遍argv与Map get/put/remove；当前9组argv，既有双宿主40命令验收及边界见0295，旧37命令证据保留 |
| 集合、普通借用返回与范围 | [当前能力说明](koven-tour.md#collections-and-borrow-results) | 链接已有后端/公开CLI源码并区分入口；不增加本页执行库存，Map遍历限后端矩阵，不外推任意短路 |
| 范围算法导入 | [range-take](koven-tour.md#listview-范围与正常短路) | 两种入口显式导入 `take`，借用具名 List 的前两个元素并逐项输出 |
| Box 载荷读取 | [box-payload](koven-tour.md#box-payload) | 读取 Copyable 副本，把另一个 Box 的载荷重复借给同步调用 |
| 其余专题 | nullable、Result、enum、闭包、Box/Rc 与嵌套组合 | 语言规则见 Guide，各组合的实现范围见 Architecture |

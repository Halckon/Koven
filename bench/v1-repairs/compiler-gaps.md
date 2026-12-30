# V1 真实程序暴露的编译器缺口

在 [Koven main #1012](https://github.com/Halckon/Koven/commit/82d77fc2b5f0a68ffd754a3b552c511962a16aa3) 上，先处理第 03、04 组的所有权检查内部错误。第 01 组已有定位诊断，单列为能力边界。

| 处理顺序 | 组数 | 历史编号 |
|---|---:|---|
| P0 | 2 | 03、04 |
| P1 | 3 | 10、15、22 |
| P2 | 2 | 20、23 |
| 能力边界 | 1 | 01 |
| 恢复 | 16 | 02、05、06、07、08、09、11、12、13、14、16、17、18、19、21、24 |

同一组的直接例全部达到原验收条件才计入恢复。部分恢复仍计入待处理组。编号沿用 [#1004 的问题表和跨平台记录](https://github.com/Halckon/Koven/blob/82d77fc2b5f0a68ffd754a3b552c511962a16aa3/bench/v1-repairs/compiler-gaps.md)，每组对应一类源码形态，不能据此推断独立根因数量。

## 待处理的编译器问题与能力边界

| 顺序 | 编号 | 程序和最小复现 | 本次结果 | 绕路与代价 |
|---|---|---|---|---|
| P0 | 03 | Rust Book HTTP [短路条件直接读错误](book-probes/direct/reduced.ko) | 检查退出 2，报告 `deferred codegen facts`。先查短路分支上 Err 载荷的所有权事实 | [先绑定错误再判断](book-probes/alternative/reduced.ko)。增加一次局部绑定。入口为空，只验证编译与退出 |
| P0 | 04 | 资源类[条件移动](additional/dynamic.ko)与[可见析构](additional/drop-dynamic.ko) | 常量、动态条件与可见析构例均在检查阶段退出 2。先查合流处的条件移动和析构义务 | [移动分支提前返回](additional/drop-resource_helper.ko)。仅适用于没有后续逻辑的路径。保留和移动两条路径都必须各打印一次 `drop` |
| P1 | 10 | Rust Book [列表元素可变方法](book-probes/direct/index-mini.ko)、[通道 send](book-probes/direct/send-index.ko)、[数组方法](additional/array-method.ko) | 部分恢复。下标 send 输出 ok 和 42，列表与数组的可变方法仍报 `UnsupportedNode` | [取出后放回](book-probes/alternative/index-mini.ko)会移动元素，需保持原顺序。send 可[借给函数](book-probes/alternative/send-index.ko)。[只读方法](additional/read-method.ko)独立对照 |
| P1 | 15 | GoAWK [buildString 中遍历 Result 载荷](goawk-probes/direct/split_parts.ko) | 前端检查通过，原生构建报 `UnsupportedNode` | [先绑定载荷](goawk-probes/alternative/split_parts.ko)后遍历，输出 `ab`，无需另建列表 |
| P1 | 22 | pigz [Result 局部量与双层循环](loop-probes/direct/result.ko) | 部分恢复。[直接遍历载荷](loop-probes/direct/payload.ko)可运行。先绑定值或借用、独立数组与标量对照仍报 `UnsupportedNode` | [提取只读函数](loop-probes/alternative/payload.ko)。增加调用，保留嵌套循环与未使用局部量，分别验载荷及独立数组 |
| P2 | 20 | xsv [字符数组初始化捕获外层字符](capture-probes/direct/array.ko) | 前端检查通过，原生构建报 `UnsupportedNode` | [抽取函数](capture-probes/alternative/array.ko)输出 `a`。另验[外移字符](capture-probes/direct/outer.ko)和无捕获对照 |
| P2 | 23 | Ledger [临时行序列](temporary-probes/direct/lines_field.ko)、[临时列表](temporary-probes/direct/list_field.ko)内拼接字段 | 前端检查通过，原生构建报 `UnsupportedNode` | [先命名序列](temporary-probes/alternative/lines_field.ko)。避免在循环内复制字段，另核对[累计拼接](temporary-probes/direct/lines_join.ko) |
| 能力边界 | 01 | Ledger [嵌套实参](additional/nested.ko) | 原 P0 内部错误已消除。两入口均报 L0164，位置指向 `entries[i].posts[j]`，直接写法仍被拒绝 | [先传入单条 Entry](additional/shallow.ko)，再取字段和下标，输出 `lot42`。多一层调用，免复制整个列表 |

## 已恢复的回归输入

| 编号 | 程序和最小复现 | 原绕路或回归要点 |
|---|---|---|
| 02 | tsort [元素字段作 Map 键](additional/index.ko) | [复制临时键](additional/tempkey.ko)或[调用 contains](additional/call.ko)。六个直接例覆盖常量键、动态键和成员判断，动态下标的 `read` 必须只出现一次 |
| 05 | b3sum、jq、Ledger [条件实参](lowering/arg_last.ko)、[错误分支](lowering/error_detail.ko)、[赋值后退出](lowering/assign_exit.ko)、[整数实参](lowering/arith_direct.ko) | [先绑定](lowering/bound_arg.ko)或[提取 Unit 函数](lowering/detail_alt.ko)。七例分别验退出码和两路输出，避免把程序主动退出当编译器失败 |
| 06 | Ledger [inout 顺序容器](iteration_probe.py)、clox [列表字段遍历](clox-probes/direct/inout_loop.ko) | 只读时去掉 inout，或[先借用字段](clox-probes/alternative/inout_loop.ko)。核对 MutableList、List、Array 和对象字段 |
| 07 | Ledger [Map 遍历](ledger-probes/direct/map_iteration.ko)、[借用别名](ledger-probes/direct/map_alias.ko)与[类值](ledger-probes/direct/quote_slot.ko) | [改用只读形参](ledger-probes/alternative/quote_slot.ko)。分别核对 `USD` 和 `12`、`ab`、`AAPL`，不复制表 |
| 08 | GoAWK [局部短路或](goawk-probes/direct/short_or.ko)、[参数短路或](goawk-probes/direct/param_or.ko)、[守卫返回](goawk-probes/direct/param_split.ko) | [分开守卫](goawk-probes/alternative/short_or.ko)或正向判型。三个输入依次输出 0、1、0，无需复制载荷 |
| 09 | Rust Book [通道接收可空值类](book-probes/direct/basic.ko)、[数值字段](additional/channel-numeric.ko)和[无通道对照](additional/plain-optional.ko) | [非空分支重新绑定](additional/plain-rebound.ko)。分别核对字符串和数字，保留原值类表示 |
| 11 | xsv [Result 分支合流后退出](xsv/probes/direct.ko) | [提取返回 Result 的函数](xsv/probes/alternative.ko)，多一次源码调用。实际形态输出 `e`，[最小例](xsv/probes/minimal.ko)只要求构建 |
| 12 | clox [分支借用返回与后续错误传播](clox-probes/direct/borrow_try.ko) | [借用前移](clox-probes/alternative/borrow_try.ko)会延长借用范围，需要检查中间写入。两条路径分别输出 3、0 |
| 13 | LevelDB [以 Map 字段为 requireValue 接收者](leveldb-probes/direct/map_receiver.ko) | [将 Map 借给函数](leveldb-probes/alternative/map_receiver.ko)。增加调用，无需复制表。与第 14 组键表达式分开验收 |
| 14 | Ledger [以字段查键后重新赋值](map_key_probe.py) | 借用键或复制键。if 与 while 均应输出 3，复制版额外创建字符串 |
| 16 | Ledger [inout List 下标读取](iteration_probe.py) | 只读场景可去掉 inout。分别验直接读取与下标循环，结果均为 3 |
| 17 | Ledger [临时返回值字段链](map_key_probe.py) `make().n.toString()` | 先绑定返回对象再读字段，输出 3。多一个局部变量 |
| 18 | 枚举[判型后给接收者加括号](payload-probes/direct/paren.ko) | [去掉括号](payload-probes/alternative/paren.ko)。输出 42，保留[重复判型对照](payload-probes/alternative/guard.ko) |
| 19 | clox [从 Map 字段删除键](map-remove-probes/direct/remove.ko) | [将字段传给 inout 函数](map-remove-probes/alternative/remove.ko)。多一层调用，删除后大小为 0 |
| 21 | LevelDB [多级字段传只读形参](nested-probes/direct/nested_arg.ko) | [先绑定借用](nested-probes/alternative/nested_arg.ko)。不复制表，覆盖数组、列表、对象和未使用形参 |
| 24 | Ledger [同一 inout 的不相交字段传参](sibling-probes/direct/map.ko) | [预先借用只读字段](sibling-probes/alternative/map.ko)。不复制容器。Map 和列表核对大小 1、保存的字符串 `0`，另验反向传参及字符串字段 |

## 验证范围

按[复测命令](README.md)在 macOS ARM64 上使用 Rust 1.96.0、LLVM 21.1.8 构建的 dev 版 `kovenc`，SHA-256 为 `d7292dadb442a01c65e2ba941b7f4850a94820c11a52890f366692f929655945`。构建命令为 `CARGO_PROFILE_DEV_DEBUG=0 cargo build --locked --offline -p lang-cli --bin kovenc`。

159 份输入分别走单文件和项目入口，共 318 次观测。268 次运行符合预期，2 次仅验构建，8 次检查内部错误，24 次原生构建拒绝，其余 16 次为结构化诊断。这里同时统计直接例和对照例。

- P0 的 `check` 退出 2。原生构建拒绝时单文件退出 2、项目退出 1。程序运行后主动退出 2 的命令行错误例按预期双流和状态判定。
- [工作项跨线程传递](book-probes/direct/jobs.ko)、[共享接收器](book-probes/direct/shared.ko)、[TcpStream](book-probes/direct/stream.ko)、[MoveOnly 下标](ledger-probes/direct/map_index.ko)、[嵌套容器借用](ledger-probes/direct/nested.ko)、[getenv](book-probes/direct/env.ko) 和 [循环末尾返回](lowering/loop.ko)的诊断独立记录，不增加上述编号。
- [第 14 组旧测量](../../docs/archive/specs/1497-v1-exchange-patterns.md)每批 20 万次，借用键与复制键的两批中位耗时为 41.31 / 44.84 ms、39.72 / 47.62 ms。有噪声，且两者当时均为绕路。当前只核对行为，未计算直接写法的性能收益。
- 最新提交未在原生 Linux x86_64 复跑此表。恢复结论限定在上述最小复现，完整程序与性能由独立仓库复测。

# SPEC-1335：E5 第三轮复审：上轮未查范围

> **性质**：复审合同与验收账本 · **状态**：in-progress · **读取时机**：执行或核对 E5 第三轮复审时 · **唯一真源**：本轮范围、发现与实测结果

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-REVIEW-1335` |
| 所属 Phase | Phase 0–6 |
| 语言规范 | 现行 [Guide v0.104](../../guide/README.md) |
| 批准依据 | 2026-12-24 用户的 E5 持续复审与修复目标；2026-12-28 用户同意将本轮语义条文启用为 Guide v0.104 |
| 前置 Spec | [SPEC-1330](../../archive/specs/1330-e5-second-layered-review.md) |
| 前置 ADR | 无 |
| 关联 ADR | 无 |
| 阻塞项 | 无 |
| 影响范围 | 按确认的缺陷最小修复；涉及的 crate 在 §4 登记 |
| 语言语义变更 | 否 |

## 1. Goal

在主干 `68d22132e` 上复审 SPEC-1330 §4 列明的未查范围。实测确认的缺陷在本轮修复，或写明去向。

## 2. 范围与方法

| 切面 | 范围 |
|---|---|
| p1 | 真实 LSP 进程的往返、增量同步、取消与并发、位置编码 |
| p2 | 线程、通道、文件与网络 IO；TSan、ASan 与 `leaks` |
| p3 | 多文件、多包项目，`internal` 与可见性，单文件与项目入口的一致性，诊断确定性 |
| p4 | check 与 build 的一致性、Compatibility 与 Refine 对照、大型 Array 初始化闭包 |

方法沿用 SPEC-1330 §2：只有实际复现且有正确对照的问题才算发现；先写失败测试再修；由未参与修复的一方复核。

## 3. 非目标

- 不修改 Guide，不补未实现的语言能力；已明确诊断为不支持的输入不算缺陷。
- 不执行 R5 发布复审，不承接 SPEC-0341 的兼容路由退役。
- 不重复 v1 分支线正在处理的 SPEC-1327 至 1329、1364、1365、1378。

## 4. 发现与处置

| ID | 问题 | 处置 |
|---|---|---|
| N1 | macOS：对端连接后以 RST 关闭，`accept` 误报 InvalidInput 并丢弃连接；远端可触发 | 已修：选项改在监听器上设置并由流继承，`accept` 之后不再设；独立复核通过 |
| D1 | `Int.MAX_VALUE`、`List.of(1)`、`T.of(1)` 等不存在的关联成员使 check 以内部错误退出 | 已修：在成员名处报 L0080；独立复核通过 |
| D2 | L0084、L0116 等诊断输出 `declaration#316`、`UnitTypeId(707)` 等内部编号 | 已修：`type_display.rs` 统一拼写源码类型名，同一诊断内重名才加包名；独立复核通过 |
| L1 | LSP 一次分析内部失败后丢弃该次变更，此后文档永久失步 | 已修：分析失败时仍提交客户端文本，重载待补；磁盘项目首次分析失败时降级启动并在修复后恢复；独立复核通过 |
| L2 | `for (e in r.success)` 中的字段引用被 rename 静默漏改 | 已修：无法证明无关的同名成员访问一律拒绝改名；独立复核约 55 例未见漏改 |
| L3 | if→when 改写丢失提前退出的收窄，改后不能编译 | 已修：分支体或其后代码依赖被测名字的收窄时不提供改写；`46a3f2dbf` 补修 `this is Case` 场景；独立复核通过 |
| L4 | 项目根经符号链接打开，或 URI 含未编码的合法字符时，源集失效并误报 | 已修：按规范路径识别文件并沿用客户端 URI；独立复核通过 |
| L5 | didChange 列号超过行尾时丢弃整次变更；未 shutdown 就 exit 时退出码为 0 | 已修：列越界取行尾，未 shutdown 就 exit 时以 1 退出；独立复核通过。行号越界仍待全文替换恢复 |
| L6 | 重命名入口函数 `main` 后程序失去入口 | 已修：prepareRename 与 rename 拒绝入口 `main`，入口形状由 frontend 统一判定；独立复核通过 |
| P1 | `println(#."x")`、`f("a", #."x")` 使 parser 报 invalid lexeme stream，无诊断 | 已修；独立复核通过 |
| P2 | 单文档恢复链四类内部失败：`f{}else`、`class{class`、`enum e{r(public`、`class Shape fun(s Shape)=when{*s.r}is` | 已修；独立复核通过 |
| P3 | `println`、`mutableListOf` 等内建名裸写或取成员：check 以内部错误退出，LSP 整体失败 | 已修：报 L0165，LSP 不再整体失败；`2714cc0c5` 补修 `println!!`，`d00d89001` 将裸写函数名 L0165 改为可读提示并发布至 LSP；独立复核通过 |
| B1 | 项目含任一 `const val` 时，`m ?: "k"`、`mk() ?: R(1)`：check 通过，构建报 UnsupportedNode | 已修：覆盖绑定、直接打印、字段读取与早退；调用实参、容器元素与链式 Elvis 见 G3 |
| B2 | 可空的带资源聚合（`Msg?`、`W?`、`MutableList<Tok>?`、`Result<Tok, String>`）：同上；通道因此不能接收这类消息 | 归 v1 分支线 SPEC-1394；第 8 轮复测 `Tok?`、`MutableList<Tok>?`、`Result<Tok, String>` 与 `Result<Tok, String>?` 均构建运行通过（含 `deinit`） |
| B3 | 闭包体内再写 lambda（不捕获外层局部，含线程体内 `thread`、`Array(n, { … })`）：同上 | 第 8 轮复测闭包内嵌 lambda 及 `Array<Int>(n, { ... })` 均通过（`42`、`4`） |
| B4 | 方法、关联函数、函数值返回的临时 class 直接读字段（`P.make().a`）：构建报 InvalidModel | 由 v1 分支线 SPEC-1379 修复 |
| B5 | 两个 class 互相持有可空字段：构建报 UnsupportedNode | 能力缺口，待排 |
| B6 | 临时值 `is Ok` 作条件；`when (z)` 的 Err 分支读 class 载荷的 String 字段：同上 | 第 8 轮复测临时 `Result` 匹配及 `when (z)` 的 `Result.Err` 读 `z.error.msg`（借用/打印/`.length`）均通过（直接移出非 `Copyable` 字段仍报预期 L0132） |
| B7 | 程序任一处实例化 Map 查询后，无关函数的 `mb() ?: return`（`List<Int>?`）报 MissingFact | 已修；独立复核通过 |
| B8 | MoveOnly enum 的 `when` 以值形式写无载荷 case（`E.B ->`）：构建报 UnsupportedNode，Guide 06 允许 | 已修：与 SPEC-1338 合为一份实现；独立复核通过 |
| B9 | `for` 直接遍历临时的可空元素容器：构建报 MissingFact | 已修；独立复核通过 |
| B10 | `set(&l[1])` 与 `l[1][1]`、`l[1].size`：构建报 UnsupportedNode，前者 Guide 12 明确允许 | 已修；独立复核未见误编译。`25d868ddc` 补修嵌套下标内层求值修改外层容器漏报 L0135；独立复核通过 |
| B11 | mutating closure 写非标量变量或返回堆类型；函数值容器与字段、`own` 函数类型参数、`String?` 形参或结果的 lambda：构建失败 | 部分已通：第 8 轮复测可变闭包写 `Box`/`Int` 与返回 `String`、`String?` 形参/结果 lambda 均通过；`own` 非 `move` 函数参数与容器/字段存函数值仍为 v1 能力边界（预期 L0145/未实现） |
| B12 | 投影作借用实参：value class 的非 String MoveOnly 字段、两层 class 字段、`Box.value.f`：构建报 UnsupportedNode | 第 8 轮复测两层 class 字段、`Box.value.inner` 与 value class 非 `String` MoveOnly 字段作借用实参均通过（含 `deinit`） |
| B13 | 具名 MoveOnly 可空值 `val r = a ?: return`：构建失败 | 归 v1 分支线 SPEC-1384；第 8 轮复测 `val r = a ?: return -1` 构建运行通过（`drop:7` / `-1:7`） |

### 复核登记的既有缺口

下列形状均为 check 通过而构建失败（注明者除外），修前同样失败，本轮不修，未见误编译。

| ID | 形状 |
|---|---|
| G1 | `while` 内嵌套两层临时 `for`；内层临时容器引用外层循环变量 |
| G2 | `for` 绑定的可空 MoveOnly 元素直接 `== null`；`Int?` 元素直接 `x ?: 100` |
| G3 | 带 `deinit` 的可空值作 Elvis 左侧；`a ?: b ?: c`；`m.remove(k) ?: …`；class Elvis 直接作实参或容器元素 |
| G4 | 泛型标量 `inout`；`&m[0][1]`、`&this.m[0]`；字段来源或判空后来源的嵌套读取；`m[0][0].k` |
| G5 | MoveOnly enum 主体来自字段、`inout` 形参、`for` 元素、`Box.value` 或可空值；分支内移走主体；`is` 形式同样失败 | 第 8 轮已修：可空 MoveOnly 枚举 `when` 载荷读取与 `inout` 主体（`29606470c`）、自有可空 MoveOnly 枚举载荷移出（`193fae982`）、Elvis 汇合（`d687ad5eb`）、发散 Elvis（`1dfec360e`）与可空枚举 `is`/`!is` 及 Copyable 窄化（`c37d0943c`）；复测 `inout` `is` 与 `for` 元素（含可空）的 `when`/`is` 均通过；字段与 `Box.value` 主体仍为前端 L0113 限制 |
| G6 | value class 可空字段判空后调用方法；判空后的 `List<Int>?` 再 `drop` 传参：报 InvalidModel |
| G7 | `m[0].l.size` 等元素字段容器使 check 以内部错误退出；归 v1 分支线 SPEC-1380 |
| G8 | LSP：重载待补期间每次通知重试完整重载；`src` 本身是符号链接时返回真实路径；同名 `private` 接口的 L0093 与 hover 不区分文件 | 已修并由 `lang-lsp` `spec1335_` 测试覆盖（25/25 通过，含 `out_of_sync_edits_defer_pending_reload_until_full_replacement`、`unrelated_out_of_sync_fallback_doc_does_not_block_reload`、`symlinked_source_root_keeps_client_spelling`、`same_package_private_interface_l0093_and_hover_distinguish_files`） |

2026-12-25 用户裁定：`println` 一次写出、并发 abort 都要输出（SPEC-1337）；同包不同文件允许同名 `private`、泛型 enum 值形式 case
可从 `when` 主体取得类型实参（SPEC-1338）；LSP 拒绝重命名入口 `main`（本片 L6）；macOS 可执行文件逐字节可重现暂不承诺。
待裁定：无主语 `when { s != null -> … }` 的分支是否收窄 `s`，Guide 06 只写明 `if` 与有主语 `when`，现实现不收窄；`MIN % -1`。默认 `%` 报溢出 abort，`checkedRem` 却返回 0，两者不一致。

四个切面均已完成。p4 组合 14 种载荷与 98 种语境，1100 个可运行程序的输出、析构次数与 `leaks` 抽查均无异常，
未发现误编译。未查：TSan、ASan、Linux、IPv6、`kovenc test` 的 test-roots、JSON 诊断格式、大文件 LSP 性能。

## 5. 验收标准

- [x] 四个切面都有结论，写明已查范围与未查部分
- [x] 每个已修缺陷有回归测试，并经独立复核
- [x] 未修缺陷写明原因与去向
- [x] 合流候选通过受影响 crate 的 fmt、clippy、定向测试与文档门禁

## 6. 验证记录

| 验收项 / 命令 | 结果 | 未运行原因 |
|---|---|---|
| N1：`native_cli` net_listener、net_stream、net_timeout；codegen `runtime::net`；两 crate clippy | 51、14 通过，0 失败；clippy 通过 | Linux 由 PR 的 CI 覆盖 |
| D1、D2：frontend 八个类型与名称目标；`check_cli`、`single_file_analysis_cli`；codegen 相关生成测试；三 crate clippy | 513、24、3 通过，0 失败；clippy 通过 | 全量由 PR 的 CI 覆盖 |
| P1、P2：frontend 40 个定向目标与 lib；lang-lsp 恢复相关；两 crate clippy | 765、1022、23 通过，0 失败，3 忽略；clippy 通过 | 全量由 PR 的 CI 覆盖 |
| B10 / P3 补丁定向测试（`25d868ddc`、`d00d89001`）：`ownership_containers`、`final_type_admission`、`type_iteration_unit`、`final_admission::message::tests`、`lang-lsp`（`file_private_names`、`missing_names`）、`lang-cli` `check_cli` | 56（合流后 62）、71、14、1、5、20 通过，0 失败 | 全量由 PR 的 CI 覆盖 |
| 第 8 轮 E5/G5/B11（`8fa054017`–`c37d0943c`）：`generic_enum_case_value`、`elvis_fallback_operands`、`enum_unit_case_when`；`rustfmt --check`；`lang-codegen --lib` clippy `-D warnings` | `enum_unit_case_when` 8 通过，0 失败（含发散 Elvis 与可空枚举 `is`/`!is`）；`rustfmt` 与 `clippy` 通过（0 warnings） | 全量与 Linux 由 PR 的 CI 覆盖 |
| G8 复核：`cargo test --locked --offline -p lang-lsp -- spec1335_` | 25 通过，0 失败 | 全量与 Linux 由 PR 的 CI 覆盖 |
| 第 8 轮 B/G 探针复测（`target/debug/koven build` + 运行） | B2/B3/B6/B11/B12/B13 与 G5 `inout`/`for` 元素共 21 例通过（含 `deinit`），0 例 `rc=2` | 仅覆盖本机 macOS 探针；全量与 Linux 由 PR 的 CI 覆盖 |
| 合流后门禁（`481407956`）：`cargo fmt --all -- --check`、`cargo clippy -p lang-frontend -p lang-codegen -p lang-lsp -p lang-cli --all-targets -- -D warnings`、`cargo test -p lang-frontend --tests`、`python3 scripts/check_docs.py`、`test_check_docs.py` | fmt、四 crate clippy、frontend 全部集成测试、`check_docs.py`（2891 文件）、`test_check_docs.py`（41/41）均通过 | Linux 与全量测试套件由 PR 的 CI 覆盖 |

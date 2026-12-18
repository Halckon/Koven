# SPEC-0333: 静态 Map 返回调用的双入口闭合

> **性质**：后继实施合同 · **状态**：done · **读取时机**：修复已保留的普通静态调用缺口时 · **唯一真源**：本片范围与验收；语义以现行 Guide 为准

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P4-0333` |
| 批准依据 | 用户要求将0331范围审计确认的独立旧调用缺口登记为明确后继，不扩大F或转交D10 |
| 基线 | main `a2a7e4b6833977fcae26d6420f193ea1ac7d53df`、备份 `60512fda0677b07abb77f10d88242f7a16edd1fb`、验收头 `91e8be08187413afa4c5af9bcb62cff89c70f753` |
| 前置 Spec | [SPEC-0331 Map provider](0331-map-borrowed-iteration.md)的已交付事实；后续从实际合并main另建 `feature/spec-0333-static-map-callers`，当前未实施 |
| 合同 | [Guide08成员/companion](../../guide/08-class-family-members.md)、[Guide10借用](../../guide/10-ownership-borrowing-drop.md)；不新增语义 |
| 影响范围 | 单文件调用选择/receiver与owned结果、Unit companion可达模板、完整调用/Drop及provider组合回归 |

## 1. 有界归属与原输入

保留[原12源生成器](../../../crates/lang-codegen/src/ssa/map_provider_exits_pipeline_tests/local_reassignment/ordinary_routes.rs)的
`ordinary_route_all_sources`与`ordinary_route_all_controls`；member、companion、override、Borrow-only静态委托
各有noFor、previous、future三份原源。previous在For前以顶层make()替换成员结果，future在For后才调用；
实际被遍历owner均来自make()。原字节与golden保持，不删companion或仅收Unit成功子集。

三快照各24观察、共72观察使用独立Cargo target；每头3条noFor Unit严格native，共9次。
无For的3条Single Call Unsupported、Single companion L0165、Unit companion MissingFact在三头逐字一致；
previous companion的complete Internal也在基线存在。本有界集合未见成功→失败回归，不推论全部语言无回归。
固定91e8观察为9个入口成功、15个入口失败；collector的3次Rust退出0只表示全部观察收齐，不算24全过。

## 2. 具体修复义务

- Single普通class成员及concrete override/Borrow静态委托的实际callee、receiver、owned Map结果交付；
  现value-class Int/Boolean窄准入不足，不以返回类型/方法文本建立特例。
- Single companion的关联函数选择与原诊断事实链；有效源码不得留下MissingRequiredFact Internal。
- Unit把已正确解析的companion Symbol纳入真实可达模板，保持无receiver命名空间合同；
  generic companion不得隐式捕获enclosing类型参数。
- provider出生本身的额外门属于0331，不能转交本片：已支持普通Call形成的当前named owner及temporary
  要保留实际birth/current epoch/全incoming和最终Drop；修共享调用后重验原组合，不用noFor失败豁免For证明。

## 3. 成功标准与非目标

- [x] 先把原12源×双入口24项恢复为真实成功目标，保存现有15失败的阶段/位置及源码身份。
- [x] 同分析FE选中callee/参数槽位与mode/receiver/CallReturn清理，SSA完整owner/loan/入边/全部受保护使用可追溯。
- [x] 24项完整SSA/LLVM及普通native逐项exit0、完整golden、空stderr；再核current-member出生与退出组合。
- [x] 无owner复活、重复求值、重复Drop；含Resource marker与原参数求值顺序，不以输出替代静态身份。
- [ ] 独立审查、工程门和精确新头双宿主CI；故障注入/校准/合成损坏/sanitizer对照只在CI。

不扩动态interface value、一般Inout/Field native、nullable String ABI、条件借用、Guide或D10。
这是合法源码的既有实现债，不是Guide staging；本登记不表示修复或自动解除0331的其他阻断。


## 4. 相同静态 receiver 前置的有界成员邻控

固定scope P24将Borrow Map scanner放入普通class实际成员，原两份源码与golden见
[For](../../../crates/lang-codegen/tests/fixtures/map-provider-scope-0331/P24-for.ko)及
[无For](../../../crates/lang-codegen/tests/fixtures/map-provider-scope-0331/P24-control.ko)。
两入口四观察：Unit两项完整SSA/LLVM成功；Single两项均在实际 `reader.scan(source)` Call
lower Unsupported，保留原位置，不能改称provider已拒绝即通过。这是本片同类具体class receiver
调用前置邻控，不是新动态interface支持；原12源24项成功目标保持，另将此四项完整正验纳入后继，
合计28项而非替换原目标。当前未修复、未native，Unit For既有绿仍需后继回归。

## 5. 2026-12-17 双入口闭合实施与本地验证

在 `SPEC-0818`（Unit 静态 companion lowering）与 ADR-0031 / Guide 02（单文件 `MemoryDocument` 与项目 `Unit` 管线统一）落地后，本片在 `feature/spec-0333-static-map-callers` 将全部 28 项成功目标与 current-member/companion 出生组合恢复为真实双入口正验：

- `ordinary_routes.rs` 与 `ordinary_routes/graph.rs`：移除 `Tools.other` 过滤，支持无 receiver 的 companion 命名空间合同，将 12 原源（member/companion/override/Borrow-only delegation × no-for-control/previous-epoch/future-epoch）全部纳入 `MemoryDocument` + rooted `Unit` 双入口同分析 FE + SSA 图 + LLVM 校验（24/24）。
- `native_map_provider_d10_w09_tests.rs`：补齐 12 原源 × 双入口（`emit_link_and_run` + `run_unit`）全部 24 项普通 native 回归。
- `scope_member_parameter.rs` 与 `native_map_provider_tests.rs`：将 §4 `P24-for` / `P24-control` 扩展至 `MemoryDocument` + rooted `Unit` 双入口 FE/SSA/LLVM 与普通 native（4/4，合计 28/28）。
- `local_arguments.rs` 与 `local_arguments/facts.rs`：将 current-member/companion 出生与退出组合（4 路由 × current-owner/direct-temporary）全部纳入双入口 SSA/LLVM 与 native 校验（40/40）。
- `unit_companion_boundary_tests.rs`：新增泛型类 companion 不隐式捕获外层类型参数 `T` 的边界回归（含无自有泛型参数与带自有 `<U>` 两种形式）。
- 本地验证（macOS arm64 + LLVM 21）：上述全部测试、`cargo fmt --all -- --check`、`cargo clippy -p lang-codegen --all-targets -- -D warnings`、`check_rust_sizes.py` 与 `check_docs.py` 均通过；尚待精确新头双宿主 CI 后收口归档。

> **归档记录（2026-12-17）**：PR #910（`cc0149d73`）已合入主干并通过 CI，归档收口。

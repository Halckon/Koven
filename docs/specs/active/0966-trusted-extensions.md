# SPEC-0966：可信扩展声明统一基底

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护扩展声明准入、扩展调用查找、N1a/String 扩展绑定或 L0176 时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2（扩展声明准入、查找与选择）；4/5 复用既有调用 lowering |
| 语言规范 | [Guide 05 可信扩展声明](../../guide/05-declarations-callables.md#可信扩展声明)（v0.86，[启用账本](../../archive/migrations/v0.86-enablement.md)） |
| 路线图 | L6b、S3、L16 的共同前置（[提案 §3.1](../../proposals/v1-undefined-surfaces.md#31-可信扩展声明的统一基底l6bs3l16-共同前置)） |
| 前置 | [SPEC-0886](0886-text-queries.md) String 扩展白名单；N1a 范围扩展 |

## 背景

v0.86 前，显式 receiver 只有两张封闭白名单：String Borrow 扩展按函数名与精确签名逐个登记
（`BoundTextExtensionKind`），N1a 范围扩展只认产出 `View` 的 List/View receiver。后续 math、集合算法
与高层 API 都需要新的 receiver 和普通值结果；继续逐个加名字就是按算法名加 intrinsic。

## 用户决定（2026-12-14）

- Q-A1 是：两张白名单合并为一项可信扩展声明能力，只限可信标准源。
- Q-A5 a：用户源码声明扩展用专用码 L0176；L0076（`inout` receiver，Phase 1）与 L0164（可信源中超出集合）保留。
- Q-A4：`inout` receiver 留第二批；Q-A3：用户扩展留 v2。
- Q-A2 a（扩展属性）是新增语法，须先过 F5 门禁，不在本片。

## 范围

1. 准入：可信标准源中，receiver 为 Guide 05 表内类型、mode 为 `borrow`、结果为 owned 值（或 N1a carrier）的扩展
   声明全部可绑定，不再要求函数名或签名出现在白名单。现有 String 与 N1a 扩展改走同一准入，行为不变。
2. 拒绝：非可信源扩展声明一律 L0176（primary 为 receiver 类型）；可信源超出集合仍 L0164。
3. 查找：成员优先且不回退；按 package 显式 import 可见；receiver 规范化类型结构匹配（集合元素可解出扩展类型参数），
   不做 List/MutableList 互配、widening 或可空解包；候选按既有 L0123/L0124。
4. 不发布新的标准库扩展成员（留给 L6b/S3/L16 各自的 Spec）。

## 设计

1. **绑定**：新增 `TrustedExtensionBinding`（`type_checking/trusted_extension.rs`），只记录来源、canonical callable、
   receiver 类型模板与 receiver span。签名阶段 `signatures/trusted_extension.rs` 在非 N1a carrier 的扩展上检查
   `borrow` receiver、owned 结果与 Guide 05 receiver 集合，再经 F6 共享内核 `can_bind_text_extension_by`
   （授权短路 + span 来源一致）绑定。函数名、参数与具体结果类型不再参与准入；原
   `signatures/text_extension.rs` 白名单绑定删除，`UnitCallableSignature::text_extension` 改为 `trusted_extension`。
2. **来源**：`TypeEnvironment::is_trusted_extension_source` = 文本授权 ∨ 范围扩展授权，复用宿主现有授权，
   不新增第二套授权；只有 producer 授权（`authorize_range_source`）不构成扩展来源。
3. **拒绝**：扩展声明未绑定时，可信源报 L0164（dot 处，消息不变），非可信源报 L0176（receiver 类型处）。
   依赖该拒绝的两处恢复（类型检查 `receiver_recovery`、所有权 `missing_name_receiver`）同时认可两种码。
4. **查找**：`calls/trusted_extension.rs` 取代 String 专用候选。内建标量 receiver 直接查可信扩展；
   intrinsic 容器在范围扩展候选之外追加可信扩展候选；结构匹配只允许元素位置是扩展自身类型参数，
   其余必须相同（不做 List/MutableList 互配、widening 或可空解包）。receiver 模板与范围扩展共用泛型推导入口。
   数值内建成员入口（`checkedPlus`、`toLong` 等）只在 receiver 没有该内建成员且存在可见可信扩展时才让位，
   取代原来按 String 扩展名的特判（成员优先）。
5. **lowering**：下游原按 `text_extension()` 判断的点改用 `trusted_extension()`；扩展体内的 `this` 在没有
   nominal receiver 时按合成 Borrow 参数读取（`unit_lower.rs`），使标量与容器 receiver 也走普通直接调用。
6. **F6 内核**：`text_extension_signature_matches` 与 `TextExtensionKind` 只剩单文件历史 oracle（`#[cfg(test)]`）
   与 Kani/Lean 证明使用，生产构建对其 `allow(dead_code)`；Lean `F6ExtensionBinding` 与 Kani harness 未改。

## 验收（先写失败测试）

| 项 | 证据 | 结果 |
|---|---|---|
| 现有 String 扩展、N1a take/drop/dropLast 回归不变 | `lang-frontend` 全量 4562 通过 / 0 失败（22 ignored，既有）；`lang-codegen --lib -- text_extension trusted_extension range` 569 通过；`native_cli -- text_bytes take drop` 64 通过；`range_project_cli`/`test_cli`/`doc_cli` 64 通过；`kovenc standard_sources` 17 通过 | 通过（2026-12-15，macOS 本地） |
| 可信源中新 receiver（标量、`Array<T>`、`MutableList<T>`）与 owned 结果的扩展不经白名单即可绑定并调用 | `tests/type_trusted_extension.rs` 准入全部 receiver；`type_text_extension.rs` 任意名字/签名准入；codegen `trusted_extension_tests` 生成 direct call、SSA 校验与 LLVM 渲染 | 通过 |
| 用户源码 `fun Int.f()`、`borrow fun String.f()`、`fun <T> List<T>.f()` 均报 L0176，不再是 L0164 | `type_trusted_extension.rs`、`type_declaration_frontier.rs`、`type_range_extension.rs`、`type_range_source_authority.rs`、`unit_recovery_this*.rs`；CLI `test_cli/discovery.rs`、`range_project_cli/drop_algorithms.rs`、`standard_sources` 伪造源 | 通过；native_cli 未新增专门 L0176 用例，CLI 级证据来自 `test_cli`/`range_project_cli` |
| 成员优先不回退、未 import 不可见、`List` 扩展不匹配 `MutableList` receiver、同名同参歧义 L0124 | `type_trusted_extension.rs` 四个定向用例 | 通过（未 import / 不匹配只断言不发布 receiver 调用，见剩余不确定性） |
| 可信标准扩展在 native 上调用 | 现有 String 扩展与 N1a take/drop 的 native_cli 回归；新 receiver 只有 codegen SSA/LLVM 渲染证据 | 部分：本片不发布新 std 扩展成员，新 receiver 的 native 执行未跑 |

## 剩余不确定性

- 可信源判定沿用现行宿主授权：`TypeEnvironment::is_trusted_extension_source` = 文本源授权 ∪ 范围扩展源授权。
  F6 `extension_binding_kernel` 生产路径只复用 `can_bind_text_extension_by`，`text_extension_signature_matches`
  退为证明/测试专用（`cfg_attr(not(any(test, kani)), allow(dead_code))`）；Lean `F6ExtensionBinding` 与 Kani harness 未改。
- 新 receiver 没有已发布的 std 扩展成员，native 执行只由 SSA 校验与 LLVM 渲染佐证；首个真实成员（L6b/S3/L16）落地时需补 native_cli。
- 未 import 或 receiver 不匹配的调用不发布 receiver 调用，恢复保持 deferred、无类型诊断，与既有 String 扩展行为一致；
  是否需要专门诊断留给后续 Spec。
- 单文件 `#[cfg(test)]` 历史 oracle 仍走 String 白名单与 L0164，不作为生产语义。
- 用户源码扩展现在于签名阶段报 L0176（receiver 类型 span），`receiver_recovery` 与所有权 `missing_name_receiver`
  同时接受 L0164（点）与 L0176（receiver）两种已诊断形状。

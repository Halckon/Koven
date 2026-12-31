# V1 nested mutating closure：同词法作用域只读 wrapper 窄实现合同

> **性质**：非规范工程候选及历史验收证据 · **状态**：未启用新语言规则；仅已获批准的窄内部实施合同 · **读取时机**：同词法作用域 writer/wrapper 的定向实现、复审与验收 · **唯一真源**：现行 Guide、已启用 Spec 与 ADR；实际交付状态以 [E3 核销清单](../../conformance/refine-extended/coverage-checklist.md) 为准。本页不构成独立启用或扩大生产准入的依据。

状态：用户 2026-12-31 20:43 批准窄开发；当前完成独立 SSA proof-stage 和源码 facts nomination 两段私有候选测试源码，**未构建、未启用生产准入、未交付**。

依据：[Guide 07](../guide/07-calls-lambdas-closures.md)、ADR-0036、[SPEC-1570](../archive/specs/1570-v1-bound-mutating-closures.md)。

## 范围

原既有语言合同之内，只考虑同一词法函数内先形成一个 writer，唯一可写捕获一个 Copyable `Int` 根，无函数值形参或捕获。另一个非 move 只读 wrapper 唯一捕获已形成 writer，仅直接同步顺序调用一次或两次，wrapper 本身只在同一词法函数直接调用一次。不引入新 ABI，不把独占环境转换为一般共享可重入环境。

```kotlin
fun main() {
    var n = 0
    val writer = { n += 1; println("${n}") }
    val twice = { writer(); writer() }
    twice()
}
```

现状：check 接受，已知限制为 build UnsupportedNode；从本地根持久槽延长捕获需新不重叠证明，现有拒绝暂保留。

## 独立凭据及生产激活前门禁

- 从已解析名称、类型、所有权事实及准确的 source/lexical owner 中冻结实际局部绑定、根槽、两个形成点、thunk、调用点；不得从待验证的 capture operand 反推期望。复用 Refine slot→SSA identity 的现有 scoped snapshot 提交模式。
- 生产独立 verifier 按实际 ValueId、FunctionId、InstructionId、LoanId、SourceId+Span 校验，结合 `borrowed_callable_contents` 的当前传递依赖；拒绝来源不明、重复凭据或同签名错误身份。
- Writer 不存在未知调用、函数值参数/捕获、递归调用或动态回调；wrapper 仅在真实 thunk field0 投影对应 writer view，调用顺序及次数明确。无其它入口、地址取得、多余形成点、逃逸、借出/交付 wrapper。
- Host 的实际 tape：同一根 slot open→整槽独占再借→writer 形成→writer 共享借用→只读 CallableView→wrapper 形成→调用→wrapper drop→parent end→writer drop→root close。对等价但尚未证明的邻接组合保持拒绝，定向 proof 不能替代一般所有权、类型、CFG 及 ABI 校验。
- 先完成物理 proof-stage 与正式来源计划；生产消费仅在证据完整、独立校验和复杂度复审通过后接入。以编译单元/模块一次建立 per-ID 索引，不能让每个候选重复扫描全模块。任何证明不完整均保留原拒绝。

## 验收

1. SSA 私有 proof-stage：`closure_operation_tests::narrow_writer_wrapper::narrow_wrapper_physical_candidate_rejects_identity_and_overlap_mutations`；一/两次构造正控，错 writer/root/thunk/ingress/capture 或 drop/end 次序和三次调用负控；全局 `verify_program` 在第一阶段仍拒绝原形态。
2. 冻结后的来源凭据实际验证：错误同签名 writer、错 root、swap capture、错 callsite、错 thunk、错误 loan/drop、额外直接/间接调用、额外形成点及伪造 transitive content 均拒绝。
3. 最终严格 Refine、SSA、LLVM、Default Single/Project 实际 stdout（1 或 1/2）验证；root 在真实 ASAP 结束后读取时额外核对；slot 只打开及归还一次。不得提前将已知限制或旧原子性负控标成已支持。修复后迁移正例精确旧断言，但保持其他拒绝与原子性检查。
4. 保持 SPEC-1570 的 MoveOnly nested 根 L0164；保留 reentrant、动态、递归 writer、共享 live root 冲突、return/field/own/move/thread 以及 wider nested/wrapper 负控。高阶 writer 的 callable formal 另案，未证实不重入前依然拒绝。

本案依附 E2/E3 canonical checklists，不另建第二套核销台账。

### 第二私有门：真实 Unit 来源 nomination

`unit_plan::narrow_writer_wrapper::source_nomination_uses_real_ordinary_names_types_captures_and_call_sites` 使用真实普通 check 产物，按一份 compilation unit 预索引 capture / 名称引用。仅接受明确的四条词法语句、唯一 Int 根、writer 的单根赋值（可选 intrinsic println 插值）、wrapper 的一/两次调用、同一 wrapper 的一次直调；冻结 SourceUnitId、DeclarationId、root/writer/wrapper symbol 和 expression IDs、每个实际 Span，并核对真正 UnitCallableOrigin 与 dispatch 事实。相同偏移另一文件、三次 wrapper 内调用、额外 wrapper 入口均不被提名。这个计划尚未映射为 Refine slot / SSA ids，旧生产拒绝不变。

物理第一门目前加强为 fixture-issued distinct spans、完整单 block tape、确切 initial ValueId、单 thunk projection→整数写→end→return，模块入口一次建索引以及指定旧验证器拒绝 reason。它暂不接受真实 `+=` 的 overflow CFG 或 println 的完整借用/析构 tape；必须在后续真实发射证据形成后补齐，不能由源码形态替代。

### 同分析身份与首轮串行门禁

此阶段的 Index 只持有封闭的 `OwnedCompilationUnitView`，且须携带同次分析的 final-type receipt。names、typed、ownership、parsed 不能再分别传给 nomination；输入文件、capture、name-reference 均一次索引。混入相同 SourceId、同样字节但重新执行的独立名称/类型/所有权分析，以及同 offset 的另一源码，必须在交接前拒绝；无 final receipt 也拒绝。

首轮定向 selector（Mac 唯一串行 runner；不能并行 cargo）：
- `cargo test -p lang-codegen --lib ssa::closure_operation_tests::narrow_writer_wrapper::narrow_wrapper_physical_candidate_rejects_identity_and_overlap_mutations -- --exact`
- `cargo test -p lang-codegen --lib ssa::unit_plan::narrow_writer_wrapper::source_nomination_uses_real_ordinary_names_types_captures_and_call_sites -- --exact`

两者均为 private proof-stage：来自真实 source 的 `+=` 和 intrinsic println receipt 与 literal assignment 的 synthetic physical tape 不是同一证据。任何失败均先保留现有生产拒绝并修复对应私有证据，不改 Guide 或标准库 ABI、不降低验收断言、不修改 known-limitations。真实 native/Project、普通路径 Refine/SSA/LLVM、实际算术 overflow 和打印借用/drop 未验。

### 34d55d0 首轮实际验证及源码修正

实际候选 `34d55d0ea`：private synthetic physical mutations selector 1/1 PASS；source nomination selector 在第一个正例 `fun main() { var n = 0; val w = { n = 1 }; val x = { w() }; x() }` 返回 None（line 596），0/1 PASS。现有日志仅有总拒绝，无后续门的实际观察。

源码复核定位第一个确定拒绝：parser 的 `FunctionForm::ImplicitUnitBlock` 是省略返回标注的普通 Unit block；旧 nomination 仅匹配 `FunctionForm::Explicit { body: FunctionBody::Block(..) }`，在读取任何 typed/capture/origin fact 之前返回 None。修正仅接受语义等价的 implicit Unit block 和 explicit block with no result-source marker；原有 checked signature 仍要求真实普通零参数、无 receiver、Owned Unit、同分析等全部条件。

两种源码拼写在一/两次调用正例均分别验收；三次内调用和额外 host 调用仍明确要求拒绝。source nomination 返回第一拒绝 gate（具体区分 AST、typed assignment/print/delivery、actual call dispatch、callable origin、reference inventory），不放宽任何证明或掩盖失败。仅入私有 proof-stage；未重跑两条 selector，实际 `+=`/print physical 和生产接入继续待证。

### 独立已支持 writer physical control（未运行）

用同一已封闭的普通 Unit 分析先冻结 direct writer source：唯一 Int 根、writer 形成点、`+= 1` 的真实 assignment/RHS、可信 intrinsic `println("${n}")`、一次或两次真实直接 writer callsite；再让未改动的普通 `lower_owned_unit_with_entry` 编译同一 view。此控制没有 wrapper，不为 wrapper 发证。

私有 selector：`cargo test -p lang-codegen --lib ssa::unit_plan::narrow_writer_wrapper::actual_writer_baseline::already_supported_direct_writer_has_real_checked_add_and_print_tape -- --exact --nocapture`。双布局×1/2调用共四个对照；冻结 source span→唯一 actual host/thunk（不从 ClosureConstruct 反推期待 thunk）、initializer ValueId→root slot→整槽 reborrow→writer owner，精确调用点、drop/close；实际 checked add failure/success CFG polarity、原 root projection 的正常边 transport、更新同一槽、读取同一更新值并格式化、String accumulator、共享 print loan/结束、两 String owner drop 和 projection end，核对完整 block tape，最后渲染实际 LLVM。若任一推导与实际 emitter 不一致，须依据同一日志物理 SSA 观察修正 private proof，而非弱化既有 verifier。源事实与 SSA 尚未通过该 selector 实测，源 wrapper nomination 的前一轮实际 retest 独立进行。

现有 production `form_callable` 对嵌套 writer formation 的拒绝及通用 verifier 保持完全不变；只有 writer baseline 及源 wrapper nomination 实测后，再做独立 actual wrapper 发射观察。不能把受支持 direct writer control 的实际身份或 source span 移植为另一份源码的 wrapper 凭据。

### Sealed actual wrapper emission observation (source-only, not accepted capability)

76ad private nomination rerun PASS for both implicit and explicit Unit forms (e23-proof-repair-76ad3ff-actual-20261231-212557); the earlier literal-only synthetic physical mutation test was independently PASS. Neither is a native or ordinary wrapper proof.

The new private cfg(test)-only observation activates for one sealed source plan, same analysis objects, exact source unit, host declaration, writer/wrapper source spans and Shared capture of the already formed Exclusive single Int writer. It records the actual Refine root/init/held/owner/view/parent slots and maps them to actual emitted ValueId/LoanId via the ordinary emitter; verifies the root/initial and capture identities against the actual rejected program, including the actual writer and wrapper thunk IDs and unique exact host ingress. It logs the original complete SSA candidate and unchanged verification result before identity assertions. The normal verifier continues rejecting the wrapper capture; the default unarmed path must still reject. There is no alternative verifier, public switch, ABI, native acceptance, or production change. Candidate artifacts are forensic only; the original verifier rejection still returns an error. No scope widening.

Private serial selector: `cargo test -p lang-codegen --lib ssa::unit_plan::narrow_writer_wrapper::emission_probe::sealed_private_wrapper_observes_actual_emission_without_verifier_permission -- --exact --nocapture`. Two layouts, one literal call and a two-call real +=/println candidate. If any earlier gate rejects, report first real gate and preserve the old verifier. Exact writer body and wrapper thunk/call/drop tape (including actual checked arithmetic, print and all borrow ends, root close, module ingress and no escape) still need independent complete proof before any production proposal.

### Direct writer control: actual Copyable frame lifetime correction

The first actual `3cbd75f1` control in `e23-mbc01-r07-3cbd75f-actual-20261231-213734` lowered through the existing ordinary Refine host and writer thunk. Actual host: initializer, open %l0, exclusive whole-root reborrow %l1, writer construct, exact invoke, writer Drop, normal Return; no Close. The private selector failed at the fictitious Close assertion before the later checked arithmetic/print assertions.

This is the existing Copyable frame contract, not a source admission bug. ADR-0036 §1/§4 separates Copyable slot read/write from MoveOnly final cleanup. `verify_ownership/capture_slot.rs::release_copyable_slots` releases only locally opened non-MoveOnly roots with no active descendant, and `verify_ownership.rs::release_borrow_parameters` calls this before ordinary normal-exit verification. `llvm/adapter/capture_slot.rs` Open uses function-entry `entry_alloca`; Close just loads a value, not deallocation. Corrected control requires the entire exact tape, same root/held identity and sole uses, Drop then verified normal Return, actual one LLVM same-root i32 alloca/init before Return. A mutation deletes the exact final Drop from the real host and demands ordinary verifier missing-owner and active-root/held-loan errors at that return. No assertion or production state of MoveOnly/co-owned/escaping roots, no wrapper proof, no generic verifier alteration. Serial retest pending.

### Actual artifact evidence and final bounded production preconditions

Exact candidate c766a373: direct writer controlled frame/checked arithmetic/print test PASS (4 positive layouts/call-count instances, including Drop deletion verifier negatives). The sealed private wrapper emission test PASS (4 instances); the unarmed default still UnsupportedNode, original final ordinary verifier returned precisely the old forbidden capture diagnostic at the actual wrapper ClosureConstruct. The real host has 12 instructions ending wrapper Drop → shared parent End → writer Drop → Copyable frame Return, and wrapper thunk contains only its own shared field/follow, one/two direct view calls, both loan Ends and Return. Literal writer has four instructions; checked add/print writer has a genuine overflow Abort and exact checked-result/root transport into the normal mutate/format/print/End/drop/End tape. Evidence: e23-private-proof-c766a37-actual-20261231-214956. None of this is ordinary nested-writer support or a verifier permission.

The upgraded **cfg(test) only** certificate freezes exact authored literal values, source spans and lexical IDs from the sealed analysis; independently verifies the actual source-to-Refine slot-to-ValueId/LoanId receipt against complete real host, writer and wrapper tapes and a one-pass unique module ingress index. Private actual model clones mutate wrong literals and root/writer identities, wrapper source/view, loan lifetime/drop order, missing cleanup, wrong projection, duplicate/bare module ingress, checked branch polarity and stale printed value; all must be rejected by the independent full certificate. The original final verifier remains closed and must still emit only its actual old denial. Includes nonfixture identifier/literal controls and both one/two calls. Serial selector unchanged: sealed_private_wrapper_observes_actual_emission_without_verifier_permission. This new full certificate and its negatives have not yet been executed.

The intended next production handoff is explicitly separate and **not implemented** here: the ordinary sealed same-analysis Unit entry may supply one exact narrow frozen source plan attached to the ordinary planned instance; Refine records actual initial/root/held/writer/wrapper/view/parent slots, emitter resolves them to actual model IDs and source receipt; independent module verifier recomputes exact host/thunk topology and one-pass unique ingress before a permission for only that precise shared capture formation. The current synchronous callable-view borrow checks, no-reentry guard, generic verifier, ownership cleanup, escape and ABI gates remain in force. Only after this exact independent proof passes and separately authorized production wiring is reviewed may the default start supporting the bounded source forms, followed by strict Refine plus native single/Project tests and old overlap/reentry/escape negatives. Do not widen other source shapes, captures, roots or general closure storage or expose a test-only bypass.

### 22:19 final narrow integration approval; source candidate, serial validation pending

The owner approved the final ordinary integration after latest-main local 36b026299 passed the complete eight-source physical certificate and actual SSA mutation cases (e23-latest-main-36b0262-actual-20261231-221339). Scope remains the one same-lexical ordinary singleton entry, already-formed writer of one Copyable Int root, immutable read-only wrapper with one/two synchronous direct calls, exact literal assignment or checked literal addition plus intrinsic interpolation/println, complete source/host/thunk/root/call/end/drop/return identity. Nothing beyond those two measured writer tapes is nominated.

The source candidate reuses the final-type sealed ordinary Unit worklist, attaches one private source plan, and resolves writer/wrapper actual Refine slots to a normal SSA source receipt. The SSA receipt retains only immutable source spans/literals and physical IDs (not Unit symbols, expression IDs, or a frontend provider). A separate module certificate rejects a second receipt, revalidates the complete physical tape and constructs its unique direct-entrance index once; only the exact certified formation and sole active exclusive held LoanId can pass the former blanket capture refusal. All other generic content, loan, cleanup, escape, inout, ABI and reentry rules remain; an absent receipt still hits the original error. The old cfg(test) alternate emission hook no longer exists.

New exact serial selectors (not run in this donor):
- `ssa::unit_plan::narrow_writer_wrapper::actual_wrapper::ordinary_nested_writer_uses_certified_refine_and_rejects_actual_mutations`
- `ssa::unit_plan::narrow_writer_wrapper::actual_wrapper::ordinary_neighbor_writer_shapes_still_have_no_certificate`
- `ssa::unit_plan::narrow_writer_wrapper::source_nomination_uses_real_ordinary_names_types_captures_and_call_sites`
- `ssa::unit_plan::narrow_writer_wrapper::actual_writer_baseline::already_supported_direct_writer_has_real_checked_add_and_print_tape`
- `bound_mutating_closures::certified_lexical_int_writer_wrapper_runs_single_and_project`
- existing `bound_mutating_closures::reentrant_uses_of_a_writer_are_rejected` and `bound_mutating_closures::conflicting_uses_and_escapes_stay_rejected`, plus prior SSA exclusive-capture refusal controls.

The source candidate is not evidence of native success. Keep known-limitations/Guide/semantic acceptance unchanged until actual source selectors, final SSA/LLVM and genuine dual-entry native tests are green on the integrated candidate. Older private emission selector is deliberately replaced by ordinary production test with no bypass.

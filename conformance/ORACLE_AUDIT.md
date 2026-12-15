# Conformance 强 Oracle 语义推导与 Guide v0.84 章节覆盖对账账本

> 本文件由 `python3 scripts/conformance_gate.py --init-expectations` 从 `conformance/expectations.json` 确定性生成，并由 `scripts/check_docs.py`（`DocsChecker.check_conformance_corpus`）与 `scripts/tests/test_conformance_gate.py` 自动校验同步。

## 1. Guide v0.84 章节覆盖与正/负向极性汇总（199 Probes）

| Guide v0.84 章节 | Probe 总数 | `run_ok` | `compile_fail` | `runtime_abort` | `known_unimplemented` | 能力通过 (`capability_passed`) | 正/负向极性状态 (`polarity_status`) |
|---|---:|---:|---:|---:|---:|---:|---|
| [01-lexical.md](../docs/guide/01-lexical.md) | 6 | 5 | 1 | 0 | 0 | 6 / 6 | `both_positive_and_negative` |
| [02-names-files-packages.md](../docs/guide/02-names-files-packages.md) | 6 | 3 | 3 | 0 | 0 | 6 / 6 | `both_positive_and_negative` |
| [03-types-generics.md](../docs/guide/03-types-generics.md) | 14 | 12 | 1 | 1 | 0 | 14 / 14 | `both_positive_and_negative` |
| [04-expressions-operators.md](../docs/guide/04-expressions-operators.md) | 10 | 6 | 2 | 2 | 0 | 10 / 10 | `both_positive_and_negative` |
| [05-declarations-callables.md](../docs/guide/05-declarations-callables.md) | 6 | 3 | 3 | 0 | 0 | 6 / 6 | `both_positive_and_negative` |
| [06-blocks-control-flow.md](../docs/guide/06-blocks-control-flow.md) | 20 | 18 | 2 | 0 | 0 | 20 / 20 | `both_positive_and_negative` |
| [07-calls-lambdas-closures.md](../docs/guide/07-calls-lambdas-closures.md) | 13 | 11 | 2 | 0 | 0 | 13 / 13 | `both_positive_and_negative` |
| [08-class-family-members.md](../docs/guide/08-class-family-members.md) | 20 | 19 | 1 | 0 | 0 | 20 / 20 | `both_positive_and_negative` |
| [09-nullability-errors.md](../docs/guide/09-nullability-errors.md) | 20 | 16 | 2 | 1 | 1 | 19 / 20 | `both_positive_and_negative` |
| [10-ownership-borrowing-drop.md](../docs/guide/10-ownership-borrowing-drop.md) | 13 | 9 | 4 | 0 | 0 | 13 / 13 | `both_positive_and_negative` |
| [11-copyability-layout-construction.md](../docs/guide/11-copyability-layout-construction.md) | 7 | 6 | 1 | 0 | 0 | 7 / 7 | `both_positive_and_negative` |
| [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | 49 | 47 | 2 | 0 | 0 | 49 / 49 | `both_positive_and_negative` |
| [13-program-runtime-standard-library.md](../docs/guide/13-program-runtime-standard-library.md) | 15 | 11 | 1 | 0 | 3 | 12 / 15 | `both_positive_and_negative` |
| **合计** | **199** | **166** | **25** | **4** | **4** | **195 / 199** | **13 双极性 / 0 仅正向** |

- **正/负向双极性覆盖章节（13 / 13）**：`01-lexical.md`, `02-names-files-packages.md`, `03-types-generics.md`, `04-expressions-operators.md`, `05-declarations-callables.md`, `06-blocks-control-flow.md`, `07-calls-lambdas-closures.md`, `08-class-family-members.md`, `09-nullability-errors.md`, `10-ownership-borrowing-drop.md`, `11-copyability-layout-construction.md`, `12-collections-destructuring.md`, `13-program-runtime-standard-library.md`（同时具备 `run_ok` 正向运行探针与 `compile_fail` / `runtime_abort` 负向拒绝或中止探针）。
- **仅正向覆盖章节（0 / 13，待后续补充独立负向诊断探针）**：（当前语料库内仅有 `run_ok` 与 `known_unimplemented` 探针，尚无独立 `compile_fail` / `runtime_abort` 探针）。

### 1.1 负向诊断码与运行时中止契约矩阵（25 `compile_fail` + 4 `runtime_abort`）

| 负向契约标识 | `diagnostic.rs` 符号常量 / 中止类别 | 覆盖 Guide 章节 | 关联 Probe 数量 | 绑定 Probe 列表 |
|---|---|---|---:|---|
| `FE:L0008` | `INVALID_NUMERIC_LITERAL` | [01-lexical.md](../docs/guide/01-lexical.md) | 1 | `z01_neg_invalid_int_suffix` |
| `FE:L0042` | `UNSUPPORTED_DESTRUCTURING_FORM` | [11-copyability-layout-construction.md](../docs/guide/11-copyability-layout-construction.md) | 1 | `z04_neg_destructure_discard` |
| `FE:L0080` | `UNRESOLVED_NAME` | [02-names-files-packages.md](../docs/guide/02-names-files-packages.md), [04-expressions-operators.md](../docs/guide/04-expressions-operators.md) | 4 | `r01_bogus_member`, `r02_bogus_member_str`, `y02_take_no_import`, `z19_neg_char_to_int` |
| `FE:L0084` | `TYPE_MISMATCH` | [05-declarations-callables.md](../docs/guide/05-declarations-callables.md), [04-expressions-operators.md](../docs/guide/04-expressions-operators.md) | 2 | `p01_int_print`, `v02_assign_chain` |
| `FE:L0085` | `INVALID_OPERAND_TYPES` | [09-nullability-errors.md](../docs/guide/09-nullability-errors.md), [03-types-generics.md](../docs/guide/03-types-generics.md) | 2 | `s04_question_on_nullable`, `z30_neg_equatable_ordinary_class` |
| `FE:L0088` | `MISSING_RETURN` | [05-declarations-callables.md](../docs/guide/05-declarations-callables.md) | 1 | `z21_neg_missing_return` |
| `FE:L0089` | `NO_COMMON_BRANCH_TYPE` | [06-blocks-control-flow.md](../docs/guide/06-blocks-control-flow.md) | 1 | `v04_stmt_if_mixed` |
| `FE:L0112` | `WHEN_BRANCH_TYPE` | [06-blocks-control-flow.md](../docs/guide/06-blocks-control-flow.md) | 1 | `p43_if_join_any` |
| `FE:L0117` | `INVALID_BOX_ARGUMENT` | [08-class-family-members.md](../docs/guide/08-class-family-members.md) | 1 | `z03_neg_box_ordinary_class` |
| `FE:L0131` | `USE_AFTER_MOVE` | [10-ownership-borrowing-drop.md](../docs/guide/10-ownership-borrowing-drop.md) | 1 | `z40_neg_move_enum_use_after_consume` |
| `FE:L0132` | `PARTIAL_MOVE` | [10-ownership-borrowing-drop.md](../docs/guide/10-ownership-borrowing-drop.md) | 1 | `p25_linked_iter` |
| `FE:L0133` | `MOVE_FROM_BORROWED_BINDING` | [10-ownership-borrowing-drop.md](../docs/guide/10-ownership-borrowing-drop.md), [07-calls-lambdas-closures.md](../docs/guide/07-calls-lambdas-closures.md) | 2 | `p25_linked_iter`, `z45_neg_loop_lambda_error_order` |
| `FE:L0135` | `LOAN_CONFLICT` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | 1 | `w06_map_mutate_in_loop` |
| `FE:L0138` | `ILLEGAL_OWNED_CAPTURE` | [07-calls-lambdas-closures.md](../docs/guide/07-calls-lambdas-closures.md) | 1 | `z02_neg_move_closure_borrow_capture` |
| `FE:L0150` | `EXACT_IMPORT_BINDING_CONFLICT` | [13-program-runtime-standard-library.md](../docs/guide/13-program-runtime-standard-library.md) | 1 | `z05_neg_redeclare_result` |
| `FE:L0162` | `INVALID_BORROW_CONTRACT` | [10-ownership-borrowing-drop.md](../docs/guide/10-ownership-borrowing-drop.md) | 1 | `z23_neg_borrow_escape` |
| `FE:L0164` | `UNSUPPORTED_BORROW_FLOW` | [10-ownership-borrowing-drop.md](../docs/guide/10-ownership-borrowing-drop.md) | 1 | `q17_generic_class` |
| `FE:L0167` | `UNSUPPORTED_TOP_LEVEL_RUNTIME_VALUE` | [05-declarations-callables.md](../docs/guide/05-declarations-callables.md) | 1 | `p23_global_var` |
| `FE:L0171` | `DISCARDED_RESULT` | [09-nullability-errors.md](../docs/guide/09-nullability-errors.md) | 1 | `z20_neg_discard_result` |
| `FE:L0172` | `DESTRUCTURING_WITHOUT_COMPONENTS` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | 1 | `z35_neg_destructure_non_value` |
| `abort:integer overflow in +` | `SIGABRT (exit 134)` | [04-expressions-operators.md](../docs/guide/04-expressions-operators.md) | 1 | `p04_overflow` |
| `abort:boom` | `SIGABRT (exit 134)` | [09-nullability-errors.md](../docs/guide/09-nullability-errors.md) | 1 | `p45_abort_message` |
| `abort:value out of range for ULong` | `SIGABRT (exit 134)` | [03-types-generics.md](../docs/guide/03-types-generics.md) | 1 | `v12_convert_abort` |
| `abort:value out of range for Int` | `SIGABRT (exit 134)` | [04-expressions-operators.md](../docs/guide/04-expressions-operators.md) | 1 | `z17_float_to_int_abort` |

- 25 个 `compile_fail` 探针按 `diagnostic_ranges` 核对每条主诊断的编号、源文件与完整范围。同一编号可重复。项目入口的包头行偏移映射回原始源码。

### 1.2 历史基线 `baseline-aef3f4f8.tsv` 演进与零退化对账汇总（199 Probes）

| 演进分类 (`baseline_evolution`) | 历史基线状态 (`baseline-aef3f4f8.tsv`) | 当前强 Oracle 状态 (`expectations.json`) | Probe 数量 | 代表性 / 完整 Probe 列表 |
|---|---|---|---:|---|
| `baseline_ok_preserved` | `OK` | `run_ok`（精确字节匹配） | 89 | 历史 `OK` 基线 100% 保持通过（含 `q12_companion_const` 匿名 `companion { }` 语法更新） |
| `promoted_to_run_ok` | `BE:InvalidSsa` / `BE:MissingFact` / `BE:UnsupportedNode` / `ERR` / `FE:L0080` / `FE:L0085` / `FE:L0111` / `FE:L0135` / `FE:L0165` | `run_ok`（新晋能力通过） | 49 | `e01_enum_when_bool_return`, `e02_enum_when_stmt_println`, `e03_enum_when_bool_val`, `p02_interp`, `p03b_byte_literal_cmp`, `p05_double`, `p06_char`, `p08_when_int`, `p11_interface_bound`, `p12b_class_field_assign`, `p12c_inout_param`, `p14_nullable`, `p14b_nullable_simple`, `p14c_nullable_int`, `p15_elvis`, `p16_result_q`, `p16b_result_string`, `p17_lambda`, `p17b_lambda_nocapture`, `p18_move_closure`, `p21_box_enum`, `p22_rc`, `p25b_linked_recursive`, `p28_companion`, `p35_value_eq`, `p37_is_generic_case`, `p40_nested_generic_class`, `p41_when_string`, `p42_lambda_mutate`, `p49_when_enum_no_payload`, `p50_enum_method`, `q02_lambda_arg_inline`, `q03_fn_ref`, `q05_nullable_param`, `q08_enum_string_payload`, `q09_inout_class_param`, `s01_result_builtin`, `s02_pair_builtin`, `s03_to_pair`, `t03_vmethod_generic`, `u01_enum_case_borrow_arg`, `v03_join_nullable`, `v13_while_nullable_int`, `v16_when_in_range`, `v19_stmt_when_mixed`, `x02_string_nullable_return`, `y01_import_take_for_sum`, `y03_method_take_for`, `y04_take_for_println` |
| `upgraded_to_structured_abort` | `abort(exit 1,no msg)` | `runtime_abort`（`SIGABRT` + `abort: <msg>`） | 3 | `p04_overflow`, `p45_abort_message`, `v12_convert_abort` |
| `upgraded_to_compile_fail` | `FE:L0165` | `compile_fail`（`FE:L0167` 规范拒绝） | 1 | `p23_global_var` |
| `baseline_compile_fail_preserved` | `FE:L0080`..`FE:L0164` | `compile_fail`（精确诊断序列匹配） | 11 | `p01_int_print`, `p25_linked_iter`, `p43_if_join_any`, `q17_generic_class`, `r01_bogus_member`, `r02_bogus_member_str`, `s04_question_on_nullable`, `v02_assign_chain`, `v04_stmt_if_mixed`, `w06_map_mutate_in_loop`, `y02_take_no_import` |
| `remaining_known_unimplemented` | `BE:UnsupportedNode` / `FE:L0165` / `FE:L0135` / `FE:L0080` / `ERR` | `known_unimplemented`（100% 绑定 `target_stdout` 与 `roadmap_blockers`） | 1 | `p27_thread` |
| `post_baseline_added` | `POST_BASELINE`（冻结基线后新增） | `run_ok` / `compile_fail` / `known_unimplemented` | 45 | `z01_neg_invalid_int_suffix`, `z02_neg_move_closure_borrow_capture`, `z03_neg_box_ordinary_class`, `z04_neg_destructure_discard`, `z05_neg_redeclare_result`, `z06_text_lines_split`, `z07_io_path_join`, `z08_interface_delegation`, `z09_named_destructure`, `z10_main_result_ok`, `z11_float_display`, `z12_stderr_write`, `z13_math_basics`, `z14_construction_expected`, `z15_const_double`, `z16_float_integer_conversion`, `z17_float_to_int_abort`, `z18_char_code_points`, `z19_neg_char_to_int`, `z20_neg_discard_result`, `z21_neg_missing_return`, `z22_val_diverge_return`, `z23_neg_borrow_escape`, `z24_interp_scalar_display`, `z25_float_arith`, `z26_mut_capture_multi_call`, `z27_safe_call`, `z28_box_unbox`, `z29_equatable_bound`, `z30_neg_equatable_ordinary_class`, `z31_text_search_trim`, `z32_build_string`, `z33_inout_lambda`, `z34_lambda_return_infer`, `z35_neg_destructure_non_value`, `z36_nested_member_assign`, `z37_nullable_scalar_field`, `z38_generic_companion_factory`, `z39_move_enum_consume`, `z40_neg_move_enum_use_after_consume`, `z41_std_error_display`, `z42_net_listener_loopback`, `z43_when_resource_custody`, `z44_net_borrowed_addr_before_close`, `z45_neg_loop_lambda_error_order` |
| `regressed_from_baseline_ok` | `OK` | 非 `run_ok`（基线退化） | 0 | 无（零基线退化） |

### 1.3 `v046_spec_contract` 历史基线豁免项与 Spec 交付合同溯源矩阵（51 Probes）

| Spec 合同编号 | 规范文档路径 | 合同状态 | 关联豁免 Probe 数 | 交付后分布 | 绑定的 Probe 列表 |
|---|---|---|---:|---|---|
| `SPEC-0320` | [0320-enum-case-borrow-categories.md](../docs/archive/specs/0320-enum-case-borrow-categories.md) | `archived` | 5 | `run_ok`: 5 | `e01_enum_when_bool_return`, `e02_enum_when_stmt_println`, `e03_enum_when_bool_val`, `p49_when_enum_no_payload`, `u01_enum_case_borrow_arg` |
| `SPEC-0323` | [0323-final-admission-static-recovery.md](../docs/archive/specs/0323-final-admission-static-recovery.md) | `archived` | 1 | `run_ok`: 1 | `p28_companion` |
| `SPEC-0341` | [0341-shared-lowering-core.md](../docs/specs/active/0341-shared-lowering-core.md) | `active` | 3 | `run_ok`: 3 | `y01_import_take_for_sum`, `y03_method_take_for`, `y04_take_for_println` |
| `SPEC-0342` | [0342-companion-block-syntax.md](../docs/archive/specs/0342-companion-block-syntax.md) | `archived` | 1 | `run_ok`: 1 | `q12_companion_const` |
| `SPEC-0343` | [0343-top-level-const-only.md](../docs/archive/specs/0343-top-level-const-only.md) | `archived` | 1 | `compile_fail`: 1 | `p23_global_var` |
| `SPEC-0349` | [0349-builtin-result-and-check.md](../docs/archive/specs/0349-builtin-result-and-check.md) | `archived` | 4 | `run_ok`: 4 | `p16_result_q`, `p16b_result_string`, `p37_is_generic_case`, `s01_result_builtin` |
| `SPEC-0350` | [0350-ownership-refinement-nullable-pilot.md](../docs/archive/specs/0350-ownership-refinement-nullable-pilot.md) | `archived` | 7 | `run_ok`: 7 | `p14_nullable`, `p14b_nullable_simple`, `p14c_nullable_int`, `q05_nullable_param`, `v03_join_nullable`, `v13_while_nullable_int`, `x02_string_nullable_return` |
| `SPEC-0355` | [0355-abort-output.md](../docs/archive/specs/0355-abort-output.md) | `archived` | 3 | `runtime_abort`: 3 | `p04_overflow`, `p45_abort_message`, `v12_convert_abort` |
| `SPEC-0356` | [0356-refine-when-family.md](../docs/archive/specs/0356-refine-when-family.md) | `archived` | 8 | `run_ok`: 8 | `e01_enum_when_bool_return`, `e02_enum_when_stmt_println`, `e03_enum_when_bool_val`, `p08_when_int`, `p49_when_enum_no_payload`, `p50_enum_method`, `v16_when_in_range`, `v19_stmt_when_mixed` |
| `SPEC-0357` | [0357-string-when-ownership-facts.md](../docs/specs/active/0357-string-when-ownership-facts.md) | `active` | 1 | `run_ok`: 1 | `p41_when_string` |
| `SPEC-0358` | [0358-refine-assignment-inout.md](../docs/archive/specs/0358-refine-assignment-inout.md) | `archived` | 3 | `run_ok`: 3 | `p12b_class_field_assign`, `p12c_inout_param`, `q09_inout_class_param` |
| `SPEC-0359` | [0359-refine-rc.md](../docs/archive/specs/0359-refine-rc.md) | `archived` | 1 | `run_ok`: 1 | `p22_rc` |
| `SPEC-0360` | [0360-string-when-refinement.md](../docs/specs/active/0360-string-when-refinement.md) | `active` | 1 | `run_ok`: 1 | `p41_when_string` |
| `SPEC-0361` | [0361-refine-generic-value-class.md](../docs/archive/specs/0361-refine-generic-value-class.md) | `archived` | 1 | `run_ok`: 1 | `t03_vmethod_generic` |
| `SPEC-0364` | [0364-refine-closures.md](../docs/archive/specs/0364-refine-closures.md) | `archived` | 4 | `run_ok`: 4 | `p17_lambda`, `p17b_lambda_nocapture`, `p18_move_closure`, `q02_lambda_arg_inline` |
| `SPEC-0368` | [0368-text-byte-foundation.md](../docs/specs/active/0368-text-byte-foundation.md) | `active` | 1 | `run_ok`: 1 | `p16b_result_string` |
| `SPEC-0392` | [0392-compiler-layered-review.md](../docs/specs/active/0392-compiler-layered-review.md) | `active` | 5 | `run_ok`: 5 | `p02_interp`, `p05_double`, `p06_char`, `p11_interface_bound`, `p42_lambda_mutate` |
| `SPEC-0719` | [0719-inout-mutable-list-field-append.md](../docs/specs/active/0719-inout-mutable-list-field-append.md) | `active` | 1 | `run_ok`: 1 | `p40_nested_generic_class` |
| `SPEC-0814` | [0814-copyable-value-class-equality.md](../docs/specs/active/0814-copyable-value-class-equality.md) | `active` | 1 | `run_ok`: 1 | `p35_value_eq` |
| `SPEC-0818` | [0818-static-companion-native.md](../docs/specs/active/0818-static-companion-native.md) | `active` | 1 | `run_ok`: 1 | `p28_companion` |
| `SPEC-0832` | [0832-standard-pair-to.md](../docs/specs/active/0832-standard-pair-to.md) | `active` | 2 | `run_ok`: 2 | `s02_pair_builtin`, `s03_to_pair` |
| `SPEC-0837` | [0837-unbound-top-level-function-reference.md](../docs/specs/active/0837-unbound-top-level-function-reference.md) | `active` | 1 | `run_ok`: 1 | `q03_fn_ref` |
| `SPEC-0862` | [0862-result-propagation-native.md](../docs/specs/active/0862-result-propagation-native.md) | `active` | 1 | `run_ok`: 1 | `p16_result_q` |
| `SPEC-0885` | [0885-literal-operand-typing.md](../docs/specs/active/0885-literal-operand-typing.md) | `active` | 1 | `run_ok`: 1 | `p03b_byte_literal_cmp` |
| `SPEC-0891` | [0891-copyable-parameter-elvis.md](../docs/specs/active/0891-copyable-parameter-elvis.md) | `active` | 1 | `run_ok`: 1 | `p15_elvis` |

### 1.4 强 Oracle 溯源分类矩阵（`oracle_origin` Taxonomy，199 Probes + 13 Programs）

| 溯源分类 (`oracle_origin`) | 审计验证契约说明 | Probe 数 | Program 数 | 期望类型分布 (`kind`) |
|---|---|---:|---:|---|
| `single_println_literal` | 单条无循环/无插值 `println("...")` 静态字面量精确推导 | 31 | 0 | `run_ok`: 31 |
| `source_trace_audited` | 控制流、循环、集合或 `deinit` 多语句源码级人工追踪确认（`CONFIRMED_STDOUT_ORACLES`） | 57 | 0 | `run_ok`: 57 |
| `v046_spec_contract` | Guide v0.46 语法/语义变更或 `baseline-aef3f4f8.tsv` 之后合入的 Spec 合同覆盖（`V046_PROBE_OVERRIDES`） | 54 | 0 | `compile_fail`: 1, `run_ok`: 50, `runtime_abort`: 3 |
| `baseline_diagnostic_audited` | 前端负向诊断码契约确认（`error[Lxxxx]` + `diagnostic.rs::codes` 符号匹配） | 11 | 0 | `compile_fail`: 11 |
| `baseline_unimplemented_audited` | 已知未实现特性边界确认（绑定 `target_stdout` 与 `v1.json` 路线图阻塞项） | 1 | 0 | `known_unimplemented`: 1 |
| `post_baseline_audited` | 后基线新增 Guide v0.46/v0.47 与 V2 负向探针（`z` 批次，不改写冻结 `baseline-aef3f4f8.tsv`） | 45 | 0 | `compile_fail`: 13, `known_unimplemented`: 3, `run_ok`: 28, `runtime_abort`: 1 |
| `expected_txt_file` | V1 验收程序独立 `expected.txt` 黄金标准输出文件绑定（SHA-256 + 行数/字节数校验） | 0 | 13 | `known_unimplemented`: 1, `run_ok`: 12 |

### 1.5 标准输出规模与多行形态分布矩阵（`expected_lines` / `expected_bytes`）

| 输出形态分类 | 适用范围 | 条目数量 | 累计期望行数 | 累计期望字节数 | 代表性 / 完整条目明细 |
|---|---|---:|---:|---:|---|
| `single_line_stdout` | 1 行输出 Probe (`run_ok` + `known_unimplemented`) | 148 | 148 | 1332 B | 单行精确字节匹配（全部以 `\n` 结尾） |
| `multi_line_stdout` | ≥2 行输出 Probe (`run_ok` + `known_unimplemented`) | 22 | 59 | 273 B | `p10_generic_fn` (2L/12B), `p14_nullable` (2L/15B), `p32_deinit` (3L/9B), `p38_list_of_strings` (2L/4B), `q05_nullable_param` (2L/14B), `q08_enum_string_payload` (2L/8B), `q19_deep_return_cleanup` (3L/6B), `q20_replace_field` (2L/8B), `u02_list_add_loop_string` (2L/4B), `v15_map_for` (2L/4B), `w08_map_string_values` (2L/8B), `w12` (2L/8B), `w13` (2L/9B), `w15` (2L/9B), `w17` (2L/6B), `w19` (2L/6B), `x03_if_call_borrow_arg` (2L/9B), `y04_take_for_println` (2L/4B), `y05_take_borrow_val_call` (2L/4B), `y06_take_borrow_val_for` (2L/4B), `z39_move_enum_consume` (4L/26B), `z43_when_resource_custody` (13L/96B) |
| `zero_stdout_negative` | 零标准输出负向 Probe (`compile_fail` + `runtime_abort`) | 29 | 0 | 0 B | `p01_int_print`, `p04_overflow`, `p23_global_var`, `p25_linked_iter`, `p43_if_join_any`, `p45_abort_message`, `q17_generic_class`, `r01_bogus_member`, `r02_bogus_member_str`, `s04_question_on_nullable`, `v02_assign_chain`, `v04_stmt_if_mixed`, `v12_convert_abort`, `w06_map_mutate_in_loop`, `y02_take_no_import`, `z01_neg_invalid_int_suffix`, `z02_neg_move_closure_borrow_capture`, `z03_neg_box_ordinary_class`, `z04_neg_destructure_discard`, `z05_neg_redeclare_result`, `z17_float_to_int_abort`, `z19_neg_char_to_int`, `z20_neg_discard_result`, `z21_neg_missing_return`, `z23_neg_borrow_escape`, `z30_neg_equatable_ordinary_class`, `z35_neg_destructure_non_value`, `z40_neg_move_enum_use_after_consume`, `z45_neg_loop_lambda_error_order` |
| `acceptance_programs` | V1 验收程序 (`expected.txt`) | 13 | 136 | 2292 B | `config_parse` (10L/190B), `dag_refcount` (12L/199B), `enum_resource_custody` (12L/90B), `expr_eval` (6L/174B), `linked_stack` (8L/242B), `net_listener_lifecycle` (2L/13B), `query_pipeline` (8L/149B), `raii_state_machine` (28L/369B), `text_log_summary` (11L/179B), `text_pipeline_v2` (1L/15B), `varint_codec` (17L/375B), `word_count` (16L/187B), `worker_pipeline` (5L/110B) |

### 1.6 Probe 批次前缀与演进关注面分布矩阵（12 Batches，199 Probes）

| 批次前缀 (`probe_batch`) | 关注面与批次说明 | Probe 总数 | `run_ok` | `compile_fail` | `runtime_abort` | `known_unimplemented` | 能力通过 (`capability_passed`) | 批次状态 (`batch_status`) |
|---|---|---:|---:|---:|---:|---:|---:|---|
| `p` | 基础能力：标量、控制流、class/enum/value class、nullable、Result、闭包、容器、所有权等 | 59 | 52 | 4 | 2 | 1 | 58 / 59 | `partial` |
| `q` | 对 `p` 中失败项的变体复测，缩小失败条件 | 20 | 19 | 1 | 0 | 0 | 20 / 20 | `all_passed` |
| `r` | 未知成员访问，期望前端诊断 | 2 | 0 | 2 | 0 | 0 | 2 / 2 | `all_passed` |
| `s` | 标准环境：内建 `Result`、`Pair`/`to` 与 `?` 的边界 | 4 | 3 | 1 | 0 | 0 | 4 / 4 | `all_passed` |
| `t` | SPEC-0311–0318 的定向复测：value class 方法、Map/List 遍历中的跳转、短路求值 | 10 | 10 | 0 | 0 | 0 | 10 / 10 | `all_passed` |
| `u` | enum case 作借用实参、循环中 `MutableList.add` 等增量复测 | 4 | 4 | 0 | 0 | 0 | 4 / 4 | `all_passed` |
| `v` | v0.44 补全面：赋值结果、整数 Range、显式整数转换、nullable 循环、Map consume | 23 | 20 | 2 | 1 | 0 | 23 / 23 | `all_passed` |
| `w` | Map/MutableMap：遍历顺序、覆盖与删除、遍历中的跳转与借用 | 19 | 18 | 1 | 0 | 0 | 19 / 19 | `all_passed` |
| `x` | nullable class、String nullable 返回与条件中的借用实参复测 | 3 | 3 | 0 | 0 | 0 | 3 / 3 | `all_passed` |
| `y` | `koven.algorithms` 的 `take` 与 N1a 范围借用 | 6 | 5 | 1 | 0 | 0 | 6 / 6 | `all_passed` |
| `z` | Guide v0.46/v0.47 增量与 V2 负向覆盖补齐（后基线新增） | 45 | 28 | 13 | 1 | 3 | 42 / 45 | `partial` |
| `e` | enum subject `when` 在 compilation-unit 管线中的回退（E2 门槛） | 4 | 4 | 0 | 0 | 0 | 4 / 4 | `all_passed` |
| **合计** | **12 个演进批次** | **199** | **166** | **25** | **4** | **4** | **195 / 199** | **10 全通过 / 2 部分通过** |

### 1.7 未实现允许记号（`allowed_markers`）与编译阶段分布矩阵（9 Markers）

| 允许记号 (`allowed_marker`) | 归属编译阶段 | 记号契约说明 | 基线命中数 (`baseline_marker`) | 授权 Probe 数 | 授权 Program 数 |
|---|---|---|---:|---:|---:|
| `FE:L0080` | Phase 2 名称解析 | 前端未解析符号或尚未注入的标准库声明（`UNRESOLVED_NAME`） | 1 | 1 | 0 |
| `FE:L0084` | Phase 2 类型检查 | 前端类型不匹配或转换契约尚未接入（`TYPE_MISMATCH`） | 0 | 0 | 0 |
| `FE:L0085` | Phase 2 运算符类型 | 前端操作数或协议约束尚未接入（`INVALID_OPERAND_TYPES`） | 0 | 0 | 0 |
| `FE:L0148` | Phase 2 导入解析 | 前端标准库包路径或导入目标尚未实现（`UNRESOLVED_IMPORT_TARGET`） | 0 | 0 | 0 |
| `FE:L0161` | Phase 2 值语义约束 | 前端自动推导 `Hashable` 等值语义协议约束尚未接入（`HASHABLE_TYPE_ARGUMENT_BOUND`） | 0 | 0 | 0 |
| `FE:L0165` | Phase 2 最终类型准入 | 前端最终类型消费准入显式拦截（`FINAL_TYPE_ANALYSIS_INCOMPLETE`） | 0 | 0 | 0 |
| `BE:UnsupportedNode` | Phase 4 SSA Lowering | 后端 SSA 构建阶段尚未支持的语法或语义节点 | 0 | 4 | 1 |
| `BE:UnsupportedSource` | Phase 4 Native Object | 后端原生目标文件生成阶段尚未支持的调用来源 | 0 | 0 | 0 |
| `BE:MissingFact` | Phase 3/4 事实交接 | 前端到后端 lowering 所需的所有权或类型事实尚未完备 | 0 | 1 | 0 |

### 1.8 初始 85 探针（`p`/`q`/`r`/`s` 批次 A/B/C 三组）与 P2 阶段门槛对账矩阵

| 分组 | 分组定义与审计口径 | 总数 | 可运行 (`run_ok` + `runtime_abort`) | `compile_fail` | `known_unimplemented` | 阶段门槛 / 当前状态说明 |
|---|---|---:|---:|---:|---:|---|
| **A 组** | A 组：合法基础程序（P2 门槛基数） | 74 | 72 (70 + 2) | 1 (`q17_generic_class`) | 1 | P2 门槛 `≥ 70 / 74`（当前 `72 / 74`，距门槛差 `0` 项） |
| **B 组** | B 组：应拒基础探针（静态/借用/类型拒绝） | 6 | 0 | 6 | 0 | 要求 `6 / 6` 精确命中期望前端诊断码 (`pass_diagnostic`) |
| **C 组** | C 组：旧版待裁决或现行规范调整项 | 5 | 4 (`p37_is_generic_case`) | 1 (`p23_global_var`) | 0 (`p35_value_eq`, `p42_lambda_mutate`) | `p23` 规范拒绝 (`FE:L0167`)、`p37` 能力通过 (`SPEC-0349`)、`p35` 待 `L1`、`p42` 待 `S1` |

### 1.9 Guide 13 章 V2 终态完备性（正反例双极性 + 零未实现）差距矩阵

| Guide 章节 | 规范领域 | 正向已通 (`run_ok`) | 负向契约 (`compile_fail` / `abort`) | 剩余 `known_unimplemented` | 路线图阻塞项 | 关联 V1 验收程序 | V2 章节就绪状态 (`v2_status`) |
|---|---|---:|---|---|---|---|---|
| [01-lexical.md](../docs/guide/01-lexical.md) | 词法 | 5 | 1 (`FE:L0008`) | 0 | - | - | `v2_probe_ready` |
| [02-names-files-packages.md](../docs/guide/02-names-files-packages.md) | 名称、文件、Package 与 Import | 3 | 3 (`FE:L0080`) | 0 | - | - | `v2_probe_ready` |
| [03-types-generics.md](../docs/guide/03-types-generics.md) | 类型与泛型 | 12 | 2 (`abort:value out of range for ULong`, `FE:L0085`) | 0 | - | `varint_codec` | `v2_probe_ready` |
| [04-expressions-operators.md](../docs/guide/04-expressions-operators.md) | 表达式与运算符 | 6 | 4 (`abort:integer overflow in +`, `FE:L0084`, `abort:value out of range for Int`, `FE:L0080`) | 0 | - | - | `v2_probe_ready` |
| [05-declarations-callables.md](../docs/guide/05-declarations-callables.md) | 声明与 Callable | 3 | 3 (`FE:L0084`, `FE:L0167`, `FE:L0088`) | 0 | - | - | `v2_probe_ready` |
| [06-blocks-control-flow.md](../docs/guide/06-blocks-control-flow.md) | Block 与控制流 | 18 | 2 (`FE:L0112`, `FE:L0089`) | 0 | - | - | `v2_probe_ready` |
| [07-calls-lambdas-closures.md](../docs/guide/07-calls-lambdas-closures.md) | 调用、Lambda 与 Closure | 11 | 2 (`FE:L0138`, `FE:L0133`) | 0 | - | `query_pipeline` | `v2_probe_ready` |
| [08-class-family-members.md](../docs/guide/08-class-family-members.md) | Class Family、成员与 Receiver | 19 | 1 (`FE:L0117`) | 0 | - | `raii_state_machine` | `v2_probe_ready` |
| [09-nullability-errors.md](../docs/guide/09-nullability-errors.md) | 空安全与错误值 | 16 | 3 (`abort:boom`, `FE:L0085`, `FE:L0171`) | 1 (`z37_nullable_scalar_field`) | `N03` | `config_parse` | `blocked_by_roadmap` |
| [10-ownership-borrowing-drop.md](../docs/guide/10-ownership-borrowing-drop.md) | 所有权、借用与析构 | 9 | 4 (`FE:L0133`, `FE:L0132`, `FE:L0164`, `FE:L0162`, `FE:L0131`) | 0 | - | `dag_refcount`, `enum_resource_custody`, `linked_stack` | `v2_probe_ready` |
| [11-copyability-layout-construction.md](../docs/guide/11-copyability-layout-construction.md) | Copyable、布局、构造与结构移动 | 6 | 1 (`FE:L0042`) | 0 | - | `expr_eval` | `v2_probe_ready` |
| [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | 集合、索引与解构 | 47 | 2 (`FE:L0135`, `FE:L0172`) | 0 | - | `word_count` | `v2_probe_ready` |
| [13-program-runtime-standard-library.md](../docs/guide/13-program-runtime-standard-library.md) | 程序入口、Runtime 与标准库 | 11 | 1 (`FE:L0150`) | 3 (`p27_thread`, `z42_net_listener_loopback`, `z44_net_borrowed_addr_before_close`) | `L6`, `N04`, `T1` | `net_listener_lifecycle`, `text_log_summary`, `text_pipeline_v2`, `worker_pipeline` | `blocked_by_roadmap` |

### 1.10 Guide 15 规范性 Litmus 1–12 与端到端 Conformance Probe 对齐矩阵

| Litmus 编号与主题 | 归属 Guide 章节 | 关联端到端 Probe | 能力通过 (`capability_passed`) | 剩余未实现与阻塞项 | 状态 |
|---|---|---|---:|---|---|
| **Litmus 1**：基础函数与局部变量 | [05-declarations-callables.md](../docs/guide/05-declarations-callables.md) | `p01_int_print`, `p24_recursion`, `q10_var_reassign_string`, `v01_assign_unit_value` | 4 / 4 | - | `all_passed` |
| **Litmus 2**：换行分句与表达式续行 | [04-expressions-operators.md](../docs/guide/04-expressions-operators.md) | `p03_long_uint`, `t07_short_circuit_plain`, `v01_assign_unit_value`, `v02_assign_chain` | 4 / 4 | - | `all_passed` |
| **Litmus 3**：控制流与循环结构 | [06-blocks-control-flow.md](../docs/guide/06-blocks-control-flow.md) | `p07_while_var`, `p48_nested_loops_break`, `q13_if_expr_value`, `v04_stmt_if_mixed` | 4 / 4 | - | `all_passed` |
| **Litmus 4**：枚举类型与穷尽 when 匹配 | [06-blocks-control-flow.md](../docs/guide/06-blocks-control-flow.md) | `e01_enum_when_bool_return`, `e04_enum_when_int_return`, `p09_enum_payload`, `p49_when_enum_no_payload`, `q08_enum_string_payload` | 5 / 5 | - | `all_passed` |
| **Litmus 5**：类、值类与伴随对象 | [08-class-family-members.md](../docs/guide/08-class-family-members.md) | `p12_class_inout`, `p28_companion`, `p44_method_on_value`, `q12_companion_const` | 4 / 4 | - | `all_passed` |
| **Litmus 6**：泛型、接口与单态化 | [03-types-generics.md](../docs/guide/03-types-generics.md) | `p10_generic_fn`, `p11_interface_bound`, `q16_interface_static`, `t03_vmethod_generic` | 4 / 4 | - | `all_passed` |
| **Litmus 7**：线性所有权与移动语义 | [10-ownership-borrowing-drop.md](../docs/guide/10-ownership-borrowing-drop.md) | `p21_box_enum`, `p25_linked_iter`, `p32_deinit`, `q19_deep_return_cleanup` | 4 / 4 | - | `all_passed` |
| **Litmus 8**：借用检查与在位可变引用 | [10-ownership-borrowing-drop.md](../docs/guide/10-ownership-borrowing-drop.md) | `p12c_inout_param`, `p26_borrow_return`, `q09_inout_class_param`, `q20_replace_field` | 4 / 4 | - | `all_passed` |
| **Litmus 9**：空安全、流类型与非空断言 | [09-nullability-errors.md](../docs/guide/09-nullability-errors.md) | `p14_nullable`, `p14b_nullable_simple`, `q05_nullable_param`, `q06_nullable_return_bang`, `x02_string_nullable_return` | 5 / 5 | - | `all_passed` |
| **Litmus 10**：函数类型与闭包捕获 | [07-calls-lambdas-closures.md](../docs/guide/07-calls-lambdas-closures.md) | `p17_lambda`, `p17b_lambda_nocapture`, `p18_move_closure`, `p42_lambda_mutate`, `q01_lambda_local`, `q02_lambda_arg_inline` | 6 / 6 | - | `all_passed` |
| **Litmus 11**：顺序集合遍历与结构解构 | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `p19_mutablelist`, `p34_for_range`, `p38_list_of_strings`, `q15_borrow_param_string_list`, `w01_map_for_sum` | 5 / 5 | - | `all_passed` |
| **Litmus 12**：关联常量与标准库互操作 | [13-program-runtime-standard-library.md](../docs/guide/13-program-runtime-standard-library.md) | `p31_string_ops`, `q12_companion_const`, `s01_result_builtin` | 3 / 3 | - | `all_passed` |

### 1.11 Guide 15 版本启用边界（`v0.44` → `v0.45` → `v0.46` → `v0.47`）与 Probe 验收对账矩阵

| Guide 启用边界 | 核心启用语义与阶段合同 | 关联验收 Probe 数 | 能力通过 (`capability_passed`) | 剩余未实现与阻塞项 | 状态 |
|---|---|---:|---:|---|---|
| **v0.44 启用边界** | 封闭 if/when join、赋值返回 Unit、while 事实、IntRange/LongRange 与 for、八整数 checked 转换、插入序 Map 遍历 | 14 | 14 / 14 | - | `all_passed` |
| **v0.45 启用边界** | 单文件与 project 统一 compilation-unit 管线、显式 koven.algorithms.take 导入、enum subject when 两模式零差异 | 10 | 10 / 10 | - | `all_passed` |
| **v0.46 启用边界** | Abort 输出合同 (SPEC-0355)、Result 内建与无参 is Result.Ok (SPEC-0349)、顶层仅 const val (SPEC-0343)、匿名 companion { } | 12 | 11 / 12 | `p27_thread` (`N04`, `T1`) | `partial` |
| **v0.47 启用边界** | Guide 13 文本字节基础、可信标准 String Borrow 扩展、同步 IO 表面与 Result<String, String> 载荷 when 闭环 (SPEC-0368) | 7 | 7 / 7 | - | `all_passed` |

### 1.12 语料库源码规模、LF 尾换行卫生契约与章节源码分布汇总

| Guide v0.84 章节 | 领域主题 | Probe 数量 | Probe 源码规模 (`lines / bytes`) | 关联验收程序 | Program 源码规模 (`lines / bytes`) | 章节源码合计 |
|---|---|---:|---:|---|---:|---:|
| [01-lexical.md](../docs/guide/01-lexical.md) | 词法 | 6 | 23 行 / 623 B | - | 0 行 / 0 B | 23 行 / 623 B |
| [02-names-files-packages.md](../docs/guide/02-names-files-packages.md) | 名称、文件、Package 与 Import | 6 | 8 行 / 584 B | - | 0 行 / 0 B | 8 行 / 584 B |
| [03-types-generics.md](../docs/guide/03-types-generics.md) | 类型与泛型 | 14 | 48 行 / 2042 B | `varint_codec` | 90 行 / 2812 B | 138 行 / 4854 B |
| [04-expressions-operators.md](../docs/guide/04-expressions-operators.md) | 表达式与运算符 | 10 | 24 行 / 984 B | - | 0 行 / 0 B | 24 行 / 984 B |
| [05-declarations-callables.md](../docs/guide/05-declarations-callables.md) | 声明与 Callable | 6 | 23 行 / 705 B | - | 0 行 / 0 B | 23 行 / 705 B |
| [06-blocks-control-flow.md](../docs/guide/06-blocks-control-flow.md) | Block 与控制流 | 20 | 50 行 / 3080 B | - | 0 行 / 0 B | 50 行 / 3080 B |
| [07-calls-lambdas-closures.md](../docs/guide/07-calls-lambdas-closures.md) | 调用、Lambda 与 Closure | 13 | 73 行 / 2060 B | `query_pipeline` | 87 行 / 2625 B | 160 行 / 4685 B |
| [08-class-family-members.md](../docs/guide/08-class-family-members.md) | Class Family、成员与 Receiver | 20 | 81 行 / 3284 B | `raii_state_machine` | 90 行 / 2750 B | 171 行 / 6034 B |
| [09-nullability-errors.md](../docs/guide/09-nullability-errors.md) | 空安全与错误值 | 20 | 86 行 / 3354 B | `config_parse` | 116 行 / 3797 B | 202 行 / 7151 B |
| [10-ownership-borrowing-drop.md](../docs/guide/10-ownership-borrowing-drop.md) | 所有权、借用与析构 | 13 | 102 行 / 3123 B | `dag_refcount`, `enum_resource_custody`, `linked_stack` | 181 行 / 4885 B | 283 行 / 8008 B |
| [11-copyability-layout-construction.md](../docs/guide/11-copyability-layout-construction.md) | Copyable、布局、构造与结构移动 | 7 | 36 行 / 1162 B | `expr_eval` | 119 行 / 3942 B | 155 行 / 5104 B |
| [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | 集合、索引与解构 | 49 | 137 行 / 8199 B | `word_count` | 50 行 / 1421 B | 187 行 / 9620 B |
| [13-program-runtime-standard-library.md](../docs/guide/13-program-runtime-standard-library.md) | 程序入口、Runtime 与标准库 | 15 | 125 行 / 3403 B | `net_listener_lifecycle`, `text_log_summary`, `text_pipeline_v2`, `worker_pipeline` | 260 行 / 7518 B | 385 行 / 10921 B |
| **合计** | **13 个核心章节** | **199** | **816 行 / 32603 B** | **13 Programs** | **993 行 / 29750 B** | **1809 行 / 62353 B** |

### 1.13 V3 原生内存安全（ASan / LSan）资源生命周期与堆所有者 Probe 覆盖矩阵

| V3 资源安全分类 | 覆盖语义与生命周期特征 | `check_native_sanitizers.py` 关注面 | 关联 Probe 就绪率 | 待解封 Probe 与阻塞项 | 关联 V1 验收程序 | 状态 |
|---|---|---|---:|---|---|---|
| `deterministic_deinit_drop` | 确定性 `deinit` 析构与提前返回栈展开清理 | ASan `drop` (heap-use-after-free) / LSan 零泄漏 | 4 / 4 | - | `raii_state_machine`, `enum_resource_custody` | `all_runnable` |
| `heap_class_rc_and_box` | 堆分配 `class`、`Rc<T>` 共享引用计数、`Box<T>` 递归枚举与 `replace` | ASan `user` / `runtime` 与 LSan `leak` 对照 | 11 / 11 | - | `dag_refcount`, `expr_eval`, `linked_stack` | `all_runnable` |
| `string_and_text_owner` | 堆拥有 `String` 克隆、拼接、重赋值、枚举行李与可空返回 | ASan 堆缓冲区边界 / LSan 字符串所有权释放 | 10 / 10 | - | `config_parse`, `text_log_summary`, `text_pipeline_v2`, `net_listener_lifecycle` | `all_runnable` |
| `collection_list_and_map_provider` | `List` / `MutableList` / `Map` / `MutableMap` 扩容、覆盖、删除与遍历析构 | SPEC-0288 `map-fixture` 与 12 组 `provider-fixtures` (`singleton`/`overwrite`/`growth`) | 15 / 15 | - | `word_count` | `all_runnable` |
| `closure_env_and_thread_spawn` | 捕获闭包环境、`move` 闭包所有权转移与 `thread(move { ... })` | ASan 闭包环境生命周期 / 跨线程 `Send` 所有权传递 | 6 / 7 | `p27_thread` (`N04`, `T1`) | `query_pipeline`, `worker_pipeline` | `partial` |
| `checked_abort_and_overflow` | 受检整数溢出、`error(msg)` 与显式数值转换 `SIGABRT` 中止边界 | Guide 09 D12 `abort: <msg>` + 栈帧确定性退出 | 3 / 3 | - | `varint_codec` | `all_runnable` |

### 1.14 Guide 14 语法索引（36 项语法形式）与 Conformance 章节探针对账矩阵

| 语法索引领域 (`14-syntax-index.md`) | 语法条目数 | 唯一规则归属章节 | 覆盖语法形式说明 | 归属章节 Probe 通过率 | 状态 |
|---|---:|---|---|---:|---|
| **词法** | 8 | [01-lexical.md](../docs/guide/01-lexical.md) | 关键字、标识符、trivia/换行、字面量、标点与词法恢复 | 6 / 6 | `all_passed` |
| **文件与名称** | 3 | [02-names-files-packages.md](../docs/guide/02-names-files-packages.md) | 完整文件与声明分隔、`package`/`import` 文件头、跨文件限定名称 | 6 / 6 | `all_passed` |
| **类型** | 1 | [03-types-generics.md](../docs/guide/03-types-generics.md) | `type_ref`、泛型实参与函数类型语法 | 14 / 14 | `all_passed` |
| **表达式** | 3 | [04-expressions-operators.md](../docs/guide/04-expressions-operators.md) | primary/bound reference、postfix/调用/索引、运算符优先级与结合性 | 10 / 10 | `all_passed` |
| **声明** | 3 | [05-declarations-callables.md](../docs/guide/05-declarations-callables.md), [06-blocks-control-flow.md](../docs/guide/06-blocks-control-flow.md) | `val`/`var`/`const val`/`fun`、callable 参数 marker 与函数 body 三形态 | 26 / 26 | `all_passed` |
| **控制流** | 2 | [06-blocks-control-flow.md](../docs/guide/06-blocks-control-flow.md) | block/block element 与 `if`/`when`/`while`/`for`/`loop`/jump | 20 / 20 | `all_passed` |
| **调用与 Lambda** | 4 | [07-calls-lambdas-closures.md](../docs/guide/07-calls-lambdas-closures.md) | lambda literal、尾 lambda、隐式 `it` 与自动 Borrow/`&` 调用实参 | 13 / 13 | `all_passed` |
| **类型声明** | 3 | [08-class-family-members.md](../docs/guide/08-class-family-members.md) | class/value/interface/enum/object/companion、receiver marker 与 `by` 委托 | 20 / 20 | `all_passed` |
| **空安全与错误** | 2 | [09-nullability-errors.md](../docs/guide/09-nullability-errors.md) | `?:`/`!!`/nullable/`error()` 与 postfix `?`/`Result<T, E>` | 19 / 20 | `partial` |
| **所有权** | 1 | [10-ownership-borrowing-drop.md](../docs/guide/10-ownership-borrowing-drop.md) | Value/Borrow/Inout、loan 与调用期借用/ASAP 析构 | 13 / 13 | `all_passed` |
| **普通借用结果** | 1 | [10-ownership-borrowing-drop.md](../docs/guide/10-ownership-borrowing-drop.md) | `: borrow T from source` 与 `borrow val` 显式局部绑定 | 13 / 13 | `all_passed` |
| **构造** | 1 | [11-copyability-layout-construction.md](../docs/guide/11-copyability-layout-construction.md) | class/value/enum 名义值与 Intrinsic `Box` 构造 | 7 / 7 | `all_passed` |
| **集合与解构** | 2 | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | 顺序容器构造/索引/element place 与局部 `val` 解构语法 | 49 / 49 | `all_passed` |
| **程序入口** | 2 | [13-program-runtime-standard-library.md](../docs/guide/13-program-runtime-standard-library.md) | conventional `main` 与 project selector / process entry | 12 / 15 | `partial` |

### 1.15 单文件与 Project 双模式变换契约（`package app` + `app.main`）对账矩阵

- **Project 模式变换规则（`prepend_package_header`）**：自动向源码前置 `package app\n`（`12 B`，SHA-256 `75d99e22087438b6…`）写入 `src/app/main.ko`，配合固定 `project.toml`（SHA-256 `ccd5fae1240c8083…`）以 `kovenc run --project project.toml --entry app.main` 执行，要求单文件与工程模式结果记号及 `stdout` 字节 100% 一致：

| 双模式变换分组 (`cohort`) | 分组语义与文件头特征 | 条目数量 | 双模式能力通过 (`capability_passed`) | 关联条目 / 代表性样本 |
|---|---|---:|---:|---|
| `probes_default_prelude` | 无显式 `import` 探针（默认内建环境） | 185 | 183 / 185 | `p01_int_print`..`x03_if_call_borrow_arg`, `y02_take_no_import` (FE:L0080) |
| `probes_explicit_import` | 含显式 `import koven.algorithms.take` 探针 | 14 | 12 / 14 | `y01_import_take_for_sum`, `y03_method_take_for`, `y04_take_for_println`, `y05_take_borrow_val_call`, `y06_take_borrow_val_for`, `z06_text_lines_split`, `z07_io_path_join`, `z12_stderr_write`, `z13_math_basics`, `z31_text_search_trim`, `z32_build_string`, `z41_std_error_display`, `z42_net_listener_loopback`, `z44_net_borrowed_addr_before_close` |
| `acceptance_programs` | V1 多函数/多类型验收程序（`programs/<name>/main.ko`） | 13 | 12 / 13 | `config_parse`, `dag_refcount`, `enum_resource_custody`, `expr_eval`, `linked_stack`, `net_listener_lifecycle`, `query_pipeline`, `raii_state_machine`, `text_log_summary`, `text_pipeline_v2`, `varint_codec`, `word_count`, `worker_pipeline` |

## 2. 六个 V1 验收程序（Acceptance Programs）

| 程序 | 归属章节 | 当前状态 | 路线图阻塞项 | 期望输出文件 | 期望输出规模 | 允许的未实现记号 |
|---|---|---|---|---|---|---|
| `config_parse` | [09-nullability-errors.md](../docs/guide/09-nullability-errors.md) | `run_ok` |  | [programs/config_parse/expected.txt](programs/config_parse/expected.txt) | 10 行 / 190 B |  |
| `dag_refcount` | [10-ownership-borrowing-drop.md](../docs/guide/10-ownership-borrowing-drop.md) | `run_ok` |  | [programs/dag_refcount/expected.txt](programs/dag_refcount/expected.txt) | 12 行 / 199 B |  |
| `enum_resource_custody` | [10-ownership-borrowing-drop.md](../docs/guide/10-ownership-borrowing-drop.md) | `run_ok` |  | [programs/enum_resource_custody/expected.txt](programs/enum_resource_custody/expected.txt) | 12 行 / 90 B |  |
| `expr_eval` | [11-copyability-layout-construction.md](../docs/guide/11-copyability-layout-construction.md) | `run_ok` |  | [programs/expr_eval/expected.txt](programs/expr_eval/expected.txt) | 6 行 / 174 B |  |
| `linked_stack` | [10-ownership-borrowing-drop.md](../docs/guide/10-ownership-borrowing-drop.md) | `run_ok` |  | [programs/linked_stack/expected.txt](programs/linked_stack/expected.txt) | 8 行 / 242 B |  |
| `net_listener_lifecycle` | [13-program-runtime-standard-library.md](../docs/guide/13-program-runtime-standard-library.md) | `known_unimplemented` | `L6` | [programs/net_listener_lifecycle/expected.txt](programs/net_listener_lifecycle/expected.txt) | 2 行 / 13 B | `BE:UnsupportedNode` |
| `query_pipeline` | [07-calls-lambdas-closures.md](../docs/guide/07-calls-lambdas-closures.md) | `run_ok` |  | [programs/query_pipeline/expected.txt](programs/query_pipeline/expected.txt) | 8 行 / 149 B |  |
| `raii_state_machine` | [08-class-family-members.md](../docs/guide/08-class-family-members.md) | `run_ok` |  | [programs/raii_state_machine/expected.txt](programs/raii_state_machine/expected.txt) | 28 行 / 369 B |  |
| `text_log_summary` | [13-program-runtime-standard-library.md](../docs/guide/13-program-runtime-standard-library.md) | `run_ok` |  | [programs/text_log_summary/expected.txt](programs/text_log_summary/expected.txt) | 11 行 / 179 B |  |
| `text_pipeline_v2` | [13-program-runtime-standard-library.md](../docs/guide/13-program-runtime-standard-library.md) | `run_ok` |  | [programs/text_pipeline_v2/expected.txt](programs/text_pipeline_v2/expected.txt) | 1 行 / 15 B |  |
| `varint_codec` | [03-types-generics.md](../docs/guide/03-types-generics.md) | `run_ok` |  | [programs/varint_codec/expected.txt](programs/varint_codec/expected.txt) | 17 行 / 375 B |  |
| `word_count` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` |  | [programs/word_count/expected.txt](programs/word_count/expected.txt) | 16 行 / 187 B |  |
| `worker_pipeline` | [13-program-runtime-standard-library.md](../docs/guide/13-program-runtime-standard-library.md) | `run_ok` |  | [programs/worker_pipeline/expected.txt](programs/worker_pipeline/expected.txt) | 5 行 / 110 B |  |

### 2.1 六个 V1 验收程序按路线图阻塞项（`v1.json`）归类对账（1 Roadmap Blockers）

| 路线图条目 ID | 路线图条目标题 | 状态 | 阻塞 Program 数 | 阻塞的验收程序 (`programs`) | 同时阻塞的 Probe 数 |
|---|---|---|---:|---|---:|
| `L6` | 同步 IO：显式上限文件读写、目录路径、标准流Result合同；exitProcess与显式流owner另行定义 | `partial` | 1 | `net_listener_lifecycle` | 2 |

### 2.2 六个 V1 验收程序与前置核心能力 Probe 对账矩阵

| 验收程序 | 归属章节 | 前置 Probe 通过率 | 已通过前置 Probe (`run_ok` / `compile_fail` / `abort`) | 待解封前置 Probe (`known_unimplemented`) | 路线图阻塞项 |
|---|---|---:|---|---|---|
| `config_parse` | [09-nullability-errors.md](../docs/guide/09-nullability-errors.md) | 7 / 7 | `p02_interp`, `p16_result_q`, `p16b_result_string`, `p31_string_ops`, `q08_enum_string_payload`, `s01_result_builtin`, `w08_map_string_values` |  |  |
| `dag_refcount` | [10-ownership-borrowing-drop.md](../docs/guide/10-ownership-borrowing-drop.md) | 6 / 6 | `p02_interp`, `p21_box_enum`, `p22_rc`, `p32_deinit`, `q04_rc_simple`, `q08_enum_string_payload` |  |  |
| `enum_resource_custody` | [10-ownership-borrowing-drop.md](../docs/guide/10-ownership-borrowing-drop.md) | 5 / 5 | `z33_inout_lambda`, `z36_nested_member_assign`, `z38_generic_companion_factory`, `z39_move_enum_consume`, `z43_when_resource_custody` |  |  |
| `expr_eval` | [11-copyability-layout-construction.md](../docs/guide/11-copyability-layout-construction.md) | 9 / 9 | `p02_interp`, `p05_double`, `p06_char`, `p09_enum_payload`, `p16_result_q`, `p21_box_enum`, `p24_recursion`, `q08_enum_string_payload`, `s01_result_builtin` |  |  |
| `linked_stack` | [10-ownership-borrowing-drop.md](../docs/guide/10-ownership-borrowing-drop.md) | 8 / 8 | `p02_interp`, `p14_nullable`, `p21_box_enum`, `p25_linked_iter`, `p25b_linked_recursive`, `p40_nested_generic_class`, `q20_replace_field`, `v18_while_nullable_class` |  |  |
| `net_listener_lifecycle` | [13-program-runtime-standard-library.md](../docs/guide/13-program-runtime-standard-library.md) | 0 / 2 |  | `z42_net_listener_loopback`, `z44_net_borrowed_addr_before_close` | `L6` |
| `query_pipeline` | [07-calls-lambdas-closures.md](../docs/guide/07-calls-lambdas-closures.md) | 10 / 10 | `p02_interp`, `p05_double`, `p11_interface_bound`, `p18_move_closure`, `p26_borrow_return`, `p35_value_eq`, `p42_lambda_mutate`, `q03_fn_ref`, `z08_interface_delegation`, `z09_named_destructure` |  |  |
| `raii_state_machine` | [08-class-family-members.md](../docs/guide/08-class-family-members.md) | 8 / 8 | `p02_interp`, `p12_class_inout`, `p32_deinit`, `p40_nested_generic_class`, `p49_when_enum_no_payload`, `q08_enum_string_payload`, `q19_deep_return_cleanup`, `q20_replace_field` |  |  |
| `text_log_summary` | [13-program-runtime-standard-library.md](../docs/guide/13-program-runtime-standard-library.md) | 7 / 7 | `p02_interp`, `p16_result_q`, `p32_deinit`, `q19_deep_return_cleanup`, `s01_result_builtin`, `z06_text_lines_split`, `z10_main_result_ok` |  |  |
| `text_pipeline_v2` | [13-program-runtime-standard-library.md](../docs/guide/13-program-runtime-standard-library.md) | 4 / 4 | `z29_equatable_bound`, `z31_text_search_trim`, `z32_build_string`, `z41_std_error_display` |  |  |
| `varint_codec` | [03-types-generics.md](../docs/guide/03-types-generics.md) | 8 / 8 | `p02_interp`, `p03_long_uint`, `p16_result_q`, `p19_mutablelist`, `p40_nested_generic_class`, `s01_result_builtin`, `v11_convert_ok`, `v12_convert_abort` |  |  |
| `word_count` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | 8 / 8 | `p02_interp`, `p15_elvis`, `p19_mutablelist`, `p31_string_ops`, `q08_enum_string_payload`, `w01_map_for_sum`, `w02_map_for_order`, `w11_word_count` |  |  |
| `worker_pipeline` | [13-program-runtime-standard-library.md](../docs/guide/13-program-runtime-standard-library.md) | 4 / 5 | `p02_interp`, `p18_move_closure`, `p31_string_ops`, `z09_named_destructure` | `p27_thread` |  |

## 3. 4 个 `known_unimplemented` Probe 按路线图阻塞项（`v1.json`）归类对账

| 路线图条目 ID | 路线图条目标题 | 状态 | 关联 Probe 总数 | 阻塞的 Probe 列表 |
|---|---|---|---:|---|
| `L6` | 同步 IO：显式上限文件读写、目录路径、标准流Result合同；exitProcess与显式流owner另行定义 | `partial` | 2 | `z42_net_listener_loopback`, `z44_net_borrowed_addr_before_close` |
| `N03` | nullable 全路径：标量 T?、nullable 参数、Elvis、?.、!! | `partial` | 1 | `z37_nullable_scalar_field` |
| `N04` | 闭包：lambda 直接作实参、函数引用 ::f、move 闭包返回与存储 | `partial` | 1 | `p27_thread` |
| `T1` | 受限线程：thread(move { }) : Thread<T>、join()、channel（多生产者单消费者）；drop 时隐式 join；worker abort 即进程 abort；只转移所有权 | `done` | 1 | `p27_thread` |

### 3.1 路线图阻塞项解封收益分析（单阻塞独立解封 vs 联合阻塞与 P2 门槛贡献，4 Blockers）

| 路线图条目 | 阶段 | 状态 | 独立解封 Probe (`sole_probes`) | 联合阻塞 Probe (`co_probes`) | P2 A 组贡献数 | 关联 V1 验收程序 |
|---|---|---|---|---|---:|---|
| `L6` | `P4` | `partial` | 2 (`z42_net_listener_loopback`, `z44_net_borrowed_addr_before_close`) | 0 | 0 | `net_listener_lifecycle` |
| `N03` | `P2` | `partial` | 1 (`z37_nullable_scalar_field`) | 0 | 0 | - |
| `N04` | `P2` | `partial` | 0 | 1 (`p27_thread`) | 1 | - |
| `T1` | `P4` | `done` | 0 | 1 (`p27_thread`) | 1 | - |

### 3.2 路线图阶段（`P2` → `P3` → `P4`）递进解封与里程碑投射矩阵

| 阶段里程碑 | 阶段核心目标 | 本阶段清零阻塞项 | 本阶段新增解封 Probe | 累计能力通过 (`capability_passed`) | P2 A 组可运行 (`≥ 70 / 74`) | V1 验收程序就绪 |
|---|---|---|---|---:|---:|---:|
| **P2 完成** | Native 后端能力补齐（泛型、可空/Result `?`、闭包、浮点/字符与接口分派） | `N03`, `N04` | +1 (`z37_nullable_scalar_field`) | **196 / 199** | **72 / 74** | **12 / 13** |
| **P3 完成** | 语言糖、协议与标准库收口（闭包可变捕获、Equatable/Display 插值、位运算、多载荷 enum 与 Pair/to） | - | 0 | **196 / 199** | **72 / 74** | **12 / 13** |
| **P4 完成** | 并发与扩展（原生线程 thread 与 JoinHandle） | `L6`, `T1` | +3 (`p27_thread`, `z42_net_listener_loopback`, `z44_net_borrowed_addr_before_close`) | **199 / 199** | **73 / 74** | **13 / 13** |

### 3.3 路线图领域（`area`）与编译器阶段（`phases`）阻塞分布矩阵（9 Areas）

| 路线图领域 (`area`) | 领域职责说明 | 涉及编译阶段 (`phases`) | 关联阻塞项 | 阻塞 Probe 数 | 阻塞 Program 数 |
|---|---|---|---|---:|---:|
| `types` | 类型系统、标量字面量 (`Double`/`Char`)、位运算与 `Equatable`/`Comparable` 协议 (`L1`, `L3b`, `N05`) |  |  | 0 | 0 |
| `control` | 多载荷与递归 enum 构造及 `when` 解构分派 (`L7`, `N02`) |  |  | 0 | 0 |
| `closures` | 函数引用 `::fn` 与移动闭包调用 (`N04`) | `Phase 2`, `Phase 3`, `Phase 4` | `N04` | 1 | 0 |
| `classes` | 泛型 Interface 上界分派与匿名 `companion` 关联调用 (`N06`) |  |  | 0 | 0 |
| `errors` | 可空链式访问、Elvis `?:` 与 `Result` `?` 传播 (`N03`, `N08`) | `Phase 2`, `Phase 3`, `Phase 4` | `N03` | 1 | 0 |
| `ownership` | 嵌套泛型 class 字段借用、可变写入与所有权证明 (`N01`) |  |  | 0 | 0 |
| `collections` | 内建 `Pair` 构造与中缀 `to` 糖 (`S6`) |  |  | 0 | 0 |
| `text-io` | `Display` 协议与字符串插值求值 (`L2`) | `Phase 2`, `Phase 4`, `Phase 5` | `L6` | 2 | 1 |
| `stdlib` | 递归堆分配容器 `Box<T>` 与原生线程 `thread`/`JoinHandle` (`N07`, `T1`) | `Phase 2`, `Phase 3`, `Phase 4`, `Phase 5` | `T1` | 1 | 0 |

### 3.4 4 个 `known_unimplemented` Probe 晋升契约与目标输出（`target_stdout`）对账表

| Probe | Guide 章节 | P2 分组 | 基线记号 | 允许记号 (`allowed_markers`) | 路线图阻塞项 | 目标输出 (`target_stdout`) | 规模 |
|---|---|:---:|---|---|---|---|---:|
| `p27_thread` | [13-program-runtime-standard-library.md](../docs/guide/13-program-runtime-standard-library.md) | `A` | `FE:L0080` | `FE:L0080`, `BE:UnsupportedNode`, `BE:MissingFact` | `T1`, `N04` | `thread\n` | 1L / 7B |
| `z37_nullable_scalar_field` | [09-nullability-errors.md](../docs/guide/09-nullability-errors.md) | `-` | `POST_BASELINE` | `BE:UnsupportedNode` | `N03` | `null-field\n` | 1L / 11B |
| `z42_net_listener_loopback` | [13-program-runtime-standard-library.md](../docs/guide/13-program-runtime-standard-library.md) | `-` | `POST_BASELINE` | `BE:UnsupportedNode` | `L6` | `net-bound\n` | 1L / 10B |
| `z44_net_borrowed_addr_before_close` | [13-program-runtime-standard-library.md](../docs/guide/13-program-runtime-standard-library.md) | `-` | `POST_BASELINE` | `BE:UnsupportedNode` | `L6` | `net-custody\n` | 1L / 12B |

### 3.5 编译器阶段（`Phase 2` – `Phase 5`）负向契约与未实现阻塞全景矩阵

| 编译器阶段 | 阶段职责范围 | 已生效负向 Probe 数 | 覆盖负向契约 (`FE:Lxxxx` / `abort`) | 关联路线图阻塞项 | 阻塞 Probe 数 | 阻塞 Program 数 |
|---|---|---:|---|---|---:|---:|
| **Phase 1 词法与语法解析** | Lexer 词法扫描、Parser AST 构建与恢复契约 (`crates/lang-frontend/src/{lexer,parser}`) | 2 | `FE:L0008`, `FE:L0042` | - | 0 | 0 |
| **Phase 2 前端名称与类型** | 名称解析、类型检查、运算符/协议约束与最终类型准入 (`crates/lang-frontend/src/type_checking`) | 18 | `FE:L0084`, `FE:L0167`, `FE:L0112`, `FE:L0080`, `FE:L0085`, `FE:L0089`, `FE:L0117`, `FE:L0150`, `FE:L0171`, `FE:L0088`, `FE:L0162`, `FE:L0172`, `FE:L0131` | `L6`, `N03`, `N04`, `T1` | 4 | 1 |
| **Phase 3 所有权与析构** | 借用冲突、部分移动、生命周期证明与逆序 `deinit` 调度 (`crates/lang-frontend/src/ownership`) | 5 | `FE:L0133`, `FE:L0132`, `FE:L0164`, `FE:L0135`, `FE:L0138` | `N03`, `N04`, `T1` | 2 | 0 |
| **Phase 4 SSA / LLVM / Runtime** | SSA 构建、所有权校验、LLVM IR 生成、原生链接与 `abort` 合同 (`crates/lang-codegen`) | 4 | `abort:integer overflow in +`, `abort:boom`, `abort:value out of range for ULong`, `abort:value out of range for Int` | `L6`, `N03`, `N04`, `T1` | 4 | 1 |
| **Phase 5 标准库与并发** | 内建容器、文本/数值协议、`Box`/`Rc` 与原生线程运行时 (`crates/lang-std`) | 0 | - | `L6`, `T1` | 3 | 1 |

## 4. 154 个 Probe 逐项强 Oracle 与语义推导账本

| Probe | Guide 章节 | 类型 (`kind`) | 溯源 (`oracle_origin`) | 期望结果 / 诊断码 | 语义推导 / 规则说明 (`oracle_derivation` / `note`) |
|---|---|---|---|---|---|
| `e01_enum_when_bool_return` | [06-blocks-control-flow.md](../docs/guide/06-blocks-control-flow.md) | `run_ok` | `v046_spec_contract` | `e1\n` | isRed(Color.Red) matches branch Color.Red -> true; if-branch prints 'e1' |
| `e02_enum_when_stmt_println` | [06-blocks-control-flow.md](../docs/guide/06-blocks-control-flow.md) | `run_ok` | `v046_spec_contract` | `e2\n` | c = Color.Red matches statement when branch Color.Red -> println('e2') |
| `e03_enum_when_bool_val` | [06-blocks-control-flow.md](../docs/guide/06-blocks-control-flow.md) | `run_ok` | `v046_spec_contract` | `e5\n` | c = Color.Green yields b = false in when expression; if (!b) prints 'e5' |
| `e04_enum_when_int_return` | [06-blocks-control-flow.md](../docs/guide/06-blocks-control-flow.md) | `run_ok` | `single_println_literal` | `e6\n` | single literal println('e6') |
| `p01_int_print` | [05-declarations-callables.md](../docs/guide/05-declarations-callables.md) | `compile_fail` | `baseline_diagnostic_audited` | `FE:L0084` | println expects String parameter; passing Int (40 + 2) emits TYPE_MISMATCH L0084 |
| `p02_interp` | [01-lexical.md](../docs/guide/01-lexical.md) | `run_ok` | `v046_spec_contract` | `hello k\n` | interpolation borrows the String n = 'k' and creates a new String; println emits 'hello k' followed by a newline |
| `p03_long_uint` | [01-lexical.md](../docs/guide/01-lexical.md) | `run_ok` | `single_println_literal` | `widths\n` | single literal println('widths') |
| `p03b_byte_literal_cmp` | [03-types-generics.md](../docs/guide/03-types-generics.md) | `run_ok` | `v046_spec_contract` | `byte-literal\n` | Guide 03 v0.61 (SPEC-0885): the unsuffixed literal 3 adopts the Byte operand type, so `c == 3` is true and prints 'byte-literal' |
| `p04_overflow` | [04-expressions-operators.md](../docs/guide/04-expressions-operators.md) | `runtime_abort` | `v046_spec_contract` | `abort:integer overflow in +` | Int.MAX_VALUE (2147483647) + 1 triggers checked signed addition overflow abort per Guide 04/09 |
| `p05_double` | [01-lexical.md](../docs/guide/01-lexical.md) | `run_ok` | `v046_spec_contract` | `double\n` | Double multiplication 1.5 * 2.0 == 3.0 holds and prints 'double' |
| `p06_char` | [01-lexical.md](../docs/guide/01-lexical.md) | `run_ok` | `v046_spec_contract` | `char\n` | Char comparison 'a' < 'b' holds in Unicode scalar order and prints 'char' |
| `p07_while_var` | [06-blocks-control-flow.md](../docs/guide/06-blocks-control-flow.md) | `run_ok` | `source_trace_audited` | `while\n` | while loop sums i=0..9 into s=45; s == 45 holds and prints 'while' |
| `p08_when_int` | [06-blocks-control-flow.md](../docs/guide/06-blocks-control-flow.md) | `run_ok` | `v046_spec_contract` | `two\n` | name(2) matches the subject equality branch 2 -> 'two' and prints 'two' |
| `p09_enum_payload` | [06-blocks-control-flow.md](../docs/guide/06-blocks-control-flow.md) | `run_ok` | `single_println_literal` | `enum\n` | single literal println('enum') |
| `p10_generic_fn` | [03-types-generics.md](../docs/guide/03-types-generics.md) | `run_ok` | `source_trace_audited` | `generic\nint\n` | identity('generic') prints 'generic'; identity(3) == 3 holds and prints 'int' |
| `p11_interface_bound` | [03-types-generics.md](../docs/guide/03-types-generics.md) | `run_ok` | `v046_spec_contract` | `dog\n` | generic greet<T : Named>(Dog()) dispatches Dog.name() and prints 'dog' |
| `p12_class_inout` | [08-class-family-members.md](../docs/guide/08-class-family-members.md) | `run_ok` | `single_println_literal` | `counter\n` | single literal println('counter') |
| `p12b_class_field_assign` | [08-class-family-members.md](../docs/guide/08-class-family-members.md) | `run_ok` | `v046_spec_contract` | `field-assign\n` | single literal println('field-assign') |
| `p12c_inout_param` | [10-ownership-borrowing-drop.md](../docs/guide/10-ownership-borrowing-drop.md) | `run_ok` | `v046_spec_contract` | `inout-param\n` | single literal println('inout-param') |
| `p13_value_class_copy` | [11-copyability-layout-construction.md](../docs/guide/11-copyability-layout-construction.md) | `run_ok` | `single_println_literal` | `value\n` | single literal println('value') |
| `p14_nullable` | [09-nullability-errors.md](../docs/guide/09-nullability-errors.md) | `run_ok` | `v046_spec_contract` | `smart\nbangbang\n` | pick(true) returns non-null Node(5); smart cast prints 'smart' and pick(true)!!.v == 5 prints 'bangbang' |
| `p14b_nullable_simple` | [09-nullability-errors.md](../docs/guide/09-nullability-errors.md) | `run_ok` | `v046_spec_contract` | `smart\n` | a: Node? = Node(5) is non-null with a.v == 5; smart cast branch prints 'smart' |
| `p14c_nullable_int` | [09-nullability-errors.md](../docs/guide/09-nullability-errors.md) | `run_ok` | `v046_spec_contract` | `nint\n` | a: Int? = 5 is non-null and equals 5; smart cast branch prints 'nint' |
| `p15_elvis` | [09-nullability-errors.md](../docs/guide/09-nullability-errors.md) | `run_ok` | `v046_spec_contract` | `elvis\n` | f(null) evaluates null ?: 7 -> 7; 7 == 7 holds and prints 'elvis' |
| `p16_result_q` | [09-nullability-errors.md](../docs/guide/09-nullability-errors.md) | `run_ok` | `v046_spec_contract` | `question\n` | twice(3) extracts the Ok value with ?, doubles it, and prints 'question' |
| `p16b_result_string` | [09-nullability-errors.md](../docs/guide/09-nullability-errors.md) | `run_ok` | `v046_spec_contract` | `good\n` | parse(1) selects Result.Ok('good'); exhaustive when selects Ok and prints success once, followed by newline |
| `p17_lambda` | [07-calls-lambdas-closures.md](../docs/guide/07-calls-lambdas-closures.md) | `run_ok` | `v046_spec_contract` | `lambda\n` | capturing closure { n -> n * k } with k = 3 applied to 7 yields 21 and prints 'lambda' |
| `p17b_lambda_nocapture` | [07-calls-lambdas-closures.md](../docs/guide/07-calls-lambdas-closures.md) | `run_ok` | `v046_spec_contract` | `lambda0\n` | non-capturing lambda { n -> n * 3 } applied to 7 yields 21 and prints 'lambda0' |
| `p18_move_closure` | [07-calls-lambdas-closures.md](../docs/guide/07-calls-lambdas-closures.md) | `run_ok` | `v046_spec_contract` | `move\n` | move closure captures owned String 'x', compares s == 'x' -> true, and prints 'move' |
| `p19_mutablelist` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `list\n` | xs=[10,2,3] sums to 15 with size 3; condition holds and prints 'list' |
| `p20_map` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `single_println_literal` | `map\n` | single literal println('map') |
| `p21_box_enum` | [11-copyability-layout-construction.md](../docs/guide/11-copyability-layout-construction.md) | `run_ok` | `v046_spec_contract` | `box\n` | recursive Expr.Add(Box(Num(1)), Box(Num(2))) evaluates to 3 and prints 'box' |
| `p22_rc` | [13-program-runtime-standard-library.md](../docs/guide/13-program-runtime-standard-library.md) | `run_ok` | `v046_spec_contract` | `rc\n` | Rc(Data(4)).share().value.n == 4 holds and prints 'rc' |
| `p23_global_var` | [05-declarations-callables.md](../docs/guide/05-declarations-callables.md) | `compile_fail` | `v046_spec_contract` | `FE:L0167` | top-level runtime var counter violates Guide 05 D4 (SPEC-0343); rejected with UNSUPPORTED_TOP_LEVEL_RUNTIME_VALUE L0167 |
| `p24_recursion` | [05-declarations-callables.md](../docs/guide/05-declarations-callables.md) | `run_ok` | `single_println_literal` | `fib\n` | single literal println('fib') |
| `p25_linked_iter` | [10-ownership-borrowing-drop.md](../docs/guide/10-ownership-borrowing-drop.md) | `compile_fail` | `baseline_diagnostic_audited` | `FE:L0133`, `FE:L0132` | cur = cur.next moves non-Copyable Node? field out of borrowed/owned chain, emitting MOVE_FROM_BORROWED_BINDING L0133 and PARTIAL_MOVE L0132 |
| `p25b_linked_recursive` | [10-ownership-borrowing-drop.md](../docs/guide/10-ownership-borrowing-drop.md) | `run_ok` | `v046_spec_contract` | `rec-list\n` | recursive sum(Node(1, Node(2, null))) returns 3 and prints 'rec-list' |
| `p26_borrow_return` | [10-ownership-borrowing-drop.md](../docs/guide/10-ownership-borrowing-drop.md) | `run_ok` | `source_trace_audited` | `borrowed\n` | nameOf borrows Holder('borrowed').name; println(n) prints 'borrowed' |
| `p27_thread` | [13-program-runtime-standard-library.md](../docs/guide/13-program-runtime-standard-library.md) | `known_unimplemented` | `baseline_unimplemented_audited` | `FE:L0080`, `BE:UnsupportedNode`, `BE:MissingFact` → target `thread\n` | thread(move { println('thread') }).join() runs worker closure and prints 'thread' (blocked by T1/N04) |
| `p28_companion` | [08-class-family-members.md](../docs/guide/08-class-family-members.md) | `run_ok` | `v046_spec_contract` | `companion\n` | P.origin() constructs a Point through its anonymous companion, then the program prints 'companion' |
| `p29_default_super` | [08-class-family-members.md](../docs/guide/08-class-family-members.md) | `run_ok` | `source_trace_audited` | `ab\n` | C.hi() concatenates super<A>.hi() ('a') + super<B>.hi() ('b') = 'ab' |
| `p30_runtime_array` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `single_println_literal` | `array\n` | single literal println('array') |
| `p31_string_ops` | [13-program-runtime-standard-library.md](../docs/guide/13-program-runtime-standard-library.md) | `run_ok` | `source_trace_audited` | `abc\n` | 'ab'.clone() + 'c' equals 'abc'; branch prints 'abc' |
| `p32_deinit` | [08-class-family-members.md](../docs/guide/08-class-family-members.md) | `run_ok` | `source_trace_audited` | `body\nb\na\n` | main prints 'body' first, then drops locals in reverse lexical order: b ('b') then a ('a') |
| `p33_range_in` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `single_println_literal` | `in-range\n` | single literal println('in-range') |
| `p34_for_range` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `for-range\n` | 0..<5 sums 0+1+2+3+4 = 10; s == 10 holds and prints 'for-range' |
| `p35_value_eq` | [03-types-generics.md](../docs/guide/03-types-generics.md) | `run_ok` | `v046_spec_contract` | `veq\n` | structural equality Point(1, 2) == Point(1, 2) holds and prints 'veq' |
| `p36_conversion` | [03-types-generics.md](../docs/guide/03-types-generics.md) | `run_ok` | `single_println_literal` | `conv\n` | single literal println('conv') |
| `p37_is_generic_case` | [03-types-generics.md](../docs/guide/03-types-generics.md) | `run_ok` | `v046_spec_contract` | `case-noargs\n` | Result.Ok(1) matches parameterless is Result.Ok with v = 1 (SPEC-0349); prints 'case-noargs' |
| `p38_list_of_strings` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `x\ny\n` | iterating mutableListOf('x', 'y') prints 'x' then 'y' in insertion order |
| `p39_removeAt` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `single_println_literal` | `removeAt\n` | single literal println('removeAt') |
| `p40_nested_generic_class` | [03-types-generics.md](../docs/guide/03-types-generics.md) | `run_ok` | `v046_spec_contract` | `stack\n` | Stack<Int>.push(1) mutates generic field items; size == 1 prints 'stack' |
| `p41_when_string` | [06-blocks-control-flow.md](../docs/guide/06-blocks-control-flow.md) | `run_ok` | `v046_spec_contract` | `when-str\n` | single literal println('when-str') |
| `p42_lambda_mutate` | [07-calls-lambdas-closures.md](../docs/guide/07-calls-lambdas-closures.md) | `run_ok` | `v046_spec_contract` | `mut-capture\n` | Guide 07 permits a synchronous non-escaping closure to update a captured local var; the completed native call prints 'mut-capture' |
| `p43_if_join_any` | [06-blocks-control-flow.md](../docs/guide/06-blocks-control-flow.md) | `compile_fail` | `baseline_diagnostic_audited` | `FE:L0112` | when expression mixing Int (1) and String ('s') branches is rejected with WHEN_BRANCH_TYPE L0112 (D3) |
| `p44_method_on_value` | [08-class-family-members.md](../docs/guide/08-class-family-members.md) | `run_ok` | `single_println_literal` | `vmethod\n` | single literal println('vmethod') |
| `p44b_method_on_class` | [08-class-family-members.md](../docs/guide/08-class-family-members.md) | `run_ok` | `single_println_literal` | `cmethod\n` | single literal println('cmethod') |
| `p45_abort_message` | [09-nullability-errors.md](../docs/guide/09-nullability-errors.md) | `runtime_abort` | `v046_spec_contract` | `abort:boom` | error('boom') aborts with SIGABRT and stderr header 'abort: boom' per Guide 09 D12 |
| `p46_string_field_class` | [08-class-family-members.md](../docs/guide/08-class-family-members.md) | `run_ok` | `source_trace_audited` | `ann\n` | Person('ann', 3).name is 'ann'; describe(p) prints 'ann' |
| `p47_list_index_string` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `b\n` | listOf('a', 'b')[1] evaluates to 'b' and prints 'b' |
| `p48_nested_loops_break` | [06-blocks-control-flow.md](../docs/guide/06-blocks-control-flow.md) | `run_ok` | `source_trace_audited` | `nested\n` | outer loop runs 5 times, inner loop breaks at j==3 after 3 increments -> hits == 15; prints 'nested' |
| `p49_when_enum_no_payload` | [06-blocks-control-flow.md](../docs/guide/06-blocks-control-flow.md) | `run_ok` | `v046_spec_contract` | `green\n` | name(Color.Green) selects Color.Green -> 'green' and prints 'green' |
| `p50_enum_method` | [08-class-family-members.md](../docs/guide/08-class-family-members.md) | `run_ok` | `v046_spec_contract` | `enum-method\n` | single literal println('enum-method') |
| `q01_lambda_local` | [07-calls-lambdas-closures.md](../docs/guide/07-calls-lambdas-closures.md) | `run_ok` | `single_println_literal` | `lambda-local\n` | single literal println('lambda-local') |
| `q02_lambda_arg_inline` | [07-calls-lambdas-closures.md](../docs/guide/07-calls-lambdas-closures.md) | `run_ok` | `v046_spec_contract` | `lambda-arg\n` | twice({ n -> n + 1 }) applies +1 twice to 1 -> 3 and prints 'lambda-arg' |
| `q03_fn_ref` | [07-calls-lambdas-closures.md](../docs/guide/07-calls-lambdas-closures.md) | `run_ok` | `v046_spec_contract` | `fnref\n` | explicit reference ::inc produces a function value; calling that value with 1 yields 2 and prints 'fnref' |
| `q04_rc_simple` | [13-program-runtime-standard-library.md](../docs/guide/13-program-runtime-standard-library.md) | `run_ok` | `single_println_literal` | `rc\n` | single literal println('rc') |
| `q05_nullable_param` | [09-nullability-errors.md](../docs/guide/09-nullability-errors.md) | `run_ok` | `v046_spec_contract` | `non-null\nnull\n` | show(Node(1)) takes non-null branch ('non-null'); show(null) takes else branch ('null') |
| `q06_nullable_return_bang` | [09-nullability-errors.md](../docs/guide/09-nullability-errors.md) | `run_ok` | `single_println_literal` | `bang\n` | single literal println('bang') |
| `q07_result_when_int` | [09-nullability-errors.md](../docs/guide/09-nullability-errors.md) | `run_ok` | `single_println_literal` | `res-int\n` | single literal println('res-int') |
| `q08_enum_string_payload` | [06-blocks-control-flow.md](../docs/guide/06-blocks-control-flow.md) | `run_ok` | `v046_spec_contract` | `hi\nquit\n` | show(Msg.Text('hi')) prints payload 'hi'; show(Msg.Quit) prints 'quit' |
| `q09_inout_class_param` | [10-ownership-borrowing-drop.md](../docs/guide/10-ownership-borrowing-drop.md) | `run_ok` | `v046_spec_contract` | `inout-class\n` | single literal println('inout-class') |
| `q10_var_reassign_string` | [04-expressions-operators.md](../docs/guide/04-expressions-operators.md) | `run_ok` | `source_trace_audited` | `abc\n` | s starts as 'a', appends 'b' then 'c' -> 'abc' |
| `q11_while_list_index` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `index-loop\n` | while loop sums listOf(1,2,3) by index -> s == 6; prints 'index-loop' |
| `q12_companion_const` | [05-declarations-callables.md](../docs/guide/05-declarations-callables.md) | `run_ok` | `v046_spec_contract` | `cconst\n` | Cfg.N reads associated const val 3 from anonymous companion { }; Cfg.N == 3 prints 'cconst' |
| `q13_if_expr_value` | [06-blocks-control-flow.md](../docs/guide/06-blocks-control-flow.md) | `run_ok` | `source_trace_audited` | `big\n` | x = 3 satisfies x > 2, so if-expression evaluates to 'big' |
| `q14_when_subjectless` | [06-blocks-control-flow.md](../docs/guide/06-blocks-control-flow.md) | `run_ok` | `source_trace_audited` | `mid\n` | x = 5 fails x < 3 and matches second guard x < 7 -> 'mid' |
| `q15_borrow_param_string_list` | [10-ownership-borrowing-drop.md](../docs/guide/10-ownership-borrowing-drop.md) | `run_ok` | `source_trace_audited` | `borrow-list\n` | total(listOf('a', 'b')) counts 2 elements; 2 == 2 prints 'borrow-list' |
| `q16_interface_static` | [08-class-family-members.md](../docs/guide/08-class-family-members.md) | `run_ok` | `source_trace_audited` | `dog\n` | Dog.name() returns 'dog' via static interface implementation dispatch |
| `q17_generic_class` | [10-ownership-borrowing-drop.md](../docs/guide/10-ownership-borrowing-drop.md) | `compile_fail` | `baseline_diagnostic_audited` | `FE:L0164` | borrow T from this on generic class Holder<T> hits UNSUPPORTED_BORROW_FLOW L0164 (roadmap N09) |
| `q18_value_class_generic` | [11-copyability-layout-construction.md](../docs/guide/11-copyability-layout-construction.md) | `run_ok` | `single_println_literal` | `vgen\n` | single literal println('vgen') |
| `q19_deep_return_cleanup` | [08-class-family-members.md](../docs/guide/08-class-family-members.md) | `run_ok` | `source_trace_audited` | `b\na\na\n` | f(true) drops inner b ('b') then outer a ('a') on early return; f(false) drops a ('a') -> 'b\na\na\n' |
| `q20_replace_field` | [10-ownership-borrowing-drop.md](../docs/guide/10-ownership-borrowing-drop.md) | `run_ok` | `source_trace_audited` | `old\nnew\n` | replace(&b.s, 'new') returns previous field value 'old' and updates b.s to 'new' |
| `r01_bogus_member` | [02-names-files-packages.md](../docs/guide/02-names-files-packages.md) | `compile_fail` | `baseline_diagnostic_audited` | `FE:L0080` | calling nonexistent method Int.fooBar() emits UNRESOLVED_NAME L0080 |
| `r02_bogus_member_str` | [02-names-files-packages.md](../docs/guide/02-names-files-packages.md) | `compile_fail` | `baseline_diagnostic_audited` | `FE:L0080` | accessing nonexistent property String.length emits UNRESOLVED_NAME L0080 |
| `s01_result_builtin` | [02-names-files-packages.md](../docs/guide/02-names-files-packages.md) | `run_ok` | `v046_spec_contract` | `result-builtin\n` | builtin Result.Ok(1) is resolved without import (SPEC-0349); main prints 'result-builtin' |
| `s02_pair_builtin` | [02-names-files-packages.md](../docs/guide/02-names-files-packages.md) | `run_ok` | `v046_spec_contract` | `pair\n` | builtin Pair(1, 2).first == 1 holds and prints 'pair' |
| `s03_to_pair` | [04-expressions-operators.md](../docs/guide/04-expressions-operators.md) | `run_ok` | `v046_spec_contract` | `to\n` | infix 1 to 2 constructs the standard Pair(1, 2); p.first == 1 prints 'to' |
| `s04_question_on_nullable` | [09-nullability-errors.md](../docs/guide/09-nullability-errors.md) | `compile_fail` | `baseline_diagnostic_audited` | `FE:L0085` | postfix ? applied to nullable Int? (instead of Result) emits INVALID_OPERAND_TYPES L0085 |
| `t01_vmethod_bare_field` | [08-class-family-members.md](../docs/guide/08-class-family-members.md) | `run_ok` | `single_println_literal` | `vmethod-bare\n` | single literal println('vmethod-bare') |
| `t02_vmethod_bool` | [08-class-family-members.md](../docs/guide/08-class-family-members.md) | `run_ok` | `single_println_literal` | `vmethod-bool\n` | single literal println('vmethod-bool') |
| `t03_vmethod_generic` | [03-types-generics.md](../docs/guide/03-types-generics.md) | `run_ok` | `v046_spec_contract` | `vmethod-generic\n` | generic value class W<Int>(4).get() returns 4 and prints 'vmethod-generic' |
| `t04_vmethod_compute_param` | [08-class-family-members.md](../docs/guide/08-class-family-members.md) | `run_ok` | `single_println_literal` | `vmethod-param\n` | single literal println('vmethod-param') |
| `t05_map_loop_continue` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `map-continue\n` | for-loop skips 'b' via continue and counts 'a' twice -> m.get('a') == 2 prints 'map-continue' |
| `t06_list_loop_return` | [06-blocks-control-flow.md](../docs/guide/06-blocks-control-flow.md) | `run_ok` | `source_trace_audited` | `loop-return\n` | find(listOf(1,2,3), 2) returns true on second element; prints 'loop-return' |
| `t07_short_circuit_plain` | [04-expressions-operators.md](../docs/guide/04-expressions-operators.md) | `run_ok` | `single_println_literal` | `short-circuit\n` | single literal println('short-circuit') |
| `t08_vmethod_string` | [08-class-family-members.md](../docs/guide/08-class-family-members.md) | `run_ok` | `source_trace_audited` | `pos\n` | Tag(1).label() checks 1 > 0 and returns 'pos' |
| `t09_vmethod_calls_method` | [08-class-family-members.md](../docs/guide/08-class-family-members.md) | `run_ok` | `single_println_literal` | `vmethod-chain\n` | single literal println('vmethod-chain') |
| `t10_map_nested_if_break` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `map-nested-break\n` | loop inserts 'a' and 'b' (m.size == 2), then breaks at 'c'; prints 'map-nested-break' |
| `u01_enum_case_borrow_arg` | [10-ownership-borrowing-drop.md](../docs/guide/10-ownership-borrowing-drop.md) | `run_ok` | `v046_spec_contract` | `enum-arg\n` | isRed(Color.Red) borrows enum case argument and matches Color.Red -> true; prints 'enum-arg' |
| `u02_list_add_loop_string` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `x\ny\n` | clones 'x' and 'y' into MutableList<String> and prints each element in order |
| `u03_list_of_class_add` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `single_println_literal` | `class-list\n` | single literal println('class-list') |
| `u04_enum_payload_arg_unit` | [06-blocks-control-flow.md](../docs/guide/06-blocks-control-flow.md) | `run_ok` | `single_println_literal` | `enum-payload-arg\n` | single literal println('enum-payload-arg') |
| `v01_assign_unit_value` | [04-expressions-operators.md](../docs/guide/04-expressions-operators.md) | `run_ok` | `single_println_literal` | `assign-unit\n` | single literal println('assign-unit') |
| `v02_assign_chain` | [04-expressions-operators.md](../docs/guide/04-expressions-operators.md) | `compile_fail` | `baseline_diagnostic_audited` | `FE:L0084` | assignment b = 3 yields Unit, so chaining a = (b = 3) for Int var a emits TYPE_MISMATCH L0084 (SPEC-0325) |
| `v03_join_nullable` | [09-nullability-errors.md](../docs/guide/09-nullability-errors.md) | `run_ok` | `v046_spec_contract` | `join-nullable\n` | pick(true) returns Int? = 7; smart cast x != null && x == 7 prints 'join-nullable' |
| `v04_stmt_if_mixed` | [06-blocks-control-flow.md](../docs/guide/06-blocks-control-flow.md) | `compile_fail` | `baseline_diagnostic_audited` | `FE:L0089` | if/else with incompatible Int and String branch types emits NO_COMMON_BRANCH_TYPE L0089 (SPEC-0326) |
| `v05_range_in` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `single_println_literal` | `range-in\n` | single literal println('range-in') |
| `v06_for_range_sum` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `for-range\n` | 0..<5 sums to 10 and 1..3 sums to 6 -> s == 16 prints 'for-range' |
| `v07_range_max` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `range-max\n` | inclusive range 2147483646..2147483647 iterates exactly 2 times without overflow; prints 'range-max' |
| `v08_long_range` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `long-range\n` | 1L..4L sums 1+2+3+4 = 10L; prints 'long-range' |
| `v09_reverse_empty` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `reverse-empty\n` | ascending range 5..1 is empty (0 iterations, n == 0); prints 'reverse-empty' |
| `v10_range_value` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `single_println_literal` | `range-value\n` | single literal println('range-value') |
| `v11_convert_ok` | [03-types-generics.md](../docs/guide/03-types-generics.md) | `run_ok` | `single_println_literal` | `convert\n` | single literal println('convert') |
| `v12_convert_abort` | [03-types-generics.md](../docs/guide/03-types-generics.md) | `runtime_abort` | `v046_spec_contract` | `abort:value out of range for ULong` | (-1).toULong() fails range check and aborts with 'abort: value out of range for ULong' (SPEC-0327/0355) |
| `v13_while_nullable_int` | [09-nullability-errors.md](../docs/guide/09-nullability-errors.md) | `run_ok` | `v046_spec_contract` | `while-nullable\n` | while (x != null) adds 5 to total and sets x = null; total == 5 prints 'while-nullable' |
| `v14_map_consume` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `single_println_literal` | `consume\n` | single literal println('consume') |
| `v15_map_for` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `b\na\n` | MutableMap preserves insertion order ('b' then 'a'); loop prints 'b' then 'a' |
| `v16_when_in_range` | [06-blocks-control-flow.md](../docs/guide/06-blocks-control-flow.md) | `run_ok` | `v046_spec_contract` | `small\n` | bucket(3) satisfies the `in 0..9` arm -> 'small' and prints 'small' |
| `v17_convert_in_loop` | [03-types-generics.md](../docs/guide/03-types-generics.md) | `run_ok` | `source_trace_audited` | `conv-loop\n` | 0..<3 converts 0,1,2 via toLong() and sums to 3L; prints 'conv-loop' |
| `v18_while_nullable_class` | [09-nullability-errors.md](../docs/guide/09-nullability-errors.md) | `run_ok` | `source_trace_audited` | `while-class\n` | while (n != null) reads n.v (4) and sets n = null; t == 4 prints 'while-class' |
| `v19_stmt_when_mixed` | [06-blocks-control-flow.md](../docs/guide/06-blocks-control-flow.md) | `run_ok` | `v046_spec_contract` | `stmt-when-mixed\n` | single literal println('stmt-when-mixed') |
| `v20_range_in_list` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `range-in-list\n` | 3 is neither in 1..2 nor in 5..6 (n == 0, size == 2); prints 'range-in-list' |
| `v21_for_range_return` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `range-return\n` | firstEven(5) returns 2 on i == 2 inside 1..5; prints 'range-return' |
| `v22_range_with_map` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `range-map\n` | populates m[i] = i*i for i in 0..<4; m.get(3) == 9 prints 'range-map' |
| `v23_nested_range_break` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `nested-range\n` | outer 0..<3 runs 3 times, inner breaks at j == 1 after 1 increment -> n == 3 prints 'nested-range' |
| `w01_map_for_sum` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `map-sum\n` | map entries ('b'->2, 'a'->1) sum to 3; prints 'map-sum' |
| `w02_map_for_order` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `map-order\n` | map iterates in insertion order ('b', 'a', 'c'); ok remains true and prints 'map-order' |
| `w03_map_overwrite_remove` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `map-reorder\n` | overwriting 'b'->5, removing 'a', and re-inserting 'a'->7 yields order ('b'->5, 'a'->7); prints 'map-reorder' |
| `w04_map_for_break` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `map-break\n` | iterating keys 0..4 breaks at k == 2 after counting 0 and 1 (seen == 2); prints 'map-break' |
| `w05_map_for_return` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `map-return\n` | find(m, 'b') returns value 2 from map loop; prints 'map-return' |
| `w06_map_mutate_in_loop` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `compile_fail` | `baseline_diagnostic_audited` | `FE:L0135` | calling m.put() while m is borrowed by for-loop iteration emits LOAN_CONFLICT L0135 |
| `w07_map_nested` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `map-nested\n` | nested iteration over {1:1, 2:2} computes (1+2)*(1+2) = 9; prints 'map-nested' |
| `w08_map_string_values` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `two\none\n` | map entries (2->'two', 1->'one') print values 'two' then 'one' in insertion order |
| `w09_map_temp_source` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `map-temp\n` | iterating temporary make() map sums 3 + 4 = 7; prints 'map-temp' |
| `w10_map_for_continue_count` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `map-continue2\n` | map loop skips 'b'->2 via continue and sums 'a'->1 + 'c'->3 = 4; prints 'map-continue2' |
| `w11_word_count` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `word-count\n` | word frequency over ['x','y','x','z','x'] yields x=3, y=1, z=1; prints 'word-count' |
| `w12` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `b\nafter\n` | map loop prints key 'b', then post-loop s == 1 prints 'after' |
| `w13` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `seen\nend\n` | map loop with v == 2 prints 'seen', followed by post-loop 'end' |
| `w14` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `end\n` | map loop sets s = 1 without printing; post-loop prints 'end' |
| `w15` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `seen\nend\n` | map loop with v == 2 prints 'seen', followed by post-loop 'end' |
| `w16` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `borrow-param-sum\n` | count(m) borrows Map parameter and sums 2 + 3 = 5; prints 'borrow-param-sum' |
| `w17` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `b\nend\n` | map loop prints key 'b', then if (t == 1) prints 'end' |
| `w18` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `end\n` | map loop accumulates s = 2, then if (s == 2) prints 'end' |
| `w19` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `b\nend\n` | map loop prints key 'b', followed by post-loop 'end' |
| `x01_nullable_class_retest` | [09-nullability-errors.md](../docs/guide/09-nullability-errors.md) | `run_ok` | `single_println_literal` | `retest\n` | single literal println('retest') |
| `x02_string_nullable_return` | [09-nullability-errors.md](../docs/guide/09-nullability-errors.md) | `run_ok` | `v046_spec_contract` | `hit\n` | find(true) returns non-null String? 'hit'; smart cast s != null prints 'hit' |
| `x03_if_call_borrow_arg` | [07-calls-lambdas-closures.md](../docs/guide/07-calls-lambdas-closures.md) | `run_ok` | `source_trace_audited` | `obs\ndone\n` | if (true) calls observe('obs') printing 'obs', then prints 'done' |
| `y01_import_take_for_sum` | [02-names-files-packages.md](../docs/guide/02-names-files-packages.md) | `run_ok` | `v046_spec_contract` | `take\n` | take(listOf(1,2,3), 2) yields 1 and 2 (sum 3); prints 'take' |
| `y02_take_no_import` | [02-names-files-packages.md](../docs/guide/02-names-files-packages.md) | `compile_fail` | `baseline_diagnostic_audited` | `FE:L0080` | calling take() without import koven.algorithms.take emits UNRESOLVED_NAME L0080 (Guide v0.45) |
| `y03_method_take_for` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `v046_spec_contract` | `take-method\n` | xs.take(2) on listOf(1,2,3) sums 1 + 2 = 3; prints 'take-method' |
| `y04_take_for_println` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `v046_spec_contract` | `a\nb\n` | take(listOf('a','b','c'), 2) prints first two elements 'a' and 'b' |
| `y05_take_borrow_val_call` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `a\nb\n` | borrow val v = take(xs, 2) passed to read(v) prints 'a' and 'b' |
| `y06_take_borrow_val_for` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `run_ok` | `source_trace_audited` | `a\nb\n` | borrow val v = take(xs, 2) iterated directly in for-loop prints 'a' and 'b' |
| `z01_neg_invalid_int_suffix` | [01-lexical.md](../docs/guide/01-lexical.md) | `compile_fail` | `post_baseline_audited` | `FE:L0008` | Guide 01/03 forbids undefined numeric suffix `d` (`10d`), emitting INVALID_NUMERIC_LITERAL L0008 |
| `z02_neg_move_closure_borrow_capture` | [07-calls-lambdas-closures.md](../docs/guide/07-calls-lambdas-closures.md) | `compile_fail` | `post_baseline_audited` | `FE:L0138` | Guide 07/10 forbids a `move` closure from capturing a Borrow parameter, emitting ILLEGAL_OWNED_CAPTURE L0138 |
| `z03_neg_box_ordinary_class` | [08-class-family-members.md](../docs/guide/08-class-family-members.md) | `compile_fail` | `post_baseline_audited` | `FE:L0117` | Guide 08 restricts Box<T> to value class or enum class; Box(Ordinary(1)) emits INVALID_BOX_ARGUMENT L0117 |
| `z04_neg_destructure_discard` | [11-copyability-layout-construction.md](../docs/guide/11-copyability-layout-construction.md) | `compile_fail` | `post_baseline_audited` | `FE:L0042` | Guide 11 forbids `_` discard in local val destructuring (`val (_, b)`), emitting UNSUPPORTED_DESTRUCTURING_FORM L0042 |
| `z05_neg_redeclare_result` | [13-program-runtime-standard-library.md](../docs/guide/13-program-runtime-standard-library.md) | `compile_fail` | `post_baseline_audited` | `FE:L0150` | Guide 13 / SPEC-0349 forbids user top-level redeclaration of builtin Result, emitting EXACT_IMPORT_BINDING_CONFLICT L0150 |
| `z06_text_lines_split` | [13-program-runtime-standard-library.md](../docs/guide/13-program-runtime-standard-library.md) | `run_ok` | `post_baseline_audited` | `text-ok\n` | Guide 13 v0.47 and SPEC-0731: public koven.text lines()/split()/parseLong('42') yields 42L and prints 'text-ok' |
| `z07_io_path_join` | [13-program-runtime-standard-library.md](../docs/guide/13-program-runtime-standard-library.md) | `run_ok` | `post_baseline_audited` | `io-path\n` | Guide 13 v0.51 and SPEC-0831: koven.io Path.join('dir', 'file.txt') yields Ok('dir/file.txt') and prints 'io-path' |
| `z08_interface_delegation` | [08-class-family-members.md](../docs/guide/08-class-family-members.md) | `run_ok` | `post_baseline_audited` | `delegated\n` | Guide 08 ordinary class interface delegation `Greeter by inner` forwards label() and prints 'delegated' |
| `z09_named_destructure` | [11-copyability-layout-construction.md](../docs/guide/11-copyability-layout-construction.md) | `run_ok` | `post_baseline_audited` | `named-destr\n` | Guide 11 value class named destructuring `val (right, left) = Pair2(1, 2)` binds by field name and prints 'named-destr' |
| `z10_main_result_ok` | [13-program-runtime-standard-library.md](../docs/guide/13-program-runtime-standard-library.md) | `run_ok` | `post_baseline_audited` | `main-result\n` | Guide 13 and SPEC-0732: canonical Result<Unit, String> main returns Ok of the println result and exits 0 |
| `z11_float_display` | [13-program-runtime-standard-library.md](../docs/guide/13-program-runtime-standard-library.md) | `run_ok` | `post_baseline_audited` | `float-display\n` | Guide 13 v0.54 / SPEC-0877: Float/Double Display matches JVM shortest round-trip text, keeps -0.0, and spells Infinity |
| `z12_stderr_write` | [13-program-runtime-standard-library.md](../docs/guide/13-program-runtime-standard-library.md) | `run_ok` | `post_baseline_audited` | `stderr-ok\n` | Guide 13 v0.55 / SPEC-0878: koven.io.stderr.write returns Ok and writes only to stderr, leaving stdout untouched |
| `z13_math_basics` | [13-program-runtime-standard-library.md](../docs/guide/13-program-runtime-standard-library.md) | `run_ok` | `post_baseline_audited` | `math-ok\n` | Guide 13 v0.56 / SPEC-0879: koven.math abs/max/sqrt follow kotlin.math; checkedAbs(Int MIN) returns null instead of aborting |
| `z14_construction_expected` | [11-copyability-layout-construction.md](../docs/guide/11-copyability-layout-construction.md) | `run_ok` | `post_baseline_audited` | `expected-first\n` | Guide 11 v0.57 / SPEC-0880: a complete expected type Holder<Long> fixes T before operands, so literal 1 is a Long |
| `z15_const_double` | [05-declarations-callables.md](../docs/guide/05-declarations-callables.md) | `run_ok` | `post_baseline_audited` | `const-double\n` | Guide 05 v0.58 / SPEC-0881: const val accepts Double and rematerializes exact bits including -0.0 |
| `z16_float_integer_conversion` | [04-expressions-operators.md](../docs/guide/04-expressions-operators.md) | `run_ok` | `post_baseline_audited` | `float-convert\n` | Guide 04 v0.59 / SPEC-0882: Double.toInt truncates toward zero, toIntOrNull yields null out of range, toFloat rounds to nearest even |
| `z17_float_to_int_abort` | [04-expressions-operators.md](../docs/guide/04-expressions-operators.md) | `runtime_abort` | `post_baseline_audited` | `abort:value out of range for Int` | Guide 04/09 v0.59 / SPEC-0882: NaN.toInt() fails the checked conversion and aborts with the target name |
| `z18_char_code_points` | [04-expressions-operators.md](../docs/guide/04-expressions-operators.md) | `run_ok` | `post_baseline_audited` | `char-code\n` | Guide 04 v0.60 / SPEC-0883: Char.code yields the scalar value, Char(0x4E2D) builds 中, and a surrogate toCharOrNull is null |
| `z19_neg_char_to_int` | [04-expressions-operators.md](../docs/guide/04-expressions-operators.md) | `compile_fail` | `post_baseline_audited` | `FE:L0080` | Guide 04 v0.60 / SPEC-0883 keeps Kotlin-deprecated Char.toInt() disabled; the member lookup emits L0080 |
| `z20_neg_discard_result` | [09-nullability-errors.md](../docs/guide/09-nullability-errors.md) | `compile_fail` | `post_baseline_audited` | `FE:L0171` | Guide 09 / L17 forbids silently discarding a Result return value, emitting DISCARDED_RESULT L0171 |
| `z21_neg_missing_return` | [05-declarations-callables.md](../docs/guide/05-declarations-callables.md) | `compile_fail` | `post_baseline_audited` | `FE:L0088` | Guide 05/06 / E1b rejects a non-Unit function with a fallthrough path, emitting MISSING_RETURN L0088 |
| `z22_val_diverge_return` | [06-blocks-control-flow.md](../docs/guide/06-blocks-control-flow.md) | `run_ok` | `post_baseline_audited` | `val-diverge\n` | Guide 06 / E1b allows a diverging return branch inside a val initializer; pick(true)==2 and pick(false)==2 prints 'val-diverge' |
| `z23_neg_borrow_escape` | [10-ownership-borrowing-drop.md](../docs/guide/10-ownership-borrowing-drop.md) | `compile_fail` | `post_baseline_audited` | `FE:L0162` | Guide 10 rejects returning a borrow of a local binding under `borrow String from a`, emitting INVALID_BORROW_CONTRACT L0162 |
| `z24_interp_scalar_display` | [01-lexical.md](../docs/guide/01-lexical.md) | `run_ok` | `post_baseline_audited` | `interp-scalar\n` | Guide 01/04 / L2 scalar Display interpolation formats Int, Double, and Boolean into '42:1.5:true' and prints 'interp-scalar' |
| `z25_float_arith` | [03-types-generics.md](../docs/guide/03-types-generics.md) | `run_ok` | `post_baseline_audited` | `float\n` | Guide 03 / N05 32-bit Float arithmetic 1.5f + 2.5f == 4.0f holds and prints 'float' |
| `z26_mut_capture_multi_call` | [07-calls-lambdas-closures.md](../docs/guide/07-calls-lambdas-closures.md) | `run_ok` | `post_baseline_audited` | `mut-loop\n` | Guide 07 / S1 synchronous non-escaping mutating closure invoked twice via higher-order runTwice updates x to 2 and prints 'mut-loop' |
| `z27_safe_call` | [09-nullability-errors.md](../docs/guide/09-nullability-errors.md) | `run_ok` | `post_baseline_audited` | `safe-call\n` | Guide 09 v0.76 and SPEC-0931: safe call `n?.v` through a borrowed nullable parameter yields 5 for N(5) and null for null, printing 'safe-call' |
| `z28_box_unbox` | [11-copyability-layout-construction.md](../docs/guide/11-copyability-layout-construction.md) | `run_ok` | `post_baseline_audited` | `unbox\n` | Guide 11 / L8 `Box(V(7)).unbox().n == 7` moves the boxed value out and prints 'unbox' |
| `z29_equatable_bound` | [03-types-generics.md](../docs/guide/03-types-generics.md) | `run_ok` | `post_baseline_audited` | `eq-bound\n` | Guide 03 v0.66 / SPEC-0896: generic <T : Equatable> supports Int, String, and value class structural ==, printing 'eq-bound' |
| `z30_neg_equatable_ordinary_class` | [03-types-generics.md](../docs/guide/03-types-generics.md) | `compile_fail` | `post_baseline_audited` | `FE:L0085` | Guide 03 / SPEC-0897: ordinary class does not implement Equatable, so `a == b` emits INVALID_OPERAND_TYPES L0085 |
| `z31_text_search_trim` | [13-program-runtime-standard-library.md](../docs/guide/13-program-runtime-standard-library.md) | `run_ok` | `post_baseline_audited` | `text-v2\n` | Guide 13 v0.62–v0.68: koven.text trim/trimStart/trimEnd, startsWith/endsWith/contains/indexOfBytes, parseInt, and toCharArray print 'text-v2' |
| `z32_build_string` | [13-program-runtime-standard-library.md](../docs/guide/13-program-runtime-standard-library.md) | `run_ok` | `post_baseline_audited` | `build-str\n` | Guide 13 / SPEC-0913: koven.text.buildString passes inout StringBuilder and appends String/Int/Char/Double into 'k=42!1.5', printing 'build-str' |
| `z33_inout_lambda` | [07-calls-lambdas-closures.md](../docs/guide/07-calls-lambdas-closures.md) | `run_ok` | `post_baseline_audited` | `inout-lambda\n` | Guide 07 / SPEC-0912: higher-order function invokes (inout Counter) -> Unit lambda twice, updating c.n from 1 to 5 and printing 'inout-lambda' |
| `z34_lambda_return_infer` | [07-calls-lambdas-closures.md](../docs/guide/07-calls-lambdas-closures.md) | `run_ok` | `post_baseline_audited` | `lambda-ret\n` | Guide 07 v0.72 / SPEC-0916: parameterless lambda infers Int return type from explicit return branches, yielding 7 and printing 'lambda-ret' |
| `z35_neg_destructure_non_value` | [12-collections-destructuring.md](../docs/guide/12-collections-destructuring.md) | `compile_fail` | `post_baseline_audited` | `FE:L0172` | Guide 12 v0.73–v0.74 / SPEC-0924: destructuring an Int literal emits DESTRUCTURING_WITHOUT_COMPONENTS L0172 |
| `z36_nested_member_assign` | [08-class-family-members.md](../docs/guide/08-class-family-members.md) | `run_ok` | `post_baseline_audited` | `nested-assign\n` | Guide 08 / SPEC-0952: multi-level member assignment `o.inner.count = 9` mutates the leaf field and prints 'nested-assign' |
| `z37_nullable_scalar_field` | [09-nullability-errors.md](../docs/guide/09-nullability-errors.md) | `known_unimplemented` | `post_baseline_audited` | `BE:UnsupportedNode` → target `null-field\n` | Guide 09 / SPEC-0946: ordinary class with nullable scalar field `val v: Int?` currently hits BE:UnsupportedNode on main |
| `z38_generic_companion_factory` | [08-class-family-members.md](../docs/guide/08-class-family-members.md) | `run_ok` | `post_baseline_audited` | `gen-companion\n` | Guide 08 / SPEC-0951: generic class companion factory Boxed.of<Int>(11) constructs Boxed<Int> and prints 'gen-companion' |
| `z39_move_enum_consume` | [10-ownership-borrowing-drop.md](../docs/guide/10-ownership-borrowing-drop.md) | `run_ok` | `post_baseline_audited` | `drop y\ntook x\ndrop x\ndone\n` | Guide 10 v0.77 / SPEC-0935: consuming when on MoveOnly enum extracts payload a ('x'), drops unconsumed payload b ('y') immediately, then drops a and prints 'done' |
| `z40_neg_move_enum_use_after_consume` | [10-ownership-borrowing-drop.md](../docs/guide/10-ownership-borrowing-drop.md) | `compile_fail` | `post_baseline_audited` | `FE:L0131` | Guide 10 v0.77 / SPEC-0935: using MoveOnly enum p after a consuming `is` branch moved p.r emits USE_AFTER_MOVE L0131 |
| `z41_std_error_display` | [09-nullability-errors.md](../docs/guide/09-nullability-errors.md) | `run_ok` | `post_baseline_audited` | `err-display\n` | Guide 09/13 v0.78 / SPEC-0938: ParseError implements Display so main(): Result<Unit, ParseError> compiles and prints 'err-display' |
| `z42_net_listener_loopback` | [13-program-runtime-standard-library.md](../docs/guide/13-program-runtime-standard-library.md) | `known_unimplemented` | `post_baseline_audited` | `BE:UnsupportedNode` → target `net-bound\n` | Guide 13 / SPEC-0927 (net worktree): koven.net TcpListener.bind/close surface currently hits BE:UnsupportedNode on main |
| `z43_when_resource_custody` | [10-ownership-borrowing-drop.md](../docs/guide/10-ownership-borrowing-drop.md) | `run_ok` | `post_baseline_audited` | `7\n8\ndrop b\nkeep a\ndrop a\nafter when\ndrop tail\nbetween\nlive\nafter when\ndrop tail\ndrop other\ndone\n` | Guide 10 / SPEC-0935: joined resource when custody preserves reverse lexical cleanup of tail after 'after when' alongside sibling List loop |
| `z44_net_borrowed_addr_before_close` | [13-program-runtime-standard-library.md](../docs/guide/13-program-runtime-standard-library.md) | `known_unimplemented` | `post_baseline_audited` | `BE:UnsupportedNode` → target `net-custody\n` | Guide 13 / SPEC-0927+0943 (net worktree): TcpListener.localAddr() before close() currently hits BE:UnsupportedNode on main |
| `z45_neg_loop_lambda_error_order` | [07-calls-lambdas-closures.md](../docs/guide/07-calls-lambdas-closures.md) | `compile_fail` | `post_baseline_audited` | `FE:L0133` | Guide 07/10: when loop-body lambda fails with MOVE_FROM_BORROWED_BINDING L0133, frontend reports the lambda body error and suppresses outer back-edge L0131 |

//! SPEC-0190 真实 `kovenc build/run` 单文件进程验收。

#[path = "native_cli/adjacent_gaps.rs"]
mod adjacent_gaps;
#[path = "native_cli/borrow_aliases.rs"]
mod borrow_aliases;
#[path = "native_cli/borrowed_class_field_argument.rs"]
mod borrowed_class_field_argument;
#[path = "native_cli/bound_mutating_closures.rs"]
mod bound_mutating_closures;
#[path = "support/numeric_iteration_run.rs"]
mod bounded_iteration_run;
#[path = "support/build_outputs.rs"]
mod build_outputs;
#[path = "native_cli/build_parity.rs"]
mod build_parity;
#[path = "native_cli/builtin_members.rs"]
mod builtin_members;
#[path = "native_cli/callable_join_argument.rs"]
mod callable_join_argument;
#[path = "native_cli/callable_when_subject.rs"]
mod callable_when_subject;
#[path = "native_cli/callback_compound_assignment.rs"]
mod callback_compound_assignment;
#[path = "native_cli/case_payload_borrows.rs"]
mod case_payload_borrows;
#[path = "native_cli/collection_iteration.rs"]
mod collection_iteration;
#[path = "native_cli/companion_generic_factory.rs"]
mod companion_generic_factory;
#[path = "native_cli/conditional_owner_drop.rs"]
mod conditional_owner_drop;
#[path = "native_cli/element_receivers.rs"]
mod element_receivers;
#[path = "native_cli/elvis_fallback_operands.rs"]
mod elvis_fallback_operands;
#[path = "native_cli/elvis_value_delivery.rs"]
mod elvis_value_delivery;
#[path = "native_cli/enum_case_borrow.rs"]
mod enum_case_borrow;
#[path = "native_cli/exit_joins.rs"]
mod exit_joins;
#[path = "native_cli/first_last_or_null.rs"]
mod first_last_or_null;
#[path = "native_cli/generic_own_callable.rs"]
mod generic_own_callable;
#[path = "native_cli/generic_scalar_inout.rs"]
mod generic_scalar_inout;
#[path = "native_cli/loop_binding_narrowing.rs"]
mod loop_binding_narrowing;
#[path = "native_cli/loop_closures.rs"]
mod loop_closures;
#[path = "native_cli/mixed_nullable_nominal_equality.rs"]
mod mixed_nullable_nominal_equality;
#[path = "native_cli/narrowing_after_exit.rs"]
mod narrowing_after_exit;
#[path = "native_cli/nested_borrowed_callbacks.rs"]
mod nested_borrowed_callbacks;
#[path = "native_cli/null_only_assertion.rs"]
mod null_only_assertion;
#[path = "native_cli/nullable_char_code.rs"]
mod nullable_char_code;
#[path = "native_cli/nullable_container_elvis.rs"]
mod nullable_container_elvis;
#[path = "native_cli/nullable_container_safe_size.rs"]
mod nullable_container_safe_size;
#[path = "native_cli/nullable_elvis.rs"]
mod nullable_elvis;
#[path = "native_cli/nullable_elvis_extended.rs"]
mod nullable_elvis_extended;
#[path = "native_cli/nullable_enum_move_elvis.rs"]
mod nullable_enum_move_elvis;
#[path = "native_cli/nullable_owner_fields.rs"]
mod nullable_owner_fields;
#[path = "native_cli/nullable_range_elvis.rs"]
mod nullable_range_elvis;
#[path = "native_cli/nullable_storage_boundaries.rs"]
mod nullable_storage_boundaries;
#[path = "native_cli/nullable_subject_join.rs"]
mod nullable_subject_join;
#[path = "native_cli/nullable_text_presence.rs"]
mod nullable_text_presence;
#[path = "native_cli/nullable_when_copyable.rs"]
mod nullable_when_copyable;
#[path = "native_cli/parameterized_main.rs"]
mod parameterized_main;
#[path = "native_cli/place_and_temporary_operands.rs"]
mod place_and_temporary_operands;
#[path = "native_cli/receiver_capture_closure.rs"]
mod receiver_capture_closure;
#[path = "native_cli/remaining_expressions.rs"]
mod remaining_expressions;
#[path = "native_cli/remaining_sources.rs"]
mod remaining_sources;
#[path = "native_cli/resource_member_observation.rs"]
mod resource_member_observation;
#[path = "native_cli/result_closed_payload.rs"]
mod result_closed_payload;
#[path = "native_cli/result_function_payload.rs"]
mod result_function_payload;
#[path = "native_cli/result_generic_propagation.rs"]
mod result_generic_propagation;
#[path = "native_cli/returned_closure_drop.rs"]
mod returned_closure_drop;
#[path = "native_cli/run_exit_status.rs"]
mod run_exit_status;
#[path = "native_cli/safe_member.rs"]
mod safe_member;
#[path = "native_cli/shared_handle_places.rs"]
mod shared_handle_places;
#[path = "native_cli/survey_repairs.rs"]
mod survey_repairs;
#[path = "native_cli/tested_fields.rs"]
mod tested_fields;
#[path = "native_cli/unit_element_writes.rs"]
mod unit_element_writes;
#[path = "native_cli/unit_value.rs"]
mod unit_value;
#[path = "native_cli/v1_borrow_try_1501.rs"]
mod v1_borrow_try_1501;
#[path = "native_cli/v1_leveldb_this_map.rs"]
mod v1_leveldb_this_map;
#[path = "native_cli/v1_map_direct_key_1498.rs"]
mod v1_map_direct_key_1498;

#[path = "native_cli/checked_integer_arithmetic.rs"]
mod checked_integer_arithmetic;
#[path = "native_cli/checked_integer_composition.rs"]
mod checked_integer_composition;
#[path = "native_cli/checked_integer_conversion.rs"]
mod checked_integer_conversion;
#[path = "native_cli/enum_equality.rs"]
mod enum_equality;
#[path = "native_cli/hashable_map_keys.rs"]
mod hashable_map_keys;
#[path = "native_cli/inout_lambda_parameters.rs"]
mod inout_lambda_parameters;
#[path = "native_cli/inout_move_only_enum.rs"]
mod inout_move_only_enum;
#[path = "native_cli/inout_string_reads.rs"]
mod inout_string_reads;
#[path = "native_cli/integer_map_keys.rs"]
mod integer_map_keys;
#[path = "native_cli/integer_range.rs"]
mod integer_range;
#[path = "native_cli/iterate_places.rs"]
mod iterate_places;
#[path = "native_cli/joined_temporaries.rs"]
mod joined_temporaries;
#[path = "native_cli/lambda_result_inference.rs"]
mod lambda_result_inference;
#[path = "native_cli/lambda_tail_inference.rs"]
mod lambda_tail_inference;
#[path = "native_cli/loop_stack_slots.rs"]
mod loop_stack_slots;
#[path = "native_cli/map_membership.rs"]
mod map_membership;
#[path = "native_cli/move_only_enum_narrowing_and_move.rs"]
mod move_only_enum_narrowing_and_move;
#[path = "native_cli/rc_value_field_iteration.rs"]
mod rc_value_field_iteration;
// SPEC-0973：顺序容器包含性 `in` / `!in`。
#[path = "native_cli/numeric_iteration.rs"]
mod numeric_iteration;
#[path = "native_cli/sequential_membership.rs"]
mod sequential_membership;
#[path = "native_cli/string_builder.rs"]
mod string_builder;
#[path = "native_cli/structural_map_keys.rs"]
mod structural_map_keys;
#[path = "native_cli/when_map_range_membership.rs"]
mod when_map_range_membership;
#[path = "native_cli/when_sequential_membership.rs"]
mod when_sequential_membership;
#[path = "native_cli/while_flow.rs"]
mod while_flow;

#[path = "native_cli/container_get_or_null.rs"]
mod container_get_or_null;
#[path = "native_cli/container_get_or_null_copyable_nullable.rs"]
mod container_get_or_null_copyable_nullable;

#[path = "native_cli/mutable_list_delivery.rs"]
mod mutable_list_delivery;
#[path = "native_cli/mutating_closure_non_scalar.rs"]
mod mutating_closure_non_scalar;

#[path = "native_cli/everyday_reads.rs"]
mod everyday_reads;
#[path = "native_cli/final_type_admission.rs"]
mod final_type_admission;
#[path = "native_cli/function_reference.rs"]
mod function_reference;
#[path = "native_cli/rcb08_direct_field.rs"]
mod rcb08_direct_field;
#[path = "native_cli/runtime_constructor.rs"]
mod runtime_constructor;

#[path = "native_cli/readonly_methods.rs"]
mod readonly_methods;

#[path = "native_cli/recursive_class_refine.rs"]
mod recursive_class_refine;

#[path = "native_cli/e3_four_cases.rs"]
mod e3_four_cases;
#[path = "native_cli/generic_map_params.rs"]
mod generic_map_params;
#[path = "native_cli/generic_mutating_callback.rs"]
mod generic_mutating_callback;
#[path = "native_cli/generic_resource_class.rs"]
mod generic_resource_class;
#[path = "native_cli/non_empty_map_of.rs"]
mod non_empty_map_of;
#[path = "native_cli/non_empty_map_of_native.rs"]
mod non_empty_map_of_native;
// SPEC-0980：koven.algorithms 只读集合算法批次 A。
#[path = "native_cli/collection_algorithms.rs"]
mod collection_algorithms;
// SPEC-1332：扩展查找按 receiver 筛选。
#[path = "native_cli/extension_lookup.rs"]
mod extension_lookup;
// L16 批次 C：koven.algorithms 集合 first() / last() 元素借用。
#[path = "native_cli/collection_first_last.rs"]
mod collection_first_last;
// G5：Array<T>.swap(i, j) 与 MutableList<T>.swap(i, j)。
#[path = "native_cli/collection_swap.rs"]
mod collection_swap;
// S3 批次 B：inout 可信扩展与 koven.algorithms 原地 reverse()。
#[path = "native_cli/collection_reverse.rs"]
mod collection_reverse;
// S3 批次 C：koven.algorithms 原地 sort() 与 sortWith()。
#[path = "native_cli/collection_sort.rs"]
mod collection_sort;
#[path = "native_cli/container_safe_mutation.rs"]
mod container_safe_mutation;
#[path = "native_cli/elvis_call_left.rs"]
mod elvis_call_left;
#[path = "native_cli/elvis_named_exit.rs"]
mod elvis_named_exit;
#[path = "native_cli/elvis_named_fallback.rs"]
mod elvis_named_fallback;
#[path = "native_cli/elvis_read_only_fallback.rs"]
mod elvis_read_only_fallback;
#[path = "native_cli/narrowed_capture.rs"]
mod narrowed_capture;
#[path = "native_cli/narrowed_container_for.rs"]
mod narrowed_container_for;
#[path = "native_cli/narrowed_container_mutation.rs"]
mod narrowed_container_mutation;
#[path = "native_cli/narrowed_edge_reads.rs"]
mod narrowed_edge_reads;
#[path = "native_cli/narrowed_inout_field.rs"]
mod narrowed_inout_field;
#[path = "native_cli/narrowed_object_mutation.rs"]
mod narrowed_object_mutation;
#[path = "native_cli/narrowed_owner_move.rs"]
mod narrowed_owner_move;
#[path = "native_cli/narrowed_value_class.rs"]
mod narrowed_value_class;
#[path = "native_cli/nullable_boolean_char_equality.rs"]
mod nullable_boolean_char_equality;
#[path = "native_cli/nullable_borrow_argument.rs"]
mod nullable_borrow_argument;
#[path = "native_cli/nullable_channel.rs"]
mod nullable_channel;
#[path = "native_cli/nullable_integer_equality.rs"]
mod nullable_integer_equality;
#[path = "native_cli/nullable_map_values.rs"]
mod nullable_map_values;
#[path = "native_cli/nullable_move_only_enum.rs"]
mod nullable_move_only_enum;
#[path = "native_cli/nullable_scalar_field.rs"]
mod nullable_scalar_field;
#[path = "native_cli/nullable_when_arm.rs"]
mod nullable_when_arm;
#[path = "native_cli/owned_null_guard.rs"]
mod owned_null_guard;
#[path = "native_cli/replacement_propagation.rs"]
mod replacement_propagation;
#[path = "native_cli/temporary_field_reads.rs"]
mod temporary_field_reads;
#[path = "native_cli/value_class_equality.rs"]
mod value_class_equality;

#[path = "native_cli/text_bytes.rs"]
mod text_bytes;

#[path = "native_cli/accepted_source_lowering.rs"]
mod accepted_source_lowering;
#[path = "native_cli/char_code.rs"]
mod char_code;
#[path = "native_cli/closure_delivery.rs"]
mod closure_delivery;
#[path = "native_cli/comparable_scalar_text.rs"]
mod comparable_scalar_text;
#[path = "native_cli/construction_expected.rs"]
mod construction_expected;
#[path = "native_cli/container_equality.rs"]
mod container_equality;
#[path = "native_cli/deferred_member_diagnostic.rs"]
mod deferred_member_diagnostic;
#[path = "native_cli/element_fields.rs"]
mod element_fields;
#[path = "native_cli/element_inner_containers.rs"]
mod element_inner_containers;
#[path = "native_cli/element_place_internal_errors.rs"]
mod element_place_internal_errors;
#[path = "native_cli/equality_capability.rs"]
mod equality_capability;
#[path = "native_cli/field_containers.rs"]
mod field_containers;
#[path = "native_cli/file_private_names.rs"]
mod file_private_names;
#[path = "native_cli/float_conversion.rs"]
mod float_conversion;
#[path = "native_cli/generic_enum_case_value.rs"]
mod generic_enum_case_value;
#[path = "native_cli/guide_box_case.rs"]
mod guide_box_case;
#[path = "native_cli/io_directory.rs"]
mod io_directory;
#[path = "native_cli/io_file.rs"]
mod io_file;
#[cfg(unix)]
#[path = "native_cli/io_file_sink.rs"]
mod io_file_sink;
#[cfg(unix)]
#[path = "native_cli/io_file_source.rs"]
mod io_file_source;
#[cfg(unix)]
#[path = "native_cli/io_metadata.rs"]
mod io_metadata;
#[path = "native_cli/io_path.rs"]
mod io_path;
#[path = "native_cli/io_stderr.rs"]
mod io_stderr;
#[path = "native_cli/io_stdin.rs"]
mod io_stdin;
#[path = "native_cli/io_stdout.rs"]
mod io_stdout;
#[path = "native_cli/literal_operand.rs"]
mod literal_operand;
#[path = "native_cli/macos_leaks.rs"]
mod macos_leaks;
#[path = "native_cli/math.rs"]
mod math;
#[path = "native_cli/math_big.rs"]
mod math_big;
#[path = "native_cli/nested_field_assignment.rs"]
mod nested_field_assignment;
#[path = "native_cli/net_ipv6_preflight.rs"]
mod net_ipv6_preflight;
#[path = "native_cli/net_listener.rs"]
mod net_listener;
#[path = "native_cli/net_listener_leaks.rs"]
mod net_listener_leaks;
#[path = "native_cli/net_range.rs"]
mod net_range;
#[path = "native_cli/net_resolve.rs"]
mod net_resolve;
#[cfg(target_os = "linux")]
#[path = "native_cli/net_resolve_faults.rs"]
mod net_resolve_faults;
#[path = "native_cli/net_resolve_hosts.rs"]
mod net_resolve_hosts;
#[path = "native_cli/net_resolve_leaks.rs"]
mod net_resolve_leaks;
#[cfg(target_os = "linux")]
#[path = "native_cli/net_resolve_timeout_faults.rs"]
mod net_resolve_timeout_faults;
#[path = "native_cli/net_scope.rs"]
mod net_scope;
#[cfg(target_os = "linux")]
#[path = "native_cli/net_scope_faults.rs"]
mod net_scope_faults;
#[path = "native_cli/net_scope_ipv6.rs"]
mod net_scope_ipv6;
#[path = "native_cli/net_stream.rs"]
mod net_stream;
#[cfg(target_os = "linux")]
#[path = "native_cli/net_stream_faults.rs"]
mod net_stream_faults;
#[path = "native_cli/net_stream_io.rs"]
mod net_stream_io;
#[path = "native_cli/net_stream_ipv6.rs"]
mod net_stream_ipv6;
#[path = "native_cli/net_stream_leaks.rs"]
mod net_stream_leaks;
#[path = "native_cli/net_timeout.rs"]
mod net_timeout;
#[path = "native_cli/net_timeout_leaks.rs"]
mod net_timeout_leaks;
#[path = "native_cli/net_udp.rs"]
mod net_udp;
#[path = "native_cli/net_udp_connected.rs"]
mod net_udp_connected;
#[cfg(target_os = "linux")]
#[path = "native_cli/net_udp_connected_faults.rs"]
mod net_udp_connected_faults;
#[path = "native_cli/net_udp_connected_ipv6.rs"]
mod net_udp_connected_ipv6;
#[path = "native_cli/net_udp_connected_leaks.rs"]
mod net_udp_connected_leaks;
#[path = "native_cli/net_udp_datagram.rs"]
mod net_udp_datagram;
#[cfg(target_os = "linux")]
#[path = "native_cli/net_udp_faults.rs"]
mod net_udp_faults;
#[path = "native_cli/net_udp_ipv6.rs"]
mod net_udp_ipv6;
#[path = "native_cli/net_udp_leaks.rs"]
mod net_udp_leaks;
#[path = "native_cli/net_values.rs"]
mod net_values;
#[path = "native_cli/nullable_owner_delivery.rs"]
mod nullable_owner_delivery;
#[cfg(target_os = "linux")]
#[path = "native_cli/preload_shim.rs"]
mod preload_shim;
#[path = "native_cli/propagation_operands.rs"]
mod propagation_operands;
#[path = "native_cli/rc_string_operand.rs"]
mod rc_string_operand;
#[path = "native_cli/recursive_storage.rs"]
mod recursive_storage;
#[path = "native_cli/single_nullable_layout.rs"]
mod single_nullable_layout;
#[path = "native_cli/std_errors_display.rs"]
mod std_errors_display;
#[path = "native_cli/text_queries.rs"]
mod text_queries;
#[path = "native_cli/text_to_char_array.rs"]
mod text_to_char_array;
#[path = "native_cli/text_trim.rs"]
mod text_trim;

#[path = "native_cli/display_interpolation.rs"]
mod display_interpolation;
#[path = "native_cli/float_display.rs"]
mod float_display;

#[path = "native_cli/boxed_enum_result_propagation.rs"]
mod boxed_enum_result_propagation;

#[path = "native_cli/builtin_result.rs"]
mod builtin_result;

#[path = "native_cli/builtin_pair.rs"]
mod builtin_pair;

#[path = "native_cli/nullable_result_propagation.rs"]
mod nullable_result_propagation;

#[path = "native_cli/result_payload_composition.rs"]
mod result_payload_composition;

#[path = "native_cli/result_nullable_string_payload.rs"]
mod result_nullable_string_payload;

#[path = "native_cli/sequence_result_propagation.rs"]
mod sequence_result_propagation;

#[path = "native_cli/value_class_result_propagation.rs"]
mod value_class_result_propagation;

#[path = "native_cli/process_result.rs"]
mod process_result;

#[path = "native_cli/run_directory.rs"]
mod run_directory;

#[path = "native_cli/final_debug_artifacts.rs"]
mod final_debug_artifacts;

#[path = "native_cli/resource_scope_drop.rs"]
mod resource_scope_drop;

#[path = "native_cli/channel_frontend.rs"]
mod channel_frontend;
#[path = "native_cli/channel_native.rs"]
mod channel_native;
#[path = "native_cli/collection_algorithms_value_class.rs"]
mod collection_algorithms_value_class;
#[cfg(unix)]
#[path = "native_cli/concurrent_output.rs"]
mod concurrent_output;
#[path = "native_cli/enum_payload_consume.rs"]
mod enum_payload_consume;
#[path = "native_cli/enum_payload_elvis_borrow.rs"]
mod enum_payload_elvis_borrow;
#[path = "native_cli/enum_unit_case_when.rs"]
mod enum_unit_case_when;
#[path = "native_cli/lambda_return_inference.rs"]
mod lambda_return_inference;
#[path = "native_cli/process_exit.rs"]
mod process_exit;
#[path = "native_cli/subjectless_when_narrowing.rs"]
mod subjectless_when_narrowing;
#[path = "native_cli/text_field_reads.rs"]
mod text_field_reads;
#[path = "native_cli/thread_frontend.rs"]
mod thread_frontend;
#[path = "native_cli/thread_native.rs"]
mod thread_native;
#[path = "native_cli/time_and_math_props.rs"]
mod time_and_math_props;

use std::{
    ffi::OsStr,
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn create() -> Self {
        let path = std::env::temp_dir().join(format!(
            "koven native cli test-{}-{}",
            std::process::id(),
            NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).expect("test directory must be creatable");
        Self(path)
    }

    fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("owned test directory must be removable");
    }
}

#[test]
fn public_build_and_run_execute_an_external_hello_world() {
    let directory = TestDirectory::create();
    let source = directory.join("hello.ko");
    let executable = directory.join("hello");
    fs::write(
        &source,
        "fun hello(): Unit { println(\"Hello, World!\") }\n",
    )
    .expect("source write");

    let built = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("--entry"),
        OsStr::new("hello"),
        OsStr::new("-o"),
        executable.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(0), "{built:?}");
    assert!(built.stdout.is_empty());
    assert!(built.stderr.is_empty());
    assert!(executable.is_file());
    assert_eq!(
        fs::read_dir(&directory.0)
            .expect("directory read")
            .filter_map(Result::ok)
            .filter(|entry| entry
                .path()
                .extension()
                .is_some_and(|extension| extension == "o"))
            .count(),
        0,
        "public build must clean its temporary object"
    );
    let launched = Command::new(&executable)
        .output()
        .expect("executable launch");
    assert_eq!(launched.status.code(), Some(0), "{launched:?}");
    assert_eq!(launched.stdout, b"Hello, World!\n");
    assert!(launched.stderr.is_empty());

    let executed = run([
        OsStr::new("run"),
        source.as_os_str(),
        OsStr::new("--entry"),
        OsStr::new("hello"),
    ]);
    assert_eq!(executed.status.code(), Some(0), "{executed:?}");
    assert_eq!(executed.stdout, b"Hello, World!\n");
    assert!(executed.stderr.is_empty());
}

#[test]
fn conventional_main_builds_and_runs_without_an_entry_option() {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    let executable = directory.join("main");
    fs::write(&source, "fun main(): Unit { println(\"Hello, World!\") }\n").expect("source write");

    let built = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        executable.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(0), "{built:?}");
    assert!(built.stdout.is_empty());
    assert!(built.stderr.is_empty());
    let launched = Command::new(&executable)
        .output()
        .expect("executable launch");
    assert_eq!(launched.status.code(), Some(0), "{launched:?}");
    assert_eq!(launched.stdout, b"Hello, World!\n");
    assert!(launched.stderr.is_empty());

    let executed = run([OsStr::new("run"), source.as_os_str()]);
    assert_eq!(executed.status.code(), Some(0), "{executed:?}");
    assert_eq!(executed.stdout, b"Hello, World!\n");
    assert!(executed.stderr.is_empty());

    let ignored = run([
        OsStr::new("run"),
        source.as_os_str(),
        OsStr::new("--"),
        OsStr::new("ignored"),
        OsStr::new(""),
        OsStr::new("忽略"),
    ]);
    assert_eq!(ignored.status.code(), Some(0), "{ignored:?}");
    assert_eq!(ignored.stdout, b"Hello, World!\n");
    assert!(ignored.stderr.is_empty(), "{ignored:?}");
}

#[test]
fn conventional_main_builds_and_runs_intrinsic_rc_owners() {
    let directory = TestDirectory::create();
    let source = directory.join("shared.ko");
    let executable = directory.join("shared");
    fs::write(
        &source,
        "value class Point(val x: Int)\n\
         fun main(): Unit {\n\
             val first = Rc(Point(41))\n\
             val second = first.share()\n\
             val third = second.share()\n\
             val number = Rc(41)\n\
             val copied = number.value\n\
             if (copied != 41) { error(\"bad shared payload\") }\n\
             println(\"shared\")\n\
         }\n",
    )
    .expect("source write");

    let built = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        executable.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(0), "{built:?}");
    assert!(built.stdout.is_empty());
    assert!(built.stderr.is_empty());
    let launched = Command::new(&executable)
        .output()
        .expect("executable launch");
    assert_eq!(launched.status.code(), Some(0), "{launched:?}");
    assert_eq!(launched.stdout, b"shared\n");
    assert!(launched.stderr.is_empty());

    let executed = run([OsStr::new("run"), source.as_os_str()]);
    assert_eq!(executed.status.code(), Some(0), "{executed:?}");
    assert_eq!(executed.stdout, b"shared\n");
    assert!(executed.stderr.is_empty());
}

#[test]
fn conventional_main_reports_selection_failures_and_explicit_entry_still_wins() {
    let directory = TestDirectory::create();

    let missing_source = directory.join("missing.ko");
    fs::write(&missing_source, "fun helper(): Unit {}\n").expect("missing source write");
    for format in ["--message-format=human", "--message-format=json"] {
        let missing = run([
            OsStr::new(format),
            OsStr::new("run"),
            missing_source.as_os_str(),
        ]);
        assert_eq!(missing.status.code(), Some(2), "{missing:?}");
        assert!(missing.stdout.is_empty(), "{missing:?}");
        assert_eq!(
            missing.stderr, b"error: native build failed: entry `main` was not found\n",
            "{missing:?}"
        );
    }

    let invalid_source = directory.join("invalid-shape.ko");
    fs::write(
        &invalid_source,
        "fun main(): Int { return 1 }\nfun selected(): Unit {}\n",
    )
    .expect("explicit override source write");
    for format in ["--message-format=human", "--message-format=json"] {
        let invalid = run([
            OsStr::new(format),
            OsStr::new("run"),
            invalid_source.as_os_str(),
        ]);
        assert_eq!(invalid.status.code(), Some(2), "{invalid:?}");
        assert!(invalid.stdout.is_empty(), "{invalid:?}");
        assert_eq!(
            invalid.stderr,
            concat!(
                "error: native build failed: entry `main` has no supported conventional shape; ",
                "expected `fun main(): Unit` or `fun main(args: Array<String>): Unit`\n",
            )
            .as_bytes(),
            "{invalid:?}"
        );
    }
    let explicit = run([
        OsStr::new("run"),
        invalid_source.as_os_str(),
        OsStr::new("--entry"),
        OsStr::new("selected"),
    ]);
    assert_eq!(explicit.status.code(), Some(0), "{explicit:?}");
    assert!(explicit.stdout.is_empty());
    assert!(explicit.stderr.is_empty());

    let parameterized_source = directory.join("explicit-parameterized.ko");
    fs::write(
        &parameterized_source,
        "fun main(args: Array<String>): Unit {}\n",
    )
    .expect("explicit parameterized source write");
    for format in ["--message-format=human", "--message-format=json"] {
        let explicit_parameterized = run([
            OsStr::new(format),
            OsStr::new("run"),
            parameterized_source.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("main"),
            OsStr::new("--"),
            OsStr::new("ignored"),
        ]);
        assert_eq!(
            explicit_parameterized.status.code(),
            Some(2),
            "{explicit_parameterized:?}"
        );
        assert!(
            explicit_parameterized.stdout.is_empty(),
            "{explicit_parameterized:?}"
        );
        assert_eq!(
            explicit_parameterized.stderr,
            concat!(
                "error: native build failed: native object InvalidEntry: ",
                "entry must match its declared native process shape and return Unit\n",
            )
            .as_bytes(),
            "{explicit_parameterized:?}"
        );
    }

    let ambiguous_source = directory.join("ambiguous.ko");
    fs::write(
        &ambiguous_source,
        "fun main(): Unit {}\nfun main(args: Array<String>): Unit {}\n",
    )
    .expect("ambiguous source write");
    for format in ["--message-format=human", "--message-format=json"] {
        let ambiguous = run([
            OsStr::new(format),
            OsStr::new("run"),
            ambiguous_source.as_os_str(),
        ]);
        assert_eq!(ambiguous.status.code(), Some(2), "{ambiguous:?}");
        assert!(ambiguous.stdout.is_empty(), "{ambiguous:?}");
        assert_eq!(
            ambiguous.stderr,
            b"error: native build failed: entry `main` is ambiguous (2 candidates)\n",
            "{ambiguous:?}"
        );
    }
}

#[test]
fn native_commands_reject_usage_outputs_entries_and_frontend_errors() {
    let directory = TestDirectory::create();
    let source = directory.join("source.ko");
    let executable = directory.join("program");
    fs::write(&source, "fun present(): Unit {}\n").expect("source write");

    let usage = run([OsStr::new("build"), source.as_os_str()]);
    assert_eq!(usage.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&usage.stderr).contains("usage: kovenc build"));

    let run_usage = run([
        OsStr::new("run"),
        source.as_os_str(),
        OsStr::new("program-argument-without-separator"),
    ]);
    assert_eq!(run_usage.status.code(), Some(2), "{run_usage:?}");
    assert!(
        String::from_utf8_lossy(&run_usage.stderr).contains("usage: kovenc run"),
        "{run_usage:?}"
    );

    fs::write(&executable, b"caller owned").expect("existing output write");
    let exists = build(source.as_os_str(), "present", executable.as_os_str());
    assert_eq!(exists.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&exists.stderr).contains("output already exists"));
    assert_eq!(fs::read(&executable).expect("output read"), b"caller owned");

    let missing_output = directory.join("missing-entry");
    let missing = build(source.as_os_str(), "absent", missing_output.as_os_str());
    assert_eq!(missing.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&missing.stderr).contains("entry `absent` was not found"));
    assert!(!missing_output.exists());

    let invalid = directory.join("invalid.ko");
    fs::write(&invalid, "fun broken(): Unit { missing }\n").expect("invalid source write");
    let human_output = directory.join("human");
    let human = build(invalid.as_os_str(), "broken", human_output.as_os_str());
    assert_eq!(human.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&human.stderr).contains("error[L0080]"));
    assert!(!human_output.exists());

    let json_output = directory.join("json");
    let json = run([
        OsStr::new("--message-format=json"),
        OsStr::new("build"),
        invalid.as_os_str(),
        OsStr::new("--entry"),
        OsStr::new("broken"),
        OsStr::new("-o"),
        json_output.as_os_str(),
    ]);
    assert_eq!(json.status.code(), Some(1));
    assert!(json.stdout.is_empty());
    let records = String::from_utf8(json.stderr)
        .expect("JSON Lines")
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).expect("JSON record"))
        .collect::<Vec<_>>();
    assert!(records.iter().any(|record| record["code"] == "L0080"));
    assert!(!json_output.exists());
}

fn build(source: &OsStr, entry: &str, executable: &OsStr) -> Output {
    run([
        OsStr::new("build"),
        source,
        OsStr::new("--entry"),
        OsStr::new(entry),
        OsStr::new("-o"),
        executable,
    ])
}

fn run<const N: usize>(arguments: [&OsStr; N]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kovenc"))
        .args(arguments)
        .output()
        .expect("kovenc process must start")
}

fn assert_both_native_entries(source_text: &str, stdout: &[u8]) {
    assert_both_native_streams(source_text, stdout, b"");
}

/// 单文件与项目两个入口都以 0 退出，stdout 与 stderr 各自逐字节相等。
fn assert_both_native_streams(source_text: &str, stdout: &[u8], stderr: &[u8]) {
    assert_both_native_streams_with_child_timeout(source_text, stdout, stderr, None);
}

fn assert_both_native_streams_with_child_timeout(
    source_text: &str,
    stdout: &[u8],
    stderr: &[u8],
    child_timeout: Option<std::time::Duration>,
) {
    use std::process::Stdio;

    let directory = TestDirectory::create();
    fs::create_dir(directory.join("src")).unwrap();
    let source = directory.join("src/main.ko");
    fs::write(&source, source_text).unwrap();
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"native-entry\"\nsource-roots = [\"src\"]\n",
    )
    .unwrap();

    for label in ["single", "project"] {
        let executable = directory.join(label);
        let built = if label == "single" {
            run([
                OsStr::new("build"),
                source.as_os_str(),
                OsStr::new("-o"),
                executable.as_os_str(),
            ])
        } else {
            run([
                OsStr::new("build"),
                OsStr::new("--project"),
                manifest.as_os_str(),
                OsStr::new("--entry"),
                OsStr::new("main"),
                OsStr::new("-o"),
                executable.as_os_str(),
            ])
        };
        assert_eq!(built.status.code(), Some(0), "{label}: {built:?}");
        assert!(
            built.stdout.is_empty() && built.stderr.is_empty(),
            "{built:?}"
        );

        let launched = match child_timeout {
            None => bounded_iteration_run::run(&executable),
            Some(timeout) => bounded_iteration_run::run_with_streams_and_timeout(
                &executable,
                Stdio::piped(),
                Stdio::piped(),
                timeout,
            ),
        };
        assert_eq!(launched.status.code(), Some(0), "{label}: {launched:?}");
        assert_eq!(launched.stdout, stdout, "{label}");
        assert_eq!(launched.stderr, stderr, "{label}: {launched:?}");
    }
}

#[test]
fn string_clone_builds_and_runs_through_public_cli() {
    let directory = TestDirectory::create();
    let source = directory.join("clone.ko");
    let executable = directory.join("clone");
    fs::write(
        &source,
        r#"fun duplicate(text: String): String = text.clone()
fun main(): Unit {
    val source = "界\0" + "é"
    val copy = duplicate(source)
    println(source)
    println(copy)
    println("".clone())
}"#,
    )
    .unwrap();
    let built = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        executable.as_os_str(),
    ]);
    assert!(built.status.success(), "{built:?}");
    assert!(built.stdout.is_empty() && built.stderr.is_empty());
    let launched = Command::new(&executable).output().unwrap();
    assert!(launched.status.success(), "{launched:?}");
    assert_eq!(launched.stdout, "界\0é\n界\0é\n\n".as_bytes());
    let executed = run([OsStr::new("run"), source.as_os_str()]);
    assert!(executed.status.success(), "{executed:?}");
    assert_eq!(executed.stdout, launched.stdout);
}

fn assert_build_entry_count(
    root: &std::path::Path,
    executable: &std::path::Path,
    without_bundle: usize,
) {
    build_outputs::assert_debug_bundle(executable);
    assert_eq!(
        fs::read_dir(root).expect("build output directory").count(),
        without_bundle + usize::from(cfg!(target_os = "macos")),
        "only expected final outputs may remain"
    );
}

#[path = "native_cli/v1_indexed_shared_member_1498.rs"]
mod v1_indexed_shared_member_1498;

#[path = "native_cli/value_class_places.rs"]
mod value_class_places;

#[path = "native_cli/value_place_primitives.rs"]
mod value_place_primitives;

#[path = "native_cli/v1_lines_provider_1499.rs"]
mod v1_lines_provider_1499;

#[path = "native_cli/v1_join_terminal_regression.rs"]
mod v1_join_terminal_regression;

#[path = "native_cli/replace_sibling_element.rs"]
mod replace_sibling_element;

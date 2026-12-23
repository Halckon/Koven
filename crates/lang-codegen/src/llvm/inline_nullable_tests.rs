//! ADR-0033 inline nullable: tagged `{present, payload}` and the String/container pointer niche.
use crate::test_support::diagnostics::assert_diagnostic;
use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

use lang_frontend::source::SourceMap;

use crate::ssa::model::{
    BlockId, ComparisonOperator, Edge, EntityId, EntityType, Function, FunctionId, LoanId,
    LoanKind, ModelError, Operation, Origin, Program, ScalarConstant, SequentialContainerKind,
    SsaTypeId, SsaTypeKind, TerminatorKind, ValueId,
};
use crate::ssa::verify::verify_program;

use super::render_verified_program_with_entry;

fn origin() -> Origin {
    let mut sources = SourceMap::default();
    let source = sources
        .add_source("inline-nullable.ko", "val a: Int? = 5")
        .expect("source");
    Origin::Source(sources.span(source, 0, 3).expect("span"))
}

fn emit(
    function: &mut Function,
    block: BlockId,
    operation: Operation,
    results: Vec<EntityType>,
) -> Vec<EntityId> {
    function
        .append_instruction(block, operation, results, origin())
        .expect("instruction")
        .1
}

fn value(entity: EntityId) -> ValueId {
    let EntityId::Value(value) = entity else {
        panic!("expected value")
    };
    value
}

fn emit_value(
    function: &mut Function,
    block: BlockId,
    operation: Operation,
    ty: SsaTypeId,
) -> ValueId {
    value(emit(function, block, operation, vec![EntityType::Value(ty)])[0])
}

fn print(function: &mut Function, block: BlockId, text: &str) {
    emit(
        function,
        block,
        Operation::PrintLiteral {
            bytes: text.as_bytes().to_vec(),
        },
        Vec::new(),
    );
}

fn finish(function: &mut Function, block: BlockId, kind: TerminatorKind) {
    function
        .set_terminator(block, kind, origin())
        .expect("terminator");
}

fn goto(target: BlockId) -> TerminatorKind {
    TerminatorKind::Branch(Edge {
        target,
        arguments: Vec::new(),
    })
}

/// Branches on `owner`; returns `(null, non_null, non_null_owner, view)`.
fn branch(
    function: &mut Function,
    block: BlockId,
    owner: ValueId,
    nullable: SsaTypeId,
    inner: SsaTypeId,
) -> (BlockId, BlockId, ValueId, LoanId) {
    let null = function
        .add_block(vec![EntityType::Value(nullable)], origin())
        .expect("null block");
    let non_null = function
        .add_block(
            vec![
                EntityType::Value(nullable),
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: inner,
                },
            ],
            origin(),
        )
        .expect("non-null block");
    let parameters = function.block(non_null).expect("block").parameters.clone();
    let EntityId::Loan(view) = parameters[1] else {
        panic!("expected view")
    };
    finish(
        function,
        block,
        TerminatorKind::NullableBranch {
            owner,
            when_null: Edge {
                target: null,
                arguments: vec![EntityId::Value(owner)],
            },
            when_non_null: Edge {
                target: non_null,
                arguments: vec![EntityId::Value(owner)],
            },
            view,
        },
    );
    (null, non_null, value(parameters[0]), view)
}

fn null_parameter(function: &Function, block: BlockId) -> ValueId {
    value(function.block(block).expect("block").parameters[0])
}

/// `Int?`: `5` takes the non-null edge and compares equal; `null` takes the null edge.
fn int_program() -> (Program, FunctionId, SsaTypeId) {
    tagged_program(
        SsaTypeKind::Integer {
            bits: 32,
            signed: true,
        },
        ScalarConstant::Integer(5),
        false,
    )
}

/// A tagged inline nullable of `inner`: `constant` takes the non-null edge and compares
/// equal to itself; `null` takes the null edge. Prints `five` / `none` on success.
fn tagged_program(
    inner: SsaTypeKind,
    constant: ScalarConstant,
    map_result: bool,
) -> (Program, FunctionId, SsaTypeId) {
    let mut program = Program::default();
    let module_id = program.add_module("inline_tagged");
    let module = program.module_mut(module_id).expect("module");
    let int = module.intern_type(inner);
    let boolean = module.intern_type(SsaTypeKind::Boolean);
    let nullable = if map_result {
        module.add_map_result_type(int).expect("tagged map result")
    } else {
        module
            .add_inline_nullable_type(int)
            .expect("tagged nullable")
    };
    let main = module
        .add_function("main", Vec::new(), origin())
        .expect("main");
    let function = module.function_mut(main).expect("function");
    let entry = function.add_block(Vec::new(), origin()).expect("entry");
    let five = emit_value(function, entry, Operation::Constant(constant), int);
    let wrapped = emit_value(
        function,
        entry,
        Operation::NullableWrap {
            nullable,
            owner: five,
        },
        nullable,
    );
    // A block parameter keeps the first tag and payload dynamic in the rendered IR.
    let test = function
        .add_block(vec![EntityType::Value(nullable)], origin())
        .expect("tag test block");
    finish(
        function,
        entry,
        TerminatorKind::Branch(Edge {
            target: test,
            arguments: vec![EntityId::Value(wrapped)],
        }),
    );
    let input = null_parameter(function, test);
    let (null, non_null, owner, view) = branch(function, test, input, nullable, int);
    let second = function.add_block(Vec::new(), origin()).expect("second");
    print(function, null, "bad-null\n");
    finish(function, null, goto(second));
    let taken = emit_value(
        function,
        non_null,
        Operation::NullableTake { owner, proof: view },
        int,
    );
    let equal = emit_value(
        function,
        non_null,
        Operation::Compare {
            operator: ComparisonOperator::Equal,
            left: taken,
            right: five,
        },
        boolean,
    );
    let yes = function.add_block(Vec::new(), origin()).expect("yes");
    let no = function.add_block(Vec::new(), origin()).expect("no");
    finish(
        function,
        non_null,
        TerminatorKind::Conditional {
            condition: equal,
            when_true: Edge {
                target: yes,
                arguments: Vec::new(),
            },
            when_false: Edge {
                target: no,
                arguments: Vec::new(),
            },
        },
    );
    print(function, yes, "five\n");
    finish(function, yes, goto(second));
    print(function, no, "bad-value\n");
    finish(function, no, goto(second));

    let empty = emit_value(
        function,
        second,
        Operation::NullableNull { nullable },
        nullable,
    );
    let (null, non_null, owner, view) = branch(function, second, empty, nullable, int);
    print(function, null, "none\n");
    finish(
        function,
        null,
        TerminatorKind::Return { values: Vec::new() },
    );
    emit_value(
        function,
        non_null,
        Operation::NullableTake { owner, proof: view },
        int,
    );
    print(function, non_null, "bad-some\n");
    finish(
        function,
        non_null,
        TerminatorKind::Return { values: Vec::new() },
    );
    (program, main, nullable)
}

/// A concatenated String is printed through its non-null view, then dropped as a nullable.
/// A separate absent value is dropped without freeing.
fn string_program(map_result: bool) -> (Program, FunctionId) {
    let mut program = Program::default();
    let module_id = program.add_module("inline_string");
    let module = program.module_mut(module_id).expect("module");
    let string = module.add_string_owner_type();
    let nullable = if map_result {
        module
            .add_map_result_type(string)
            .expect("tagged String result")
    } else {
        module.add_inline_nullable_type(string).expect("String?")
    };
    let main = module
        .add_function("main", Vec::new(), origin())
        .expect("main");
    let function = module.function_mut(main).expect("function");
    let entry = function.add_block(Vec::new(), origin()).expect("entry");
    let mut literal = |bytes: &[u8]| {
        emit_value(
            function,
            entry,
            Operation::StringLiteral {
                string,
                bytes: bytes.to_vec(),
            },
            string,
        )
    };
    let left = literal(b"ab");
    let right = literal(b"cd");
    let joined = emit_value(
        function,
        entry,
        Operation::StringConcat {
            left: EntityId::Value(left),
            right: EntityId::Value(right),
        },
        string,
    );
    for owner in [right, left] {
        emit(function, entry, Operation::Drop { owner }, Vec::new());
    }
    let wrapped = emit_value(
        function,
        entry,
        Operation::NullableWrap {
            nullable,
            owner: joined,
        },
        nullable,
    );
    let (null, non_null, owner, view) = branch(function, entry, wrapped, nullable, string);
    let tail = function.add_block(Vec::new(), origin()).expect("tail");
    let null_owner = null_parameter(function, null);
    print(function, null, "bad-null\n");
    emit(
        function,
        null,
        Operation::Drop { owner: null_owner },
        Vec::new(),
    );
    finish(function, null, goto(tail));
    emit(
        function,
        non_null,
        Operation::PrintString { value: view },
        Vec::new(),
    );
    emit(
        function,
        non_null,
        Operation::BorrowEnd { loan: view },
        Vec::new(),
    );
    emit(function, non_null, Operation::Drop { owner }, Vec::new());
    finish(function, non_null, goto(tail));
    let empty = emit_value(
        function,
        tail,
        Operation::NullableNull { nullable },
        nullable,
    );
    emit(function, tail, Operation::Drop { owner: empty }, Vec::new());
    print(function, tail, "done\n");
    finish(
        function,
        tail,
        TerminatorKind::Return { values: Vec::new() },
    );
    (program, main)
}

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Directory(PathBuf);
impl Drop for Directory {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("remove inline nullable fixture directory");
    }
}

/// Links `llvm` with a malloc/free counter and checks stdout and balanced allocations.
fn run_counted(llvm: &str, allocations: usize, stdout: &[u8]) {
    let directory = Directory(std::env::temp_dir().join(format!(
        "koven-inline-nullable-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )));
    fs::create_dir(&directory.0).expect("fixture directory");
    let ir = directory.0.join("program.ll");
    let counter = directory.0.join("counter.c");
    let executable = directory.0.join("program");
    let llvm = llvm
        .replace("@malloc(", "@counted_malloc(")
        .replace("@free(", "@counted_free(");
    fs::write(&ir, llvm).expect("write IR");
    fs::write(
        &counter,
        format!(
            r#"
#include <stdlib.h>
#include <assert.h>
static int allocated, released;
void *counted_malloc(size_t n) {{ ++allocated; void *p = malloc(n); assert(p); return p; }}
void counted_free(void *p) {{ assert(p); ++released; free(p); }}
__attribute__((destructor)) static void verify(void) {{
    assert(allocated == {allocations} && released == {allocations});
}}
"#
        ),
    )
    .expect("write counter");
    let link = Command::new(crate::test_support::ir_clang())
        .arg(&ir)
        .arg(&counter)
        .arg("-o")
        .arg(&executable)
        .output()
        .expect("clang launches");
    assert!(link.status.success(), "{link:?}");
    let run = Command::new(&executable)
        .output()
        .expect("program launches");
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, stdout, "{run:?}");
    assert!(run.stderr.is_empty(), "{run:?}");
}

#[test]
fn inline_int_nullable_uses_present_tag_and_runs_both_edges() {
    let (program, main, nullable) = int_program();
    verify_program(&program).expect("Int? program verifies");
    let ir = render_verified_program_with_entry(&program, main).expect("Int? lowers");
    let name = format!("%koven.nullable.t{} = type {{ i1, i32 }}", nullable.index());
    assert_diagnostic!(ir.contains(&name), "{ir}");
    assert_diagnostic!(
        !ir.contains("@koven.drop"),
        "Copyable Int? needs no drop glue: {ir}"
    );
    run_counted(&ir, 0, b"five\nnone\n");
}

#[test]
fn tagged_nullable_branch_reads_payload_only_on_the_present_edge() {
    for map_result in [false, true] {
        let (program, main, _) = tagged_program(
            SsaTypeKind::Integer {
                bits: 32,
                signed: true,
            },
            ScalarConstant::Integer(5),
            map_result,
        );
        let ir = render_verified_program_with_entry(&program, main).expect("tagged branch lowers");
        let mut block = "";
        let mut reads_payload = false;
        let mut guarded_reads = 0;
        let mut view_stores = 0;
        for line in ir.lines() {
            if !line.starts_with(' ')
                && let Some((label, _)) = line.split_once(':')
            {
                block = label;
                reads_payload = false;
            }
            if line.contains("= extractvalue ") && line.ends_with(", 1") {
                reads_payload = true;
                if block.starts_with("nullable.branch.present") {
                    guarded_reads += 1;
                }
            }
            if line.contains("br i1") && line.contains("label %nullable.branch.present") {
                assert!(
                    !reads_payload,
                    "the tag test in {block} extracted the payload"
                );
            }
            if line.trim_start().starts_with("store ") && line.contains("%map.payload.view") {
                assert!(
                    block.starts_with("nullable.branch.present"),
                    "{line} in {block}"
                );
                view_stores += 1;
            }
        }
        assert_eq!(
            guarded_reads, 1,
            "the dynamic wrapper is read on its present edge"
        );
        assert_eq!(view_stores, 2, "one view initialization per guarded edge");
        assert!(ir.contains("label %nullable.branch.present"));
        assert!(ir.contains("phi ptr [ %map.payload.view, %nullable.branch.present"));
        run_counted(&ir, 0, b"five\nnone\n");
    }
}

#[test]
fn inline_string_nullable_uses_pointer_niche_and_frees_once() {
    let (program, main) = string_program(false);
    verify_program(&program).expect("String? program verifies");
    let ir = render_verified_program_with_entry(&program, main).expect("String? lowers");
    assert_diagnostic!(
        !ir.contains("koven.nullable"),
        "niche keeps the String layout: {ir}"
    );
    assert_diagnostic!(
        ir.contains("icmp ne ptr"),
        "niche drop tests the data pointer: {ir}"
    );
    run_counted(&ir, 1, b"abcd\ndone\n");
}

#[test]
fn tagged_string_result_branches_borrow_and_free_the_present_payload_once() {
    let (program, main) = string_program(true);
    let ir = render_verified_program_with_entry(&program, main).expect("tagged String lowers");
    let (_, present) = ir
        .split_once("\nnullable.branch.present:")
        .expect("guarded payload edge");
    assert!(present.contains("%map.payload = extractvalue"), "{present}");
    run_counted(&ir, 1, b"abcd\ndone\n");
}

#[test]
fn inline_nullable_rejects_pointer_like_nested_and_map_presence_inners() {
    let mut program = Program::default();
    let module_id = program.add_module("inline_reject");
    let module = program.module_mut(module_id).expect("module");
    let payload = module
        .add_aggregate_type("Node.payload", Vec::new())
        .expect("payload");
    let node = module.declare_heap_owner("Node").expect("owner");
    module.define_heap_owner(node, payload).expect("definition");
    let int = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let nullable_int = module.add_inline_nullable_type(int).expect("Int?");
    let map_result = module.add_map_result_type(int).expect("map result");
    for inner in [node, nullable_int, map_result] {
        assert!(matches!(
            module.add_inline_nullable_type(inner),
            Err(ModelError::ExpectedInlineNullableInner { ty }) if ty == inner
        ));
    }
    let list = module
        .add_sequential_container_type(SequentialContainerKind::List, int)
        .expect("List<Int>");
    let nullable_list = module.add_inline_nullable_type(list).expect("List<Int>?");
    assert_eq!(module.inline_nullable(nullable_list), Some((list, true)));
    // A hand-built identity whose niche flag disagrees with its inner type is rejected.
    module.intern_type(SsaTypeKind::InlineNullable {
        inner: int,
        niche: true,
    });
    assert!(verify_program(&program).is_err());
}

#[test]
fn inline_boolean_and_char_nullables_use_present_tag_and_run_both_edges() {
    for (inner, constant, payload) in [
        (SsaTypeKind::Boolean, ScalarConstant::Boolean(true), "i1"),
        (
            SsaTypeKind::Char,
            ScalarConstant::Char(u32::from('k')),
            "i32",
        ),
    ] {
        let (program, main, nullable) = tagged_program(inner, constant, false);
        verify_program(&program).expect("tagged nullable program verifies");
        let ir = render_verified_program_with_entry(&program, main).expect("tagged lowers");
        let name = format!(
            "%koven.nullable.t{} = type {{ i1, {payload} }}",
            nullable.index()
        );
        assert_diagnostic!(ir.contains(&name), "{ir}");
        assert_diagnostic!(
            !ir.contains("@koven.drop"),
            "Copyable needs no drop glue: {ir}"
        );
        run_counted(&ir, 0, b"five\nnone\n");
    }
}

#[test]
fn inline_nullable_layouts_match_llvm_and_niches_add_no_size() {
    let mut program = Program::default();
    let module_id = program.add_module("inline_layout");
    let module = program.module_mut(module_id).expect("module");
    let mut tagged = Vec::new();
    for inner in [
        SsaTypeKind::Boolean,
        SsaTypeKind::Char,
        SsaTypeKind::Integer {
            bits: 8,
            signed: true,
        },
        SsaTypeKind::Integer {
            bits: 32,
            signed: true,
        },
        SsaTypeKind::Integer {
            bits: 64,
            signed: false,
        },
    ] {
        let inner = module.intern_type(inner);
        tagged.push((
            inner,
            module.add_inline_nullable_type(inner).expect("tagged"),
        ));
    }
    let string = module.add_string_owner_type();
    let int = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let list = module
        .add_sequential_container_type(SequentialContainerKind::List, int)
        .expect("List<Int>");
    let niched = [string, list].map(|inner| {
        (
            inner,
            module
                .add_inline_nullable_type(inner)
                .expect("niched nullable"),
        )
    });

    let context = inkwell::context::Context::create();
    let target = super::native_target_machine()
        .expect("first target")
        .1
        .get_target_data();
    let plan = super::layout::TargetLayoutPlan::build(&context, module, &target)
        .expect("inline nullable layouts pass preflight");
    let types = super::type_map::TypeMap::lower(&context, module, &target)
        .expect("inline nullable LLVM types");
    for (inner, nullable) in tagged {
        let planned = plan.layout(nullable).expect("tagged layout");
        let actual = types.basic_type(nullable).expect("tagged LLVM type");
        assert_eq!(planned.size, target.get_abi_size(&actual));
        assert_eq!(planned.alignment, target.get_abi_alignment(&actual));
        let inner = plan.layout(inner).expect("inner layout");
        assert!(planned.size > inner.size, "the present tag needs storage");
        assert_eq!(planned.alignment, inner.alignment.max(1));
    }
    for (inner, nullable) in niched {
        let planned = plan.layout(nullable).expect("niched layout");
        let inner = plan.layout(inner).expect("inner layout");
        assert_eq!(
            planned, inner,
            "the pointer niche adds no size or alignment"
        );
    }
}

#[test]
fn verifier_rejects_mismatched_inline_nullable_operations() {
    // Wrapping an `Int` into a `Boolean?` identity.
    let (mut program, main, _) = int_program();
    {
        let module = program.module_mut(main.module()).expect("module");
        let boolean = module.intern_type(SsaTypeKind::Boolean);
        let other = module.add_inline_nullable_type(boolean).expect("Boolean?");
        let function = module.function_mut(main).expect("function");
        let wrap = function
            .instructions
            .iter_mut()
            .find(|instruction| matches!(instruction.operation, Operation::NullableWrap { .. }))
            .expect("wrap");
        let Operation::NullableWrap { nullable, .. } = &mut wrap.operation else {
            unreachable!()
        };
        *nullable = other;
    }
    assert!(
        verify_program(&program).is_err(),
        "wrap of a non-inner value"
    );

    // Taking the payload under a result type other than the inner type.
    let (mut program, main, nullable) = int_program();
    {
        let module = program.module_mut(main.module()).expect("module");
        let boolean = module.intern_type(SsaTypeKind::Boolean);
        let function = module.function_mut(main).expect("function");
        let take = function
            .instructions
            .iter_mut()
            .find(|instruction| matches!(instruction.operation, Operation::NullableTake { .. }))
            .expect("take");
        let EntityId::Value(result) = take.results[0] else {
            panic!("take yields a value")
        };
        function.values[result.index()].ty = EntityType::Value(boolean);
    }
    let _ = nullable;
    assert!(
        verify_program(&program).is_err(),
        "take under a non-inner type"
    );
}

#[test]
fn null_only_value_has_a_tagged_call_abi_and_rejects_wrapping_a_payload() {
    let mut program = Program::default();
    let id = program.add_module("null_only");
    let module = program.module_mut(id).unwrap();
    let uninhabited = module.intern_type(SsaTypeKind::Uninhabited);
    let null_only = module.add_inline_nullable_type(uninhabited).unwrap();
    let boolean = module.intern_type(SsaTypeKind::Boolean);
    let id = module
        .add_function("null_value", vec![null_only], origin())
        .unwrap();
    let function = module.function_mut(id).unwrap();
    let entry = function
        .add_block(vec![EntityType::Value(null_only)], origin())
        .unwrap();
    let input = value(function.block(entry).unwrap().parameters[0]);
    let present_marker = emit_value(
        function,
        entry,
        Operation::NullableIsNull { owner: input },
        boolean,
    );
    let result = emit_value(
        function,
        entry,
        Operation::NullableNull {
            nullable: null_only,
        },
        null_only,
    );
    finish(
        function,
        entry,
        TerminatorKind::Return {
            values: vec![result],
        },
    );

    verify_program(&program).expect("null-only ABI verifies");
    let ir = super::render_verified_program(&program).expect("null-only ABI lowers");
    let ty = format!("%koven.nullable.t{}", null_only.index());
    assert!(ir.contains(&format!("{ty} = type {{ i1, {{}} }}")), "{ir}");
    assert!(
        ir.contains(&format!("define internal {ty} @f0.null_value({ty} %v0)")),
        "{ir}"
    );
    assert!(ir.contains(&format!("ret {ty} zeroinitializer")), "{ir}");

    let function = program
        .module_mut(id.module())
        .unwrap()
        .function_mut(id)
        .unwrap();
    let materialization = function
        .instructions
        .iter_mut()
        .find(|instruction| matches!(instruction.operation, Operation::NullableNull { .. }))
        .unwrap();
    materialization.operation = Operation::NullableWrap {
        nullable: null_only,
        owner: present_marker,
    };
    verify_program(&program).expect_err("null-only values cannot wrap a payload");
}

#[test]
fn nullable_heap_transport_drops_conditional_resource_at_actual_common_exit() {
    use crate::ssa::model::Module;

    fn resource(module: &mut Module, name: &str, output: &str) -> (SsaTypeId, SsaTypeId) {
        let owner = module.declare_heap_owner(name).unwrap();
        let payload = module
            .add_aggregate_type(format!("{name}.fields"), vec![])
            .unwrap();
        module.define_heap_owner(owner, payload).unwrap();
        let receiver = EntityType::Loan {
            kind: LoanKind::Shared,
            target: owner,
        };
        let deinit = module
            .add_instance_function(format!("{name}.deinit"), receiver, vec![], origin())
            .unwrap();
        let body = module.function_mut(deinit).unwrap();
        let entry = body.add_block(vec![receiver], origin()).unwrap();
        print(body, entry, output);
        finish(body, entry, TerminatorKind::Return { values: vec![] });
        module.set_deinit(owner, deinit).unwrap();
        (owner, payload)
    }

    let mut program = Program::default();
    let module_id = program.add_module("conditional-resource");
    let module = program.module_mut(module_id).unwrap();
    let boolean = module.intern_type(SsaTypeKind::Boolean);
    let (original, original_payload) = resource(module, "Original", "original\n");
    let (unrelated, unrelated_payload) = resource(module, "Unrelated", "unrelated\n");
    let optional = module.add_nullable_handle_type(original).unwrap();

    let consume = module.add_function("consume", vec![], origin()).unwrap();
    let body = module.function_mut(consume).unwrap();
    let entry = body
        .add_block(vec![EntityType::Value(original)], origin())
        .unwrap();
    let consumed = value(body.block(entry).unwrap().parameters[0]);
    print(body, entry, "consume\n");
    emit(body, entry, Operation::Drop { owner: consumed }, vec![]);
    finish(body, entry, TerminatorKind::Return { values: vec![] });

    let choose = module.add_function("choose", vec![], origin()).unwrap();
    let body = module.function_mut(choose).unwrap();
    let entry = body
        .add_block(vec![EntityType::Value(boolean)], origin())
        .unwrap();
    let condition = value(body.block(entry).unwrap().parameters[0]);
    let mut create = |owner, payload| {
        let fields = emit_value(
            body,
            entry,
            Operation::AggregateConstruct {
                aggregate: payload,
                fields: vec![],
            },
            payload,
        );
        emit_value(
            body,
            entry,
            Operation::HeapAllocate {
                owner,
                payload: fields,
            },
            owner,
        )
    };
    let original_value = create(original, original_payload);
    let unrelated_value = create(unrelated, unrelated_payload);
    let branch_types = vec![EntityType::Value(original), EntityType::Value(unrelated)];
    let moving = body.add_block(branch_types.clone(), origin()).unwrap();
    let retaining = body.add_block(branch_types, origin()).unwrap();
    let common = body
        .add_block(
            vec![EntityType::Value(optional), EntityType::Value(unrelated)],
            origin(),
        )
        .unwrap();
    let arguments = vec![
        EntityId::Value(original_value),
        EntityId::Value(unrelated_value),
    ];
    finish(
        body,
        entry,
        TerminatorKind::Conditional {
            condition,
            when_true: Edge {
                target: moving,
                arguments: arguments.clone(),
            },
            when_false: Edge {
                target: retaining,
                arguments,
            },
        },
    );

    let [moved, later] = body.block(moving).unwrap().parameters.as_slice() else {
        panic!("moving edge owner values");
    };
    let (moved, later) = (*moved, *later);
    emit(
        body,
        moving,
        Operation::DirectCall {
            callee: consume,
            receiver: None,
            arguments: vec![moved],
        },
        vec![],
    );
    let absent = emit_value(
        body,
        moving,
        Operation::NullableNull { nullable: optional },
        optional,
    );
    finish(
        body,
        moving,
        TerminatorKind::Branch(Edge {
            target: common,
            arguments: vec![EntityId::Value(absent), later],
        }),
    );

    let [retained, later] = body.block(retaining).unwrap().parameters.as_slice() else {
        panic!("retaining edge owner values");
    };
    let (retained, later) = (value(*retained), *later);
    print(body, retaining, "retain\n");
    let present = emit_value(
        body,
        retaining,
        Operation::NullableWrap {
            nullable: optional,
            owner: retained,
        },
        optional,
    );
    finish(
        body,
        retaining,
        TerminatorKind::Branch(Edge {
            target: common,
            arguments: vec![EntityId::Value(present), later],
        }),
    );
    let [conditional_original, unrelated] = body.block(common).unwrap().parameters.as_slice()
    else {
        panic!("the common exit receives normalized carrier and unchanged owner");
    };
    let (conditional_original, unrelated) = (value(*conditional_original), value(*unrelated));
    print(body, common, "join\n");
    // Same lexical order on both edges; None has no user deinit or free.
    emit(body, common, Operation::Drop { owner: unrelated }, vec![]);
    emit(
        body,
        common,
        Operation::Drop {
            owner: conditional_original,
        },
        vec![],
    );
    finish(body, common, TerminatorKind::Return { values: vec![] });

    let main = module.add_function("app", vec![], origin()).unwrap();
    let body = module.function_mut(main).unwrap();
    let entry = body.add_block(vec![], origin()).unwrap();
    for flag in [true, false] {
        let flag = emit_value(
            body,
            entry,
            Operation::Constant(ScalarConstant::Boolean(flag)),
            boolean,
        );
        emit(
            body,
            entry,
            Operation::DirectCall {
                callee: choose,
                receiver: None,
                arguments: vec![EntityId::Value(flag)],
            },
            vec![],
        );
    }
    finish(body, entry, TerminatorKind::Return { values: vec![] });
    verify_program(&program).expect("one affine custody value on both incoming edges");
    let llvm = render_verified_program_with_entry(&program, main).expect("valid native transport");
    run_counted(
        &llvm,
        4,
        b"consume\noriginal\njoin\nunrelated\nretain\njoin\nunrelated\noriginal\n",
    );

    // One precise mutation: republish the consumed owner on the moving edge.
    // The carrier shape and edge typing are otherwise unchanged.
    let body = program
        .module_mut(module_id)
        .unwrap()
        .function_mut(choose)
        .unwrap();
    let instruction = body
        .instructions
        .iter_mut()
        .find(|instruction| {
            instruction.block == moving
                && matches!(instruction.operation, Operation::NullableNull { .. })
        })
        .expect("the moved edge carries absence");
    instruction.operation = Operation::NullableWrap {
        nullable: optional,
        owner: value(moved),
    };
    assert!(
        verify_program(&program).is_err(),
        "a consumed resource cannot reach common cleanup"
    );
}

#[path = "inline_nullable_tests/map_key.rs"]
mod map_key;

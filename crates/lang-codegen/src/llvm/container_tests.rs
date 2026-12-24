use crate::test_support::diagnostics::assert_diagnostic;
use lang_frontend::source::SourceMap;

use crate::ssa::model::{
    BlockId, Edge, EntityId, EntityType, Function, LoanKind, Module, Operation, Origin, Ownership,
    Program, SequentialContainerKind, SsaTypeId, SsaTypeKind, TerminatorKind, ValueId,
};
use crate::ssa::provider;
use crate::ssa::verify::verify_program;

use super::{
    container::{checked_list_length, max_logical_length},
    render_verified_program,
};

fn origin() -> Origin {
    let mut sources = SourceMap::default();
    let source = sources
        .add_source("container-codegen.ko", "fun containers() = 0")
        .expect("test source must be unique");
    Origin::Source(sources.span(source, 0, 3).expect("test span must be valid"))
}

fn add_function(
    module: &mut Module,
    name: &str,
    parameters: &[SsaTypeId],
    returns: Vec<SsaTypeId>,
    origin: &Origin,
) -> (crate::ssa::model::FunctionId, BlockId, Vec<ValueId>) {
    let id = module
        .add_function(name, returns, origin.clone())
        .expect("function signature must be valid");
    let function = module.function_mut(id).expect("function must exist");
    let entry = function
        .add_block(
            parameters.iter().copied().map(EntityType::Value).collect(),
            origin.clone(),
        )
        .expect("entry block must be valid");
    let parameters = function
        .block(entry)
        .expect("entry block must exist")
        .parameters
        .iter()
        .copied()
        .map(value)
        .collect();
    (id, entry, parameters)
}

fn append_value(
    function: &mut Function,
    block: BlockId,
    operation: Operation,
    ty: SsaTypeId,
    origin: &Origin,
) -> ValueId {
    let results = function
        .append_instruction(
            block,
            operation,
            vec![EntityType::Value(ty)],
            origin.clone(),
        )
        .expect("instruction must append")
        .1;
    let [EntityId::Value(value)] = results.as_slice() else {
        panic!("expected one value result, got {results:?}");
    };
    *value
}

fn append_place(
    function: &mut Function,
    block: BlockId,
    operation: Operation,
    ty: SsaTypeId,
    origin: &Origin,
) -> crate::ssa::model::PlaceId {
    let results = function
        .append_instruction(
            block,
            operation,
            vec![EntityType::Place(ty)],
            origin.clone(),
        )
        .expect("place instruction must append")
        .1;
    let [EntityId::Place(place)] = results.as_slice() else {
        panic!("expected one place result, got {results:?}");
    };
    *place
}

fn value(entity: EntityId) -> ValueId {
    let EntityId::Value(value) = entity else {
        panic!("expected value, got {entity:?}");
    };
    value
}

fn loan(entity: EntityId) -> crate::ssa::model::LoanId {
    let EntityId::Loan(loan) = entity else {
        panic!("expected loan, got {entity:?}");
    };
    loan
}

fn ret(function: &mut Function, block: BlockId, values: Vec<ValueId>, origin: &Origin) {
    function
        .set_terminator(block, TerminatorKind::Return { values }, origin.clone())
        .expect("return must be settable");
}

mod provider_cfg;

#[test]
fn fixed_headers_and_list_construction_use_one_checked_continuous_allocation() {
    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("container-layout");
    let module = program.module_mut(module_id).expect("module must exist");
    let integer = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let point = module
        .add_aggregate_type("Point", vec![integer, integer])
        .expect("Point must be valid");
    let array = module
        .add_sequential_container_type(SequentialContainerKind::Array, point)
        .expect("Array<Point> must be valid");
    let mutable = module
        .add_sequential_container_type(SequentialContainerKind::MutableList, integer)
        .expect("MutableList<Int> must be valid");

    let (make, entry, parameters) = add_function(
        module,
        "make",
        &[integer, integer, integer, integer],
        vec![array],
        &origin,
    );
    let function = module.function_mut(make).expect("make must exist");
    let first = append_value(
        function,
        entry,
        Operation::AggregateConstruct {
            aggregate: point,
            fields: parameters[..2].to_vec(),
        },
        point,
        &origin,
    );
    let second = append_value(
        function,
        entry,
        Operation::AggregateConstruct {
            aggregate: point,
            fields: parameters[2..].to_vec(),
        },
        point,
        &origin,
    );
    let owner = append_value(
        function,
        entry,
        Operation::ContainerConstruct {
            container: array,
            elements: vec![first, second],
        },
        array,
        &origin,
    );
    ret(function, entry, vec![owner], &origin);

    let (length, entry, parameters) =
        add_function(module, "length", &[array], vec![array], &origin);
    let function = module.function_mut(length).expect("length must exist");
    append_value(
        function,
        entry,
        Operation::ContainerLength {
            owner: EntityId::Value(parameters[0]),
        },
        integer,
        &origin,
    );
    ret(function, entry, vec![parameters[0]], &origin);

    let (borrowed_length, entry, parameters) =
        add_function(module, "borrowed_length", &[array], vec![array], &origin);
    let function = module
        .function_mut(borrowed_length)
        .expect("borrowed length must exist");
    let owner = parameters[0];
    let place = append_place(
        function,
        entry,
        Operation::RootPlace { owner },
        array,
        &origin,
    );
    let loan = function
        .append_instruction(
            entry,
            Operation::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            },
            vec![EntityType::Loan {
                kind: LoanKind::Shared,
                target: array,
            }],
            origin.clone(),
        )
        .expect("borrow must append")
        .1;
    let [EntityId::Loan(loan)] = loan.as_slice() else {
        panic!("expected a loan result");
    };
    append_value(
        function,
        entry,
        Operation::ContainerLength {
            owner: EntityId::Loan(*loan),
        },
        integer,
        &origin,
    );
    function
        .append_instruction(
            entry,
            Operation::BorrowEnd { loan: *loan },
            vec![],
            origin.clone(),
        )
        .expect("loan end must append");
    ret(function, entry, vec![owner], &origin);

    let (keep_mutable, entry, parameters) =
        add_function(module, "keep_mutable", &[mutable], vec![mutable], &origin);
    ret(
        module
            .function_mut(keep_mutable)
            .expect("keep_mutable must exist"),
        entry,
        vec![parameters[0]],
        &origin,
    );

    let first = render_verified_program(&program).expect("container LLVM must verify");
    let second = render_verified_program(&program).expect("container LLVM must be deterministic");
    crate::test_support::diagnostics::assert_text_eq!(first, second);
    assert!(first.contains("%koven.container.t2 = type { ptr, i64 }"));
    assert!(first.contains("%koven.container.t3 = type { ptr, i64, i64 }"));
    assert_eq!(first.matches("call ptr @malloc").count(), 1);
    assert!(first.contains("call { i64, i1 } @llvm.umul.with.overflow.i64(i64 2, i64 8)"));
    assert!(first.contains("getelementptr %koven.t1, ptr"));
    assert!(!first.contains("getelementptr inbounds %koven.t1, ptr"));
    assert!(first.contains("extractvalue %koven.container.t2 %v0, 1"));
    assert!(first.contains("trunc i64"));
    assert!(first.contains("= load %koven.container.t2, ptr"));
    assert!(first.contains("call void @koven.abort.report"));
    assert!(first.contains("unreachable"));
    let make_ir = first
        .split("@f0.make")
        .nth(1)
        .expect("make function must be rendered")
        .split("\n}")
        .next()
        .expect("make body must be rendered");
    assert!(!make_ir.contains(" = alloca "));
    assert!(!first.contains("invoke"));
}

#[test]
fn list_form_length_guard_prevents_invalid_header_lengths() {
    assert_eq!(max_logical_length(16), u16::MAX as u64);
    assert_eq!(max_logical_length(31), i32::MAX as u64);
    assert_eq!(max_logical_length(64), i32::MAX as u64);
    assert_eq!(
        checked_list_length(i32::MAX as usize, 64).expect("Int maximum fits"),
        i32::MAX as u64
    );
    assert!(checked_list_length(i32::MAX as usize + 1, 64).is_err());
    assert_eq!(
        checked_list_length(u16::MAX as usize, 16).expect("target maximum fits"),
        u16::MAX as u64
    );
    assert!(checked_list_length(u16::MAX as usize + 1, 16).is_err());
    assert_eq!(
        checked_list_length(0, 128).expect("wide target cannot overflow"),
        0
    );
}

#[test]
fn runtime_length_generation_calls_initializer_in_an_explicit_loop() {
    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("container-generate");
    let module = program.module_mut(module_id).expect("module must exist");
    let integer = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let list = module
        .add_sequential_container_type(SequentialContainerKind::List, integer)
        .expect("List<Int> must be valid");
    let (initializer, entry, parameters) =
        add_function(module, "identity", &[integer], vec![integer], &origin);
    ret(
        module
            .function_mut(initializer)
            .expect("initializer must exist"),
        entry,
        vec![parameters[0]],
        &origin,
    );
    let (make, entry, parameters) = add_function(module, "make", &[integer], vec![list], &origin);
    let function = module.function_mut(make).expect("make must exist");
    let owner = append_value(
        function,
        entry,
        Operation::ContainerGenerate {
            container: list,
            length: parameters[0],
            initializer,
            arguments: Vec::new(),
        },
        list,
        &origin,
    );
    ret(function, entry, vec![owner], &origin);

    let llvm = crate::test_support::without_abort_runtime(
        &render_verified_program(&program).expect("generated container LLVM must verify"),
    );
    assert!(llvm.contains("v1.loop:"));
    assert!(llvm.contains("v1.body:"));
    assert!(llvm.contains("v1.done:"));
    assert!(llvm.contains("call i32 @f0.identity"));
    assert!(llvm.contains("icmp slt i32 %v0, 0"));
    assert!(llvm.contains("zext i32 %v0 to i64"));
    assert_diagnostic!(!llvm.contains("icmp slt i64"), "size_t is unsigned: {llvm}");
    assert!(llvm.contains("icmp ult i64 %v1.index, %v1.size"));
    assert_eq!(llvm.matches("call ptr @malloc").count(), 1);
    assert!(!llvm.contains("landingpad"));
    assert!(!llvm.contains("resume"));
}

#[test]
fn zst_container_uses_aligned_sentinel_without_allocation_or_addressing() {
    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("container-zst");
    let module = program.module_mut(module_id).expect("module must exist");
    let empty = module
        .add_aggregate_type("Empty", Vec::new())
        .expect("empty aggregate must be valid");
    let list = module
        .add_sequential_container_type(SequentialContainerKind::List, empty)
        .expect("List<Empty> must be valid");
    let index_type = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let (make, entry, parameters) =
        add_function(module, "make", &[index_type], vec![list], &origin);
    let function = module.function_mut(make).expect("make must exist");
    let first = append_value(
        function,
        entry,
        Operation::AggregateConstruct {
            aggregate: empty,
            fields: Vec::new(),
        },
        empty,
        &origin,
    );
    let second = append_value(
        function,
        entry,
        Operation::AggregateConstruct {
            aggregate: empty,
            fields: Vec::new(),
        },
        empty,
        &origin,
    );
    let owner = append_value(
        function,
        entry,
        Operation::ContainerConstruct {
            container: list,
            elements: vec![first, second],
        },
        list,
        &origin,
    );
    let place = append_place(
        function,
        entry,
        Operation::ContainerElementPlace {
            owner: EntityId::Value(owner),
            index: parameters[0],
        },
        empty,
        &origin,
    );
    append_value(
        function,
        entry,
        Operation::Read {
            source: crate::ssa::model::PlaceAccess::Place(place),
        },
        empty,
        &origin,
    );
    ret(function, entry, vec![owner], &origin);

    let llvm = crate::test_support::without_abort_runtime(
        &render_verified_program(&program).expect("ZST container LLVM must verify"),
    );
    assert!(llvm.contains("@koven.zst.sentinel = private constant i8 0"));
    assert!(!llvm.contains("call ptr @malloc"));
    assert!(!llvm.contains("getelementptr"));
    assert!(!llvm.contains("store %koven.t0"));
    assert_diagnostic!(llvm.contains("icmp sge i32"), "{llvm}");
    // SPEC-0355: the bounds failure reports index and size before abort().
    assert_diagnostic!(
        llvm.contains("call void @koven.abort.report_index("),
        "{llvm}"
    );
}

#[test]
fn checked_element_place_aborts_before_address_formation() {
    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("container-index");
    let module = program.module_mut(module_id).expect("module must exist");
    let integer = module.intern_type(SsaTypeKind::Integer {
        bits: 64,
        signed: true,
    });
    let array = module
        .add_sequential_container_type(SequentialContainerKind::Array, integer)
        .expect("Array<Int> must be valid");
    let index = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let (read, entry, parameters) =
        add_function(module, "read", &[array, index], vec![array], &origin);
    let function = module.function_mut(read).expect("read must exist");
    let place = append_place(
        function,
        entry,
        Operation::ContainerElementPlace {
            owner: EntityId::Value(parameters[0]),
            index: parameters[1],
        },
        integer,
        &origin,
    );
    append_value(
        function,
        entry,
        Operation::Read {
            source: crate::ssa::model::PlaceAccess::Place(place),
        },
        integer,
        &origin,
    );
    ret(function, entry, vec![parameters[0]], &origin);

    let llvm = render_verified_program(&program).expect("checked index LLVM must verify");
    let negative = llvm.find("icmp slt i32 %v1, 0").expect("negative check");
    let upper = llvm.find("icmp sge i32 %v1").expect("upper-bound check");
    let branch = llvm.find("br i1 %p0.invalid").expect("abort branch");
    let convert = llvm
        .find("zext i32 %v1 to i64")
        .expect("checked target index");
    let gep = llvm.find("getelementptr i64").expect("element address");
    assert!(negative < upper && upper < branch && branch < convert && convert < gep);
    assert!(llvm.contains("call void @koven.abort.report"));
    assert!(!llvm.contains("call ptr @malloc"));
}

#[test]
fn replacement_commits_new_owner_before_dropping_the_old_element() {
    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("container-replace");
    let module = program.module_mut(module_id).expect("module must exist");
    let integer = module.intern_type(SsaTypeKind::Integer {
        bits: 64,
        signed: true,
    });
    let payload = module
        .add_aggregate_type("Resource.payload", vec![integer])
        .expect("payload must be valid");
    let resource = module
        .declare_heap_owner("Resource")
        .expect("owner declaration must be valid");
    module
        .define_heap_owner(resource, payload)
        .expect("owner definition must be valid");
    let array = module
        .add_sequential_container_type(SequentialContainerKind::Array, resource)
        .expect("Array<Resource> must be valid");
    let index = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let (replace, entry, parameters) = add_function(
        module,
        "replace",
        &[array, resource, index],
        vec![array],
        &origin,
    );
    let function = module.function_mut(replace).expect("replace must exist");
    function
        .append_instruction(
            entry,
            Operation::ContainerReplace {
                owner: parameters[0],
                index: parameters[2],
                value: parameters[1],
            },
            Vec::new(),
            origin.clone(),
        )
        .expect("replace must append");
    ret(function, entry, vec![parameters[0]], &origin);

    let llvm = render_verified_program(&program).expect("replacement LLVM must verify");
    let body = llvm
        .split("define internal %koven.container.t3 @f0.replace")
        .nth(1)
        .expect("replace body")
        .split("}\n")
        .next()
        .expect("replace body end");
    let load = body.find("load ptr").expect("old owner load");
    let store = body.find("store ptr %v1").expect("new owner store");
    let drop = body
        .find("call void @koven.drop.t2")
        .expect("old owner drop");
    assert!(load < store && store < drop);
}

#[test]
fn container_drop_walks_move_only_elements_in_reverse_and_frees_once() {
    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("container-drop");
    let module = program.module_mut(module_id).expect("module must exist");
    let integer = module.intern_type(SsaTypeKind::Integer {
        bits: 64,
        signed: true,
    });
    let payload = module
        .add_aggregate_type("Resource.payload", vec![integer])
        .expect("payload must be valid");
    let resource = module
        .declare_heap_owner("Resource")
        .expect("owner declaration must be valid");
    module
        .define_heap_owner(resource, payload)
        .expect("owner definition must be valid");
    let list = module
        .add_sequential_container_type(SequentialContainerKind::List, resource)
        .expect("List<Resource> must be valid");
    let (drop_list, entry, parameters) =
        add_function(module, "drop_list", &[list], Vec::new(), &origin);
    let function = module
        .function_mut(drop_list)
        .expect("drop_list must exist");
    function
        .append_instruction(
            entry,
            Operation::Drop {
                owner: parameters[0],
            },
            Vec::new(),
            origin.clone(),
        )
        .expect("drop must append");
    ret(function, entry, Vec::new(), &origin);

    let llvm = render_verified_program(&program).expect("container drop LLVM must verify");
    let helper = llvm
        .split("define internal void @koven.drop.t3")
        .nth(1)
        .expect("container drop helper")
        .split("}\n")
        .next()
        .expect("container drop helper end");
    assert!(helper.contains("drop.loop:"));
    assert!(helper.contains("%drop.index = sub i64 %remaining, 1"));
    assert!(helper.contains("getelementptr ptr"));
    assert!(helper.contains("call void @koven.drop.t2"));
    assert!(helper.contains("icmp ne i64 %length, 0"));
    assert_eq!(helper.matches("call void @free").count(), 1);
}

#[test]
fn copyable_element_drop_skips_element_loop_but_releases_non_empty_buffer() {
    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("copyable-container-drop");
    let module = program.module_mut(module_id).expect("module must exist");
    let integer = module.intern_type(SsaTypeKind::Integer {
        bits: 64,
        signed: true,
    });
    let list = module
        .add_sequential_container_type(SequentialContainerKind::List, integer)
        .expect("List<Int> must be valid");
    let (drop_list, entry, parameters) =
        add_function(module, "drop_list", &[list], Vec::new(), &origin);
    let function = module
        .function_mut(drop_list)
        .expect("drop_list must exist");
    function
        .append_instruction(
            entry,
            Operation::Drop {
                owner: parameters[0],
            },
            Vec::new(),
            origin.clone(),
        )
        .expect("drop must append");
    ret(function, entry, Vec::new(), &origin);

    let llvm = render_verified_program(&program).expect("copyable drop LLVM must verify");
    let helper = llvm
        .split("define internal void @koven.drop.t1")
        .nth(1)
        .expect("container drop helper")
        .split("}\n")
        .next()
        .expect("container drop helper end");
    assert!(!helper.contains("drop.loop:"));
    assert_eq!(helper.matches("call void @free").count(), 1);
}

/// 清空后的可变列表长度为零但仍持有缓冲区，释放判断必须看容量。
#[test]
fn mutable_list_drop_releases_by_capacity_instead_of_length() {
    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("copyable-container-drop");
    let module = program.module_mut(module_id).expect("module must exist");
    let integer = module.intern_type(SsaTypeKind::Integer {
        bits: 64,
        signed: true,
    });
    let list = module
        .add_sequential_container_type(SequentialContainerKind::MutableList, integer)
        .expect("MutableList<Int> must be valid");
    let (drop_list, entry, parameters) =
        add_function(module, "drop_list", &[list], Vec::new(), &origin);
    let function = module
        .function_mut(drop_list)
        .expect("drop_list must exist");
    function
        .append_instruction(
            entry,
            Operation::Drop {
                owner: parameters[0],
            },
            Vec::new(),
            origin.clone(),
        )
        .expect("drop must append");
    ret(function, entry, Vec::new(), &origin);

    let llvm = render_verified_program(&program).expect("copyable drop LLVM must verify");
    let helper = llvm
        .split("define internal void @koven.drop.t1")
        .nth(1)
        .expect("container drop helper")
        .split("}\n")
        .next()
        .expect("container drop helper end");
    assert!(helper.contains("icmp ne i64 %capacity, 0"), "{helper}");
    assert!(!helper.contains("icmp ne i64 %length, 0"), "{helper}");
    assert_eq!(helper.matches("call void @free").count(), 1);
}

#[test]
fn move_only_zst_drop_preserves_logical_count_without_address_or_free() {
    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("zst-container-drop");
    let module = program.module_mut(module_id).expect("module must exist");
    let token = module.intern_type(SsaTypeKind::ZeroSized {
        name: "Token".to_owned(),
        ownership: Ownership::MoveOnly,
    });
    let list = module
        .add_sequential_container_type(SequentialContainerKind::List, token)
        .expect("List<Token> must be valid");
    let (drop_list, entry, parameters) =
        add_function(module, "drop_list", &[list], Vec::new(), &origin);
    let function = module
        .function_mut(drop_list)
        .expect("drop_list must exist");
    function
        .append_instruction(
            entry,
            Operation::Drop {
                owner: parameters[0],
            },
            Vec::new(),
            origin.clone(),
        )
        .expect("drop must append");
    ret(function, entry, Vec::new(), &origin);

    let llvm = render_verified_program(&program).expect("MoveOnly ZST drop LLVM must verify");
    let helper = llvm
        .split("define internal void @koven.drop.t1")
        .nth(1)
        .expect("container drop helper")
        .split("}\n")
        .next()
        .expect("container drop helper end");
    assert!(llvm.contains("%koven.zst.t0 = type {}"));
    assert!(helper.contains("drop.loop:"));
    assert!(helper.contains("call void @koven.drop.t0(%koven.zst.t0 zeroinitializer)"));
    assert!(!helper.contains("getelementptr"));
    assert!(!helper.contains("load %koven.zst.t0"));
    assert!(!helper.contains("call void @free"));
}

pub(crate) mod entry_tests {
    use crate::test_support::diagnostics::assert_diagnostic;
    use lang_frontend::source::SourceMap;

    use crate::ssa::model::{
        EntityType, LoanKind, Origin, Program, SequentialContainerKind, SsaTypeKind, TerminatorKind,
    };

    use super::super::{
        LlvmAdapterError, entry::NativeEntryPlan, render_verified_program,
        render_verified_program_with_entry, render_verified_program_with_entry_plan,
    };

    fn origin() -> Origin {
        let mut sources = SourceMap::default();
        let source = sources
            .add_source("entry.ko", "fun app() {}")
            .expect("source");
        Origin::Source(sources.span(source, 0, 3).expect("span"))
    }

    #[test]
    fn explicit_unit_entry_generates_one_c_main_wrapper() {
        let origin = origin();
        let mut program = Program::default();
        let module_id = program.add_module("entry");
        let module = program.module_mut(module_id).expect("module");
        let entry = module
            .add_function("app", vec![], origin.clone())
            .expect("function");
        let block = module
            .function_mut(entry)
            .expect("function")
            .add_block(vec![], origin.clone())
            .expect("block");
        module
            .function_mut(entry)
            .expect("function")
            .set_terminator(block, TerminatorKind::Return { values: vec![] }, origin)
            .expect("return");

        let ordinary = render_verified_program(&program).expect("ordinary module");
        assert!(!ordinary.contains("@main"));
        let llvm =
            render_verified_program_with_entry(&program, entry).expect("native entry module");
        assert_eq!(llvm.matches("define i32 @main()").count(), 1);
        assert!(llvm.contains("define internal void @f0.app()"));
        assert!(llvm.contains("call void @f0.app()"));
        assert!(llvm.contains("ret i32 0"));
    }

    #[test]
    fn native_entry_rejects_parameters_and_non_unit_return_before_wrapper() {
        let origin = origin();
        let mut parameterized = Program::default();
        let module_id = parameterized.add_module("parameterized");
        let module = parameterized.module_mut(module_id).expect("module");
        let integer = module.intern_type(SsaTypeKind::Integer {
            bits: 64,
            signed: true,
        });
        let entry = module
            .add_function("app", vec![], origin.clone())
            .expect("function");
        let block = module
            .function_mut(entry)
            .expect("function")
            .add_block(vec![EntityType::Value(integer)], origin.clone())
            .expect("block");
        module
            .function_mut(entry)
            .expect("function")
            .set_terminator(block, TerminatorKind::Abort, origin.clone())
            .expect("abort");
        assert!(matches!(
            render_verified_program_with_entry(&parameterized, entry),
            Err(LlvmAdapterError::InvalidEntry(message)) if message.contains("parameters")
        ));

        let mut returning = Program::default();
        let module_id = returning.add_module("returning");
        let module = returning.module_mut(module_id).expect("module");
        let integer = module.intern_type(SsaTypeKind::Integer {
            bits: 64,
            signed: true,
        });
        let entry = module
            .add_function("app", vec![integer], origin.clone())
            .expect("function");
        let block = module
            .function_mut(entry)
            .expect("function")
            .add_block(vec![], origin.clone())
            .expect("block");
        module
            .function_mut(entry)
            .expect("function")
            .set_terminator(block, TerminatorKind::Abort, origin)
            .expect("abort");
        assert!(matches!(
            render_verified_program_with_entry(&returning, entry),
            // 无结果计划的入口必须返回 Unit；带 Result 的入口另由 wrapper plan 声明载体。
            Err(LlvmAdapterError::InvalidEntry(message)) if message.contains("return type")
        ));
    }

    #[test]
    fn borrowed_arguments_plan_builds_checked_argv_owner_wrapper() {
        let origin = origin();
        let mut program = Program::default();
        let module_id = program.add_module("entry");
        let module = program.module_mut(module_id).expect("module");
        let string = module.add_string_owner_type();
        let arguments = module
            .add_sequential_container_type(SequentialContainerKind::Array, string)
            .expect("Array<String>");
        let entry = module
            .add_function("app", vec![], origin.clone())
            .expect("function");
        let block = module
            .function_mut(entry)
            .expect("function")
            .add_block(
                vec![EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: arguments,
                }],
                origin.clone(),
            )
            .expect("block");
        module
            .function_mut(entry)
            .expect("function")
            .set_terminator(block, TerminatorKind::Return { values: vec![] }, origin)
            .expect("return");

        let llvm = render_verified_program_with_entry_plan(
            &program,
            NativeEntryPlan::BorrowedArguments {
                function: entry,
                arguments,
                string,
            },
        )
        .expect("verified borrowed argv plan");
        assert_diagnostic!(llvm.contains("define i32 @main(i32 %0, ptr %1)"), "{llvm}");
        assert_diagnostic!(llvm.contains("@koven.utf8.error_offset"), "{llvm}");
        assert_diagnostic!(llvm.contains("argv.preflight"), "{llvm}");
        assert_diagnostic!(llvm.contains("argv.construct"), "{llvm}");
        assert_diagnostic!(
            llvm.contains(
                "%argv.length_exceeded = icmp ugt i64 %argv.preflight.length, 2147483647"
            ),
            "argv must enforce the language limit: {llvm}"
        );
        assert_diagnostic!(
        llvm.contains(
            "br i1 %argv.length_exceeded, label %argv.invalid, label %argv.preflight.length_valid"
        ),
        "oversize argv must return failure before UTF-8 reads or owner construction: {llvm}"
    );
        assert_diagnostic!(llvm.contains("call void @f0.app(ptr"), "{llvm}");
        assert_diagnostic!(llvm.contains("call void @koven.drop.t"), "{llvm}");
        assert_diagnostic!(
            llvm.contains(
                "br i1 %argv.preflight.remains, label %argv.preflight.body, label %argv.allocate"
            ),
            "allocation must be reachable only after the full preflight loop: {llvm}"
        );
        let main = llvm.split("define i32 @main").nth(1).expect("main body");
        let before_allocate = main
            .split("argv.allocate:")
            .next()
            .expect("pre-allocation CFG");
        assert!(
            !before_allocate.contains("call ptr @malloc"),
            "pre-allocation CFG must not allocate: {before_allocate}"
        );
        let allocation = main.find("call ptr @malloc").expect("owner allocation");
        let owner_store = main
            .find("argv.owner.with_buffer")
            .expect("Array owner store");
        assert!(
            allocation < owner_store,
            "Array owner exists only after allocation"
        );
    }

    #[test]
    fn borrowed_arguments_plan_rejects_wrong_mode_kind_and_string_identity() {
        let origin = origin();
        let mut program = Program::default();
        let module_id = program.add_module("entry");
        let module = program.module_mut(module_id).expect("module");
        let string = module.add_string_owner_type();
        let array = module
            .add_sequential_container_type(SequentialContainerKind::Array, string)
            .expect("Array<String>");
        let list = module
            .add_sequential_container_type(SequentialContainerKind::List, string)
            .expect("List<String>");
        let integer = module.intern_type(SsaTypeKind::Integer {
            bits: 64,
            signed: true,
        });
        let entry = module
            .add_function("app", vec![], origin.clone())
            .expect("function");
        let block = module
            .function_mut(entry)
            .expect("function")
            .add_block(vec![EntityType::Value(array)], origin.clone())
            .expect("block");
        module
            .function_mut(entry)
            .expect("function")
            .set_terminator(block, TerminatorKind::Abort, origin)
            .expect("abort");

        for plan in [
            NativeEntryPlan::BorrowedArguments {
                function: entry,
                arguments: array,
                string,
            },
            NativeEntryPlan::BorrowedArguments {
                function: entry,
                arguments: list,
                string,
            },
            NativeEntryPlan::BorrowedArguments {
                function: entry,
                arguments: array,
                string: integer,
            },
        ] {
            assert!(matches!(
                render_verified_program_with_entry_plan(&program, plan),
                Err(LlvmAdapterError::InvalidEntry(message)) if message.contains("Array<String>")
            ));
        }
    }
}

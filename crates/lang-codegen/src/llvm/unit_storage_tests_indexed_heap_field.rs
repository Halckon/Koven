//! Indexed heap field coverage, using the parent module fixtures.
use super::*;

fn indexed_copy_field_probe(
    index: i128,
    drop_before_loan_end: bool,
) -> (SourceMap, Program, crate::ssa::model::FunctionId) {
    use crate::ssa::model::{ComparisonOperator, Edge, LoanKind, ScalarConstant};

    let mut sources = SourceMap::default();
    let source = sources
        .add_source("indexed-copy-field.ko", "fun app(): Unit {}")
        .unwrap();
    let origin = Origin::Source(sources.span(source, 0, 3).unwrap());
    let mut program = Program::default();
    let module_id = program.add_module("indexed-copy-field");
    let module = program.module_mut(module_id).unwrap();
    let integer = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let boolean = module.intern_type(SsaTypeKind::Boolean);
    let holder = module.declare_heap_owner("Holder").unwrap();
    let payload_ty = module
        .add_aggregate_type("Holder.fields", vec![integer])
        .unwrap();
    module.define_heap_owner(holder, payload_ty).unwrap();
    let list = module
        .add_sequential_container_type(SequentialContainerKind::List, holder)
        .unwrap();
    let holder_loan = EntityType::Loan {
        kind: LoanKind::Shared,
        target: holder,
    };
    // Observe actual element destruction with a test-only deinit, not a marker
    // adjacent to Drop that could conceal a missing destructor.
    let deinit = module
        .add_instance_function("Holder.deinit", holder_loan, vec![], origin.clone())
        .unwrap();
    let body = module.function_mut(deinit).unwrap();
    let block = body.add_block(vec![holder_loan], origin.clone()).unwrap();
    no_results(
        body,
        block,
        Operation::PrintLiteral {
            bytes: b"deinit\n".to_vec(),
        },
        &origin,
    );
    return_void(body, block, &origin);
    module.set_deinit(holder, deinit).unwrap();

    let read = module
        .add_function("read_field", vec![integer], origin.clone())
        .unwrap();
    let body = module.function_mut(read).unwrap();
    let block = body
        .add_block(
            vec![EntityType::Value(list), EntityType::Value(integer)],
            origin.clone(),
        )
        .unwrap();
    let parameters = &body.block(block).unwrap().parameters;
    let (EntityId::Value(owner), EntityId::Value(dynamic_index)) = (parameters[0], parameters[1])
    else {
        panic!("owned list and Int ABI");
    };
    let (_, results) = body
        .append_instruction(
            block,
            Operation::ContainerElementPlace {
                owner: EntityId::Value(owner),
                index: dynamic_index,
            },
            vec![EntityType::Place(holder)],
            origin.clone(),
        )
        .unwrap();
    let [EntityId::Place(place)] = results.as_slice() else {
        panic!("checked element place");
    };
    let (_, results) = body
        .append_instruction(
            block,
            Operation::BorrowBegin {
                place: *place,
                kind: LoanKind::Shared,
            },
            vec![holder_loan],
            origin.clone(),
        )
        .unwrap();
    let [EntityId::Loan(loan)] = results.as_slice() else {
        panic!("loan of actual element");
    };
    let field = append_value(
        body,
        block,
        Operation::HeapFieldRead {
            receiver: *loan,
            field: 0,
        },
        integer,
        &origin,
    );
    no_results(
        body,
        block,
        Operation::PrintLiteral {
            bytes: b"read\n".to_vec(),
        },
        &origin,
    );
    if drop_before_loan_end {
        no_results(body, block, Operation::Drop { owner }, &origin);
        no_results(body, block, Operation::BorrowEnd { loan: *loan }, &origin);
    } else {
        no_results(body, block, Operation::BorrowEnd { loan: *loan }, &origin);
        no_results(body, block, Operation::Drop { owner }, &origin);
    }
    body.set_terminator(
        block,
        TerminatorKind::Return {
            values: vec![field],
        },
        origin.clone(),
    )
    .unwrap();

    let app = module.add_function("app", vec![], origin.clone()).unwrap();
    let body = module.function_mut(app).unwrap();
    let block = body.add_block(vec![], origin.clone()).unwrap();
    let pass = body.add_block(vec![], origin.clone()).unwrap();
    let fail = body.add_block(vec![], origin.clone()).unwrap();
    let elements = [17, 41].map(|n| {
        let n = append_value(
            body,
            block,
            Operation::Constant(ScalarConstant::Integer(n)),
            integer,
            &origin,
        );
        let payload = append_value(
            body,
            block,
            Operation::AggregateConstruct {
                aggregate: payload_ty,
                fields: vec![n],
            },
            payload_ty,
            &origin,
        );
        append_value(
            body,
            block,
            Operation::HeapAllocate {
                owner: holder,
                payload,
            },
            holder,
            &origin,
        )
    });
    let owner = append_value(
        body,
        block,
        Operation::ContainerConstruct {
            container: list,
            elements: elements.to_vec(),
        },
        list,
        &origin,
    );
    let subscript = append_value(
        body,
        block,
        Operation::Constant(ScalarConstant::Integer(index)),
        integer,
        &origin,
    );
    let field = append_value(
        body,
        block,
        Operation::DirectCall {
            callee: read,
            receiver: None,
            arguments: vec![EntityId::Value(owner), EntityId::Value(subscript)],
        },
        integer,
        &origin,
    );
    let expected = append_value(
        body,
        block,
        Operation::Constant(ScalarConstant::Integer(if index == 0 { 17 } else { 41 })),
        integer,
        &origin,
    );
    let matches = append_value(
        body,
        block,
        Operation::Compare {
            operator: ComparisonOperator::Equal,
            left: field,
            right: expected,
        },
        boolean,
        &origin,
    );
    body.set_terminator(
        block,
        TerminatorKind::Conditional {
            condition: matches,
            when_true: Edge {
                target: pass,
                arguments: vec![],
            },
            when_false: Edge {
                target: fail,
                arguments: vec![],
            },
        },
        origin.clone(),
    )
    .unwrap();
    no_results(
        body,
        pass,
        Operation::PrintLiteral {
            bytes: b"selected\n".to_vec(),
        },
        &origin,
    );
    return_void(body, pass, &origin);
    body.set_terminator(fail, TerminatorKind::Abort, origin)
        .unwrap();
    (sources, program, app)
}

#[test]
fn checked_indexed_heap_field_copy_reads_before_dropping_list_and_aborts_without_cleanup() {
    use std::{fs, os::unix::process::ExitStatusExt, path::PathBuf, process::Command};

    struct Directory(PathBuf);
    impl Drop for Directory {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).expect("remove owned fixture directory");
        }
    }
    let path =
        std::env::temp_dir().join(format!("koven-indexed-copy-field-{}", std::process::id()));
    fs::create_dir(&path).expect("create fixture directory");
    let directory = Directory(path);
    let (_, invalid, _) = indexed_copy_field_probe(1, true);
    assert!(
        verify_program(&invalid).is_err(),
        "cannot drop root while child loan is live"
    );

    for (label, index, valid) in [
        ("first", 0, true),
        ("second", 1, true),
        ("negative", -1, false),
        ("at_length", 2, false),
    ] {
        let (sources, program, entry) = indexed_copy_field_probe(index, false);
        verify_program(&program).expect("real checked element field SSA");
        if index == 0 {
            let llvm = render_verified_program(&program).expect("verified LLVM");
            let read = function_body(&llvm, "@f1.read_field(");
            let (before, success) = read.split_once("p0.valid:").expect("checked success");
            assert!(
                before.contains("icmp slt i32") && before.contains("icmp sge i32"),
                "{read}"
            );
            assert!(!before.contains(".field.handle"), "{before}");
            assert_eq!(
                success.matches(".field.handle = load ptr").count(),
                1,
                "{success}"
            );
            assert!(success.contains("ret i32"), "{success}");
        }
        let object = directory.0.join(format!("{label}.o"));
        let executable = directory.0.join(label);
        super::super::emit_verified_object(&program, &sources, entry, &object)
            .expect("native object");
        let link = Command::new(crate::test_support::clang())
            .arg(&object)
            .arg("-o")
            .arg(&executable)
            .output()
            .expect("clang");
        assert!(link.status.success(), "{label}: {link:?}");
        let run = Command::new(&executable)
            .current_dir(&directory.0)
            .output()
            .expect("native probe");
        if valid {
            assert!(run.status.success(), "{label}: {run:?}");
            assert_eq!(run.stdout, b"read\ndeinit\ndeinit\nselected\n", "{label}");
            assert!(run.stderr.is_empty(), "{label}: {run:?}");
        } else {
            assert_eq!(run.status.signal(), Some(6), "{label}: {run:?}");
            assert!(
                run.stdout.is_empty(),
                "field read and real deinit must not run: {label}: {run:?}"
            );
            assert!(run.stderr.starts_with(b"abort: index "), "{label}: {run:?}");
        }
    }
}

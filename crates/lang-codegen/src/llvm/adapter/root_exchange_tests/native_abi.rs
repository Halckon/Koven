//! Physical ABI assertions for ordinary calls and borrowed carriers.

use super::*;

#[test]
fn internal_abi_plan_keeps_direct_entry_and_call_result_in_sync() {
    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("internal_abi_plan");
    let module = program.module_mut(module_id).expect("module");
    let int = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let sink = module
        .add_function("sink", vec![], origin.clone())
        .expect("sink");
    let identity = module
        .add_function("identity", vec![int], origin.clone())
        .expect("identity");
    let caller = module
        .add_function("caller", vec![int], origin.clone())
        .expect("caller");

    for id in [sink, identity, caller] {
        let function = module.function_mut(id).expect("function");
        let entry = function
            .add_block(vec![EntityType::Value(int)], origin.clone())
            .expect("entry");
        let input = function.block(entry).expect("entry").parameters[0];
        let values = if id == sink {
            vec![]
        } else if id == identity {
            vec![value(input)]
        } else {
            append(
                function,
                entry,
                Operation::DirectCall {
                    callee: sink,
                    receiver: None,
                    arguments: vec![input],
                },
                vec![],
                &origin,
            );
            let result = append(
                function,
                entry,
                Operation::DirectCall {
                    callee: identity,
                    receiver: None,
                    arguments: vec![input],
                },
                vec![EntityType::Value(int)],
                &origin,
            );
            vec![value(result[0])]
        };
        function
            .set_terminator(entry, TerminatorKind::Return { values }, origin.clone())
            .expect("return");
    }

    let ir = render_verified_program(&program, None).expect("verified LLVM");
    for needle in [
        "define internal void @f0.sink(i32 %v0)",
        "define internal i32 @f1.identity(i32 %v0)",
        "define internal i32 @f2.caller(i32 %v0)",
        "call void @f0.sink(i32 %v0)",
        "%v1 = call i32 @f1.identity(i32 %v0)",
        "ret i32 %v1",
    ] {
        assert_diagnostic!(ir.contains(needle), "missing {needle}: {ir}");
    }
}

#[test]
fn koven_native_boundary_materializes_a_mixed_parameter_and_borrow_result() {
    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("mixed_abi");
    let module = program.module_mut(module_id).expect("module");
    let int = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let string = module.intern_type(SsaTypeKind::StringOwner);
    let shared = EntityType::Loan {
        kind: LoanKind::Shared,
        target: string,
    };
    let parameters = vec![EntityType::Value(int), shared];
    let view = module
        .add_function("view", vec![string], origin.clone())
        .expect("view");
    let function = module.function_mut(view).expect("view");
    function.borrow_return = Some(1);
    let entry = function
        .add_block(parameters.clone(), origin.clone())
        .expect("entry");
    let EntityId::Loan(loan) = function.blocks[0].parameters[1] else {
        panic!("shared input");
    };
    function
        .set_terminator(entry, TerminatorKind::BorrowReturn { loan }, origin.clone())
        .expect("return");

    let caller = module
        .add_function("caller", vec![], origin.clone())
        .expect("caller");
    let function = module.function_mut(caller).expect("caller");
    let entry = function
        .add_block(parameters, origin.clone())
        .expect("entry");
    let arguments = function.blocks[0].parameters.clone();
    let EntityId::Loan(source) = arguments[1] else {
        panic!("shared input");
    };
    let EntityId::Loan(result) = append(
        function,
        entry,
        Operation::BorrowCall {
            callee: view,
            arguments,
            source,
        },
        vec![shared],
        &origin,
    )[0] else {
        panic!("borrow result");
    };
    append(
        function,
        entry,
        Operation::BorrowEnd { loan: result },
        vec![],
        &origin,
    );
    function
        .set_terminator(entry, TerminatorKind::Return { values: vec![] }, origin)
        .expect("return");

    let ir = render_verified_program(&program, None).expect("verified mixed ABI LLVM");
    for needle in [
        "define internal ptr @f0.view(i32 %v0, ptr %l0)",
        "ret ptr %l0",
        "define internal void @f1.caller(i32 %v0, ptr %l0)",
        "call ptr @f0.view(i32 %v0, ptr %l0)",
    ] {
        assert_diagnostic!(ir.contains(needle), "missing {needle}: {ir}");
    }
}

#[test]
fn callsite_plan_does_not_conflate_identical_pointer_signatures_with_distinct_sources() {
    use crate::abi::{CallAbiError, CallSitePlan, FnAbiPlan};

    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("borrow_source_abi");
    let module = program.module_mut(module_id).expect("module");
    let string = module.intern_type(SsaTypeKind::StringOwner);
    let shared = EntityType::Loan {
        kind: LoanKind::Shared,
        target: string,
    };
    let mut views = Vec::new();
    for (index, name) in ["first", "second"].into_iter().enumerate() {
        let view = module
            .add_function(name, vec![string], origin.clone())
            .expect("view");
        let function = module.function_mut(view).expect("view");
        function.borrow_return = Some(index);
        let entry = function
            .add_block(vec![shared; 2], origin.clone())
            .expect("entry");
        let EntityId::Loan(loan) = function.blocks[0].parameters[index] else {
            panic!("borrow formal");
        };
        function
            .set_terminator(entry, TerminatorKind::BorrowReturn { loan }, origin.clone())
            .expect("return");
        views.push(view);
    }
    let caller = module
        .add_function("caller", vec![], origin.clone())
        .expect("caller");
    let function = module.function_mut(caller).expect("caller");
    let entry = function
        .add_block(vec![shared; 2], origin.clone())
        .expect("entry");
    let arguments = function.blocks[0].parameters.clone();
    let [EntityId::Loan(first), EntityId::Loan(second)] = arguments.as_slice() else {
        panic!("source loans");
    };
    for (&callee, &source) in views.iter().zip([first, second]) {
        let EntityId::Loan(result) = append(
            function,
            entry,
            Operation::BorrowCall {
                callee,
                arguments: arguments.clone(),
                source,
            },
            vec![shared],
            &origin,
        )[0] else {
            panic!("loan result");
        };
        append(
            function,
            entry,
            Operation::BorrowEnd { loan: result },
            vec![],
            &origin,
        );
    }
    function
        .set_terminator(entry, TerminatorKind::Return { values: vec![] }, origin)
        .expect("return");

    let second_plan = FnAbiPlan::koven_native(module, module.function(views[1]).expect("second"))
        .ok()
        .expect("boundary");
    let EntityId::Loan(second_result) =
        module.function(caller).expect("caller").instructions[2].results[0]
    else {
        panic!("second actual result");
    };
    assert_diagnostic!(
        matches!(
            CallSitePlan::borrow(&second_plan, &arguments, *first, second_result),
            Err(CallAbiError::BorrowSource)
        ),
        "same physical pointer type is not a proof of source"
    );

    let ir = render_verified_program(&program, None).expect("verified borrow-source LLVM");
    for needle in [
        "define internal ptr @f0.first(ptr %l0, ptr %l1)",
        "define internal ptr @f1.second(ptr %l0, ptr %l1)",
        "call ptr @f0.first(ptr %l0, ptr %l1)",
        "call ptr @f1.second(ptr %l0, ptr %l1)",
    ] {
        assert_diagnostic!(ir.contains(needle), "missing {needle}: {ir}");
    }
    for (name, source) in [("f0.first", "%l0"), ("f1.second", "%l1")] {
        let body = ir
            .split_once(&format!("@{name}("))
            .and_then(|(_, tail)| tail.split_once("\n}"))
            .expect("view body")
            .0;
        assert_diagnostic!(
            body.contains(&format!("ret ptr {source}")),
            "{name}: {body}"
        );
    }
}

#[test]
fn range_carrier_boundary_keeps_inline_return_and_exact_protecting_source() {
    use crate::abi::{CallAbiError, CallSitePlan, FnAbiPlan};
    use crate::ssa::model::ScalarConstant;

    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("range_abi");
    let module = program.module_mut(module_id).expect("module");
    let int = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let list = module
        .add_sequential_container_type(SequentialContainerKind::List, int)
        .expect("list");
    let range = module.intern_type(SsaTypeKind::RangeView { source: list });
    let shared = EntityType::Loan {
        kind: LoanKind::Shared,
        target: list,
    };
    let carrier = module
        .add_function("carrier", vec![range], origin.clone())
        .expect("carrier");
    let forward = module
        .add_function("forward", vec![range], origin.clone())
        .expect("forward");
    for role in [carrier, forward] {
        let function = module.function_mut(role).expect("function");
        function.carrier_return = Some(1);
        let entry = function
            .add_block(vec![shared; 2], origin.clone())
            .expect("entry");
        let arguments = function.blocks[0].parameters.clone();
        let EntityId::Loan(source) = arguments[1] else {
            panic!("source loan")
        };
        let operation = if role == carrier {
            let bound = value(
                append(
                    function,
                    entry,
                    Operation::Constant(ScalarConstant::Integer(0)),
                    vec![EntityType::Value(int)],
                    &origin,
                )[0],
            );
            Operation::RangeConstruct {
                view: range,
                source,
                begin: bound,
                end: bound,
            }
        } else {
            Operation::RangeCall {
                callee: carrier,
                arguments,
                source,
            }
        };
        let results = append(
            function,
            entry,
            operation,
            vec![EntityType::Value(range), shared],
            &origin,
        );
        let [EntityId::Value(view), EntityId::Loan(source)] = results.as_slice() else {
            panic!("range and protecting result loan");
        };
        function
            .set_terminator(
                entry,
                TerminatorKind::RangeReturn {
                    view: *view,
                    source: *source,
                },
                origin.clone(),
            )
            .expect("return");
    }
    let plan = FnAbiPlan::koven_native(module, module.function(carrier).expect("carrier"))
        .ok()
        .expect("ABI");
    let call = &module.function(forward).expect("forward").instructions[0];
    let Operation::RangeCall { arguments, .. } = &call.operation else {
        panic!("range call")
    };
    let EntityId::Loan(wrong_source) = arguments[0] else {
        panic!("alternative loan")
    };
    let view = value(call.results[0]);
    assert_diagnostic!(
        matches!(
            CallSitePlan::range(&plan, arguments, wrong_source, view),
            Err(CallAbiError::BorrowSource)
        ),
        "identical pointer slot cannot replace the range source"
    );
    assert_diagnostic!(
        plan.bind_return(&TerminatorKind::Return { values: vec![view] })
            .is_none(),
        "raw Value return cannot replace the carrier return"
    );

    let ir = render_verified_program(&program, None).expect("verified carrier/forward LLVM");
    let (signature, forward_body) = ir
        .lines()
        .find_map(|line| {
            line.strip_prefix("define internal ")?
                .split_once(" @f1.forward(")
        })
        .expect("forward declaration");
    assert_diagnostic!(
        signature.starts_with('%') || signature.starts_with('{'),
        "expected inline struct, not ptr: {signature}"
    );
    assert_diagnostic!(
        forward_body.starts_with("ptr %l0, ptr %l1)"),
        "{forward_body}"
    );
    for needle in [
        format!("define internal {signature} @f0.carrier(ptr %l0, ptr %l1)"),
        format!("call {signature} @f0.carrier(ptr %l0, ptr %l1)"),
        format!("ret {signature} %v{}", view.index()),
    ] {
        assert_diagnostic!(ir.contains(&needle), "missing {needle}: {ir}");
    }
}

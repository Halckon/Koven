//! Real Rust Book relay: the indexed endpoint is borrowed, never moved out.
use super::*;
use crate::ssa::{
    model::{
        BlockId, EntityId, Function, Instruction, LoanKind, Module, Operation, Origin,
        ScalarConstant, SequentialContainerKind, SsaTypeKind, TerminatorKind,
    },
    refine_subset_tests::from_same_producer,
};
use lang_frontend::{
    ownership_checking::{
        ElementIndexIdentity, UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget,
    },
    type_checking::{IntrinsicCallable, UnitCallReceiverOrigin},
};
use std::collections::BTreeSet;

const ORIGINAL: &str = include_str!("indexed_sender_direct.ko.in");
const HELPER: &str = include_str!("indexed_sender_alternative.ko.in");
const CONCURRENT: &str = include_str!("../../../../../lang-std/koven/concurrent/concurrent.ko");
const CONCURRENT_PATH: &str = "koven/concurrent/concurrent.ko";

#[test]
fn exact_indexed_sender_lends_existing_element_and_retires_owner() {
    assert_eq!(ORIGINAL.len(), 247);
    assert_eq!(HELPER.len(), 304);
    for (root, path, text) in [
        ("single", "main.ko", ORIGINAL.to_owned()),
        ("src", "app/Main.ko", format!("package app\n{ORIGINAL}")),
    ] {
        let mut sources = SourceMap::new();
        let (id, file) = parsed(&mut sources, path, &text);
        let (std_id, std_file) = parsed(&mut sources, CONCURRENT_PATH, CONCURRENT);
        let inputs = [
            SourceUnitInput::new(root, path, id, &file),
            SourceUnitInput::new("koven-std", CONCURRENT_PATH, std_id, &std_file),
        ];
        let (mut name_env, mut type_env) = standard_environments();
        name_env
            .authorize_concurrent_source(&sources, std_id)
            .unwrap();
        type_env
            .authorize_concurrent_source(&sources, std_id)
            .unwrap();
        let (names, typed, owned) = analyze(&sources, &inputs, &name_env, &type_env);
        let [send] = typed
            .types()
            .calls()
            .iter()
            .filter(|call| call.channel_primitive() == Some(IntrinsicCallable::ChannelSend))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one real channel send");
        };
        let UnitCallReceiverOrigin::Expression(receiver) = send.receiver().unwrap().origin() else {
            panic!("explicit projected receiver");
        };
        let nodes = file.ast().expressions();
        let receiver_span = nodes.get(receiver.expression()).unwrap().span();
        assert_eq!(sources.slice(receiver_span), Ok("queues[0]"));
        let receiver_fact = owned.ownership().receiver_fact(send.expression()).unwrap();
        assert_eq!(receiver_fact.kind(), UnitReceiverOwnershipKind::SharedLoan);
        assert_eq!(receiver_fact.begin_span(), receiver_span);
        assert_eq!(
            receiver_fact.end_span(),
            nodes.get(send.expression().expression()).unwrap().span()
        );
        let UnitReceiverOwnershipTarget::Place(place) = receiver_fact.target() else {
            panic!("real element receiver place");
        };
        let (fields, indices) = place.as_terminal_element_path().unwrap();
        assert!(fields.is_empty());
        assert_eq!(indices, [ElementIndexIdentity::Known(0)]);

        let [main] = names
            .names()
            .index()
            .declarations()
            .iter()
            .filter(|row| row.name() == "main" && row.name_span().source_id() == id)
            .collect::<Vec<_>>()[..]
        else {
            panic!("unique main");
        };
        let [channel] = names
            .names()
            .index()
            .declarations()
            .iter()
            .filter(|row| row.name() == "channel" && row.name_span().source_id() == std_id)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual standard channel function");
        };
        let channel_span = std_file.ast().items().get(channel.root()).unwrap().span();
        let [open] = typed
            .types()
            .calls()
            .iter()
            .filter(|row| row.channel_primitive() == Some(IntrinsicCallable::ChannelOpen))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual trusted channel open");
        };
        let std_unit = names
            .names()
            .index()
            .source_units()
            .iter()
            .find(|unit| unit.source_id() == std_id)
            .unwrap()
            .id();
        assert_eq!(open.expression().source_unit(), std_unit);
        let open_span = std_file
            .ast()
            .expressions()
            .get(open.expression().expression())
            .unwrap()
            .span();
        assert_eq!(sources.slice(open_span), Ok("concurrentChannelOpen<T>()"));
        let [caller_span] = typed
            .types()
            .calls()
            .iter()
            .filter(|row| row.expression().source_unit() == send.expression().source_unit())
            .map(|row| nodes.get(row.expression().expression()).unwrap().span())
            .filter(|span| sources.slice(*span) == Ok("channel<Int>()"))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one exact authored channel call");
        };
        let [construction] = typed.types().container_constructions() else {
            panic!("one exact authored local list construction");
        };
        assert_eq!(
            construction.expression().source_unit(),
            send.expression().source_unit()
        );
        let constructor_span = nodes
            .get(construction.expression().expression())
            .unwrap()
            .span();
        assert_eq!(sources.slice(constructor_span), Ok("mutableListOf(sender)"));
        let (result, routed) = crate::ssa::refine::observe_routing(|| {
            lower_scalar_unit_with_entry(
                &sources,
                &inputs,
                &names,
                &type_env,
                &typed,
                &owned,
                main.id(),
            )
        });
        let (program, entry) = result.expect("legal indexed endpoint lowers");
        let main_span = file.ast().items().get(main.root()).unwrap().span();
        let [(module, function)] = program
            .modules
            .iter()
            .flat_map(|module| {
                module
                    .functions
                    .iter()
                    .map(move |function| (module, function))
            })
            .filter(|(_, function)| function.origin == Origin::Source(main_span))
            .collect::<Vec<_>>()[..]
        else {
            panic!("exact lowered main");
        };
        assert!(
            routed.iter().any(|name| name == &function.name),
            "{routed:?}"
        );
        assert_physical(
            module,
            function,
            receiver_span,
            constructor_span,
            caller_span,
            channel_span,
            open_span,
        );
        crate::ssa::verify::verify_program(&program).expect("verify actual SSA");
        crate::llvm::render_verified_program_with_entry(&program, entry)
            .expect("render actual verified LLVM");
    }
}

fn single(function: &Function, pred: impl Fn(&Operation) -> bool) -> &Instruction {
    let [instruction] = function
        .instructions
        .iter()
        .filter(|instruction| pred(&instruction.operation))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one exact physical operation");
    };
    instruction
}

fn assert_physical(
    module: &Module,
    function: &Function,
    span: lang_frontend::source::Span,
    constructor_span: lang_frontend::source::Span,
    caller_span: lang_frontend::source::Span,
    channel_span: lang_frontend::source::Span,
    open_span: lang_frontend::source::Span,
) {
    let caller = single(function, |op| {
        matches!(op, Operation::DirectCall { callee, .. }
        if module.function(*callee).is_some_and(|f| f.origin == Origin::Source(channel_span)))
    });
    assert_eq!(caller.origin, Origin::Source(caller_span));
    let Operation::DirectCall {
        callee,
        receiver: None,
        ref arguments,
    } = caller.operation
    else {
        panic!("ordinary channel factory");
    };
    assert!(arguments.is_empty());
    let producer = module.function(callee).unwrap();
    let opened = single(producer, |op| matches!(op, Operation::ChannelOpen { .. }));
    assert_eq!(opened.origin, Origin::Source(open_span));
    let [opened_value] = opened.results.as_slice() else {
        panic!("one real open result");
    };
    let [returned] = producer
        .blocks
        .iter()
        .filter_map(|block| match &block.terminator.as_ref()?.kind {
            TerminatorKind::Return { values } => Some(values.as_slice()),
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one channel return");
    };
    let [returned] = returned else {
        panic!("channel returned as one aggregate");
    };
    assert!(from_same_producer(
        producer,
        EntityId::Value(*returned),
        *opened_value
    ));
    let [aggregate] = caller.results.as_slice() else {
        panic!("one caller channel aggregate");
    };
    let explode = single(function, |op| {
        matches!(op, Operation::AggregateExplode { aggregate: source }
        if from_same_producer(function, EntityId::Value(*source), *aggregate))
    });
    let [sender_owner, receiver_owner] = explode.results.as_slice() else {
        panic!("the actual sender and receiver components");
    };
    let constructor = single(function, |op| {
        matches!(op, Operation::ContainerConstruct { .. })
    });
    assert_eq!(constructor.origin, Origin::Source(constructor_span));
    let Operation::ContainerConstruct {
        container,
        ref elements,
    } = constructor.operation
    else {
        unreachable!();
    };
    assert!(matches!(
        module.type_kind(container),
        Some(SsaTypeKind::SequentialContainer {
            kind: SequentialContainerKind::MutableList,
            ..
        })
    ));
    let [element] = elements.as_slice() else {
        panic!("exactly one sender element");
    };
    assert!(from_same_producer(
        function,
        EntityId::Value(*element),
        *sender_owner
    ));
    let [list_owner] = constructor.results.as_slice() else {
        panic!("one list owner");
    };
    let projection = single(function, |op| {
        matches!(op, Operation::ContainerElementPlace { .. })
    });
    let Operation::ContainerElementPlace { owner, index } = projection.operation else {
        unreachable!();
    };
    assert_eq!(projection.origin, Origin::Source(span));
    assert!(from_same_producer(function, owner, *list_owner));
    let [EntityId::Place(place)] = projection.results.as_slice() else {
        panic!("one actual element place");
    };
    let begin = single(function, |op| {
        matches!(op, Operation::BorrowBegin {
        place: actual, kind: LoanKind::Shared } if *actual == *place)
    });
    let [EntityId::Loan(loan)] = begin.results.as_slice() else {
        panic!("one actual shared element loan");
    };
    let send = single(function, |op| matches!(op, Operation::ChannelSend { .. }));
    let Operation::ChannelSend { sender, value } = send.operation else {
        unreachable!();
    };
    assert_eq!(sender, EntityId::Loan(*loan));
    for (actual, expected) in [(index, 0), (value, 42)] {
        let [constant] = function
            .instructions
            .iter()
            .filter(|instruction| {
                instruction.operation == Operation::Constant(ScalarConstant::Integer(expected))
                    && matches!(instruction.results.as_slice(), [produced]
                    if from_same_producer(function, EntityId::Value(actual), *produced))
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("each operand's actual literal producer must be unique");
        };
        assert_eq!(constant.results.len(), 1);
    }
    let end = single(
        function,
        |op| matches!(op, Operation::BorrowEnd { loan: actual } if actual == loan),
    );
    let drop = single(function, |op| {
        matches!(op, Operation::Drop { owner: dropped }
        if from_same_producer(function, EntityId::Value(*dropped), *list_owner))
    });
    let receive = single(function, |op| {
        matches!(op, Operation::ChannelReceive { .. })
    });
    let Operation::ChannelReceive { receiver } = receive.operation else {
        unreachable!()
    };
    assert!(from_same_producer(function, receiver, *receiver_owner));
    assert_eq!(projection.block, begin.block);
    assert_eq!(begin.block, send.block);
    assert_eq!(send.block, end.block);
    assert_before(function, caller, explode);
    assert_before(function, explode, constructor);
    assert_before(function, constructor, projection);
    assert_before(function, projection, begin);
    assert_before(function, begin, send);
    assert_before(function, send, end);
    assert_before(function, end, drop);
    assert_before(function, drop, receive);
}

/// A cleanup in another branch cannot win by incidental instruction order.
fn assert_before(function: &Function, before: &Instruction, after: &Instruction) {
    if before.block == after.block {
        let instructions = &function.block(before.block).unwrap().instructions;
        let ordinal = |instruction: &Instruction| {
            instructions
                .iter()
                .position(|id| *id == instruction.id)
                .unwrap()
        };
        assert!(ordinal(before) < ordinal(after));
        return;
    }
    fn reaches(
        function: &Function,
        start: BlockId,
        end: BlockId,
        excluded: Option<BlockId>,
    ) -> bool {
        let mut stack = vec![start];
        let mut seen = BTreeSet::new();
        while let Some(block) = stack.pop() {
            if Some(block) == excluded || !seen.insert(block) {
                continue;
            }
            if block == end {
                return true;
            }
            let term = &function
                .block(block)
                .unwrap()
                .terminator
                .as_ref()
                .unwrap()
                .kind;
            stack.extend(
                crate::ssa::verify_ownership::edges(term)
                    .into_iter()
                    .map(|edge| edge.target),
            );
        }
        false
    }
    assert!(reaches(function, before.block, after.block, None));
    assert!(!reaches(
        function,
        function.entry_block().unwrap(),
        after.block,
        Some(before.block)
    ));
}

#[test]
fn indexed_send_keeps_nonliteral_argument_outside_the_new_route() {
    // An unvalidated argument could carry an observable effect before the
    // existing channel builder checks the receiver bound. It is not this
    // literal-value route even when this particular computation is pure.
    let text = ORIGINAL.replace("send(42)", "send(41 + 1)");
    let mut sources = SourceMap::new();
    let (id, file) = parsed(&mut sources, "main.ko", &text);
    let (std_id, std_file) = parsed(&mut sources, CONCURRENT_PATH, CONCURRENT);
    let inputs = [
        SourceUnitInput::new("single", "main.ko", id, &file),
        SourceUnitInput::new("koven-std", CONCURRENT_PATH, std_id, &std_file),
    ];
    let (mut name_env, mut type_env) = standard_environments();
    name_env
        .authorize_concurrent_source(&sources, std_id)
        .unwrap();
    type_env
        .authorize_concurrent_source(&sources, std_id)
        .unwrap();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_env, &type_env);
    let [main] = names
        .names()
        .index()
        .declarations()
        .iter()
        .filter(|row| row.name() == "main" && row.name_span().source_id() == id)
        .collect::<Vec<_>>()[..]
    else {
        panic!("unique main");
    };
    let (result, routed) = crate::ssa::refine::observe_routing(|| {
        lower_scalar_unit_with_entry(
            &sources,
            &inputs,
            &names,
            &type_env,
            &typed,
            &owned,
            main.id(),
        )
    });
    match result {
        Ok((program, entry)) => {
            let span = file.ast().items().get(main.root()).unwrap().span();
            let [function] = program
                .modules
                .iter()
                .flat_map(|module| &module.functions)
                .filter(|function| function.origin == Origin::Source(span))
                .collect::<Vec<_>>()[..]
            else {
                panic!("exact lowered main");
            };
            assert!(
                !routed.contains(&function.name),
                "nonliteral argument admitted: {routed:?}"
            );
            crate::ssa::verify::verify_program(&program).expect("verify alternate route");
            crate::llvm::render_verified_program_with_entry(&program, entry)
                .expect("render alternate route");
        }
        Err(error) => {
            assert_eq!(error.kind, crate::ssa::LoweringErrorKind::UnsupportedNode);
            assert!(
                !routed.iter().any(|name| name.contains(".main.")),
                "{routed:?}"
            );
        }
    }
}

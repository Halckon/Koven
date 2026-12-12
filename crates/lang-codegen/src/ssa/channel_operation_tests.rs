//! SPEC-0919：channel 操作的 verifier 合同。
//!
//! 端点的一侧（发送/接收）与元素类型由 verifier 检查：在接收端上 send、元素类型不符、receive 结果
//! 不是元素的可空类型，都在 SSA 边界被拒绝，而不是在 LLVM 边界才发现。
use lang_frontend::source::SourceMap;

use super::{
    model::{
        ChannelEnd, EntityId, EntityType, Module, Operation, Origin, Program, SsaTypeId,
        SsaTypeKind, TerminatorKind,
    },
    verify::{VerifyErrorKind, verify_program},
};

fn origin() -> Origin {
    let mut sources = SourceMap::default();
    let source = sources
        .add_source("channel-ssa.ko", "sender.send(value)")
        .expect("test source must be unique");
    Origin::Source(sources.span(source, 0, 6).expect("test span must be valid"))
}

/// 被测程序的可变部分。
#[derive(Clone, Copy)]
struct Shape {
    /// `send` 的端点参数取哪一侧。
    send_through: ChannelEnd,
    /// 被发送的值是否与元素类型一致（否则为 Boolean）。
    matching_value: bool,
    /// receive 结果是否为元素的可空类型（否则为元素本身）。
    nullable_result: bool,
}

const VALID: Shape = Shape {
    send_through: ChannelEnd::Sender,
    matching_value: true,
    nullable_result: true,
};

/// 参数 `(sender, receiver, value)`：clone 发送端、send、receive，析构全部 owner 后返回。
fn program(shape: Shape) -> Program {
    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("channels");
    let module: &mut Module = program.module_mut(module_id).expect("module must exist");
    let integer = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let boolean = module.intern_type(SsaTypeKind::Boolean);
    let nullable = module
        .add_inline_nullable_type(integer)
        .expect("nullable must be valid");
    let sender = module.intern_type(SsaTypeKind::ChannelEndpoint {
        element: integer,
        end: ChannelEnd::Sender,
    });
    let receiver = module.intern_type(SsaTypeKind::ChannelEndpoint {
        element: integer,
        end: ChannelEnd::Receiver,
    });
    let value_type: SsaTypeId = if shape.matching_value {
        integer
    } else {
        boolean
    };
    let received: SsaTypeId = if shape.nullable_result {
        nullable
    } else {
        integer
    };
    let id = module
        .add_function("exchange", Vec::new(), origin.clone())
        .expect("function must be valid");
    let function = module.function_mut(id).expect("function must exist");
    let entry = function
        .add_block(
            vec![
                EntityType::Value(sender),
                EntityType::Value(receiver),
                EntityType::Value(value_type),
            ],
            origin.clone(),
        )
        .expect("entry must be valid");
    let parameters = function.block(entry).expect("entry").parameters.clone();
    let [
        EntityId::Value(tx),
        EntityId::Value(rx),
        EntityId::Value(value),
    ] = parameters.as_slice()
    else {
        panic!("parameters must be values");
    };
    let (tx, rx, value) = (*tx, *rx, *value);
    let mut append = |operation, results: Vec<EntityType>| {
        function
            .append_instruction(entry, operation, results, origin.clone())
            .expect("instruction must append")
            .1
    };
    let cloned = append(
        Operation::SenderClone {
            sender: EntityId::Value(tx),
        },
        vec![EntityType::Value(sender)],
    );
    let through = match shape.send_through {
        ChannelEnd::Sender => tx,
        ChannelEnd::Receiver => rx,
    };
    append(
        Operation::ChannelSend {
            sender: EntityId::Value(through),
            value,
        },
        vec![EntityType::Value(boolean)],
    );
    append(
        Operation::ChannelReceive {
            receiver: EntityId::Value(rx),
        },
        vec![EntityType::Value(received)],
    );
    let EntityId::Value(cloned) = cloned[0] else {
        panic!("clone must produce a value");
    };
    for owner in [cloned, rx, tx] {
        append(Operation::Drop { owner }, Vec::new());
    }
    function
        .set_terminator(entry, TerminatorKind::Return { values: Vec::new() }, origin)
        .expect("return must be valid");
    program
}

fn operation_contract_rejected(program: &Program) -> bool {
    verify_program(program)
        .expect_err("program must fail verification")
        .errors
        .iter()
        .any(|error| matches!(error.kind, VerifyErrorKind::OperationContract { .. }))
}

#[test]
fn borrowed_endpoints_clone_send_and_receive_verify() {
    verify_program(&program(VALID))
        .expect("endpoints are borrowed; send moves a matching element; receive yields T?");
}

#[test]
fn sending_through_a_receiver_is_rejected() {
    assert!(operation_contract_rejected(&program(Shape {
        send_through: ChannelEnd::Receiver,
        ..VALID
    })));
}

#[test]
fn sent_value_must_have_the_element_type() {
    assert!(operation_contract_rejected(&program(Shape {
        matching_value: false,
        ..VALID
    })));
}

#[test]
fn nullable_element_channel_receive_yields_same_nullable_type_and_rejects_non_matching() {
    let origin = origin();
    let build = |use_same_nullable: bool| -> Program {
        let mut program = Program::default();
        let module_id = program.add_module("nullable_channels");
        let module = program.module_mut(module_id).expect("module must exist");
        let integer = module.intern_type(SsaTypeKind::Integer {
            bits: 32,
            signed: true,
        });
        let nullable = module
            .add_inline_nullable_type(integer)
            .expect("nullable must be valid");
        let receiver = module.intern_type(SsaTypeKind::ChannelEndpoint {
            element: nullable,
            end: ChannelEnd::Receiver,
        });
        let result_ty = if use_same_nullable { nullable } else { integer };
        let id = module
            .add_function("poll", Vec::new(), origin.clone())
            .expect("function");
        let function = module.function_mut(id).expect("function");
        let entry = function
            .add_block(vec![EntityType::Value(receiver)], origin.clone())
            .expect("entry");
        let parameters = function.block(entry).expect("entry").parameters.clone();
        let [EntityId::Value(rx)] = parameters.as_slice() else {
            panic!("rx must be value");
        };
        let rx = *rx;
        function
            .append_instruction(
                entry,
                Operation::ChannelReceive {
                    receiver: EntityId::Value(rx),
                },
                vec![EntityType::Value(result_ty)],
                origin.clone(),
            )
            .expect("receive");
        function
            .append_instruction(
                entry,
                Operation::Drop { owner: rx },
                Vec::new(),
                origin.clone(),
            )
            .expect("drop rx");
        function
            .set_terminator(
                entry,
                TerminatorKind::Return { values: Vec::new() },
                origin.clone(),
            )
            .expect("return");
        program
    };

    verify_program(&build(true)).expect("ChannelReceive on Receiver<Int?> must produce flat Int?");
    assert!(operation_contract_rejected(&build(false)));
}

#[test]
fn receive_must_yield_the_nullable_element() {
    assert!(operation_contract_rejected(&program(Shape {
        nullable_result: false,
        ..VALID
    })));
}

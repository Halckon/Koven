//! `receiver`（两阶段接收者 + 立即返回）与 `return_origin`（单文件/双文件包装返回来源）
//! 的全组合有界穷举规格验证。
//!
//! 用独立参考预言机逐案核验：
//! - `receiver::check` / `check_then_return`：`4 × 2 × 2 × 3 × 2 = 96` 组全组合，
//!   覆盖可变性、`LOAN_CONFLICT`、`LOAN_ACTIVATION_CONFLICT` 与 `MOVE_UNAVAILABLE`；
//! - `return_origin::check` / `check_units` / `prove_units`：`2 × 2 × 2 × 4 × 4 × 2 = 256` 组
//!   全组合，验证单双文件判定等价性、leaf 优先于 wrapper、以及多出口诊断对 `exits` 顺序的不变性；
//! - 双文件独立字节界（`UnitLengths`）对越界区间的精确拒绝。

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{Argument, Mode, Span, TypeClass};
use lang_frontend_kernel::receiver::{self, Effect, SharedEnd};
use lang_frontend_kernel::return_origin::{
    self, Field, FieldReturn, Formal, Forward, OriginUnit, Signature, UnitFailure, UnitLengths,
};

fn span(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn unit(start: usize) -> Span {
    span(start, start + 1)
}

fn arg(local: usize, start: usize, end: usize) -> Argument {
    Argument {
        local,
        span: span(start, end),
        field: None,
        element: None,
        receiver: false,
        name: None,
    }
}

#[test]
fn receiver_exhaustive_mutability_alias_effect_and_return_matrix() {
    let mut checked = 0usize;
    let inner_ret = span(10, 11);
    let activation = span(11, 12);
    let effects = [
        Effect::Move,
        Effect::Shared(SharedEnd::InnerReturn(inner_ret)),
        Effect::Shared(SharedEnd::CallReturn),
    ];

    for m0 in [false, true] {
        for m1 in [false, true] {
            let muts = [m0, m1];
            for recv_local in [0usize, 1] {
                for op_local in [0usize, 1] {
                    for effect in effects {
                        let input = receiver::Input {
                            source_len: 16,
                            root_mutability: &muts,
                            receiver: arg(recv_local, 1, 4),
                            operand: arg(op_local, 7, 10),
                            effect,
                            activation,
                        };
                        let expected_check = if !muts[recv_local] {
                            Err(Failure::Unsupported("requires a mutable receiver root"))
                        } else if recv_local == op_local {
                            match effect {
                                Effect::Move => Err(Failure::Reject {
                                    code: "LOAN_CONFLICT",
                                    local: recv_local,
                                    span: input.operand.span,
                                    conflict: Some(input.receiver.span),
                                }),
                                Effect::Shared(SharedEnd::CallReturn) => Err(Failure::Reject {
                                    code: "LOAN_ACTIVATION_CONFLICT",
                                    local: recv_local,
                                    span: input.operand.span,
                                    conflict: Some(input.receiver.span),
                                }),
                                Effect::Shared(SharedEnd::InnerReturn(_)) => Ok(()),
                            }
                        } else {
                            Ok(())
                        };
                        assert_eq!(receiver::check(&input), expected_check);

                        for ret_local in [0usize, 1] {
                            let returned = arg(ret_local, 13, 15);
                            let expected_then_ret = match &expected_check {
                                Err(err) => Err(err.clone()),
                                Ok(()) => {
                                    if matches!(effect, Effect::Move) && op_local == ret_local {
                                        Err(Failure::Reject {
                                            code: "MOVE_UNAVAILABLE",
                                            local: ret_local,
                                            span: returned.span,
                                            conflict: None,
                                        })
                                    } else {
                                        Ok(())
                                    }
                                }
                            };
                            assert_eq!(
                                receiver::check_then_return(&input, returned),
                                expected_then_ret
                            );
                            checked += 1;
                        }
                    }
                }
            }
        }
    }
    assert_eq!(checked, 4 * 2 * 2 * 3 * 2);
}

fn signature(from: usize, start: usize) -> Signature {
    Signature {
        parameters: [0, 1].map(|i| Formal {
            ty: 0,
            mode: Mode::Shared,
            span: unit(start + i),
        }),
        from,
        result: 1,
    }
}

fn return_origin_oracle(
    leaf_from: usize,
    returned_root: usize,
    wrapper_from: usize,
    e1: [usize; 2],
    e2: [usize; 2],
    leaf: &Signature,
    wrapper: &Signature,
) -> Result<(), UnitFailure> {
    if returned_root != leaf_from {
        return Err(UnitFailure::Mismatch {
            unit: OriginUnit::Leaf,
            local: returned_root,
            span: unit(20),
            declared: leaf.parameters[leaf_from].span,
        });
    }
    // 源码中 e1 (span=50) 总早于 e2 (span=80)。
    if e1[returned_root] != wrapper_from {
        return Err(UnitFailure::Mismatch {
            unit: OriginUnit::Wrapper,
            local: e1[returned_root],
            span: unit(50),
            declared: wrapper.parameters[wrapper_from].span,
        });
    }
    if e2[returned_root] != wrapper_from {
        return Err(UnitFailure::Mismatch {
            unit: OriginUnit::Wrapper,
            local: e2[returned_root],
            span: unit(80),
            declared: wrapper.parameters[wrapper_from].span,
        });
    }
    Ok(())
}

#[test]
fn return_origin_exhaustive_single_and_dual_unit_matrix() {
    const ARGS: [[usize; 2]; 4] = [[0, 0], [0, 1], [1, 0], [1, 1]];
    let mut checked = 0usize;

    for leaf_from in [0usize, 1] {
        for returned_root in [0usize, 1] {
            for wrapper_from in [0usize, 1] {
                for e1 in ARGS {
                    for e2 in ARGS {
                        let leaf = signature(leaf_from, 10);
                        let wrapper = signature(wrapper_from, 30);
                        let expected = return_origin_oracle(
                            leaf_from,
                            returned_root,
                            wrapper_from,
                            e1,
                            e2,
                            &leaf,
                            &wrapper,
                        );
                        for reverse_exits in [false, true] {
                            let mut exits = vec![
                                Forward {
                                    arguments: e1,
                                    span: unit(50),
                                },
                                Forward {
                                    arguments: e2,
                                    span: unit(80),
                                },
                            ];
                            if reverse_exits {
                                exits.reverse();
                            }

                            let single = return_origin::Input {
                                source_len: 100,
                                types: vec![TypeClass::PureMoveOnly, TypeClass::LexicalResource],
                                fields: vec![Field {
                                    owner: 0,
                                    ty: 1,
                                    span: unit(2),
                                    stable: true,
                                }],
                                leaf,
                                returned: FieldReturn {
                                    root: returned_root,
                                    field: 0,
                                    span: unit(20),
                                },
                                wrapper,
                                exits: exits.clone(),
                            };

                            let dual = return_origin::Input {
                                source_len: UnitLengths {
                                    leaf: 30,
                                    wrapper: 100,
                                },
                                types: single.types.clone(),
                                fields: single.fields.clone(),
                                leaf,
                                returned: single.returned,
                                wrapper,
                                exits,
                            };

                            let single_res = return_origin::check(&single);
                            let dual_res = return_origin::check_units(&dual);
                            let prove_res = return_origin::prove_units(&dual);
                            assert_eq!(dual_res, expected);
                            assert_eq!(prove_res.is_ok(), expected.is_ok());

                            match (&expected, single_res) {
                                (Ok(()), Ok(proof)) => {
                                    assert_eq!(proof.source_parameter(), wrapper_from);
                                    assert_eq!(proof.field(), 0);
                                    let p_dual = prove_res.unwrap();
                                    assert_eq!(p_dual.source_parameter(), wrapper_from);
                                    assert_eq!(p_dual.field(), 0);
                                }
                                (
                                    Err(UnitFailure::Mismatch {
                                        local,
                                        span,
                                        declared,
                                        ..
                                    }),
                                    Err(Failure::Reject {
                                        code: "L0162",
                                        local: s_local,
                                        span: s_span,
                                        conflict: Some(s_declared),
                                    }),
                                ) => {
                                    assert_eq!(
                                        (s_local, s_span, s_declared),
                                        (*local, *span, *declared)
                                    );
                                }
                                (exp, act) => {
                                    panic!("single vs dual mismatch: exp={exp:?}, act={act:?}");
                                }
                            }
                            checked += 1;
                        }
                    }
                }
            }
        }
    }
    assert_eq!(checked, 2 * 2 * 2 * 4 * 4 * 2);
}

#[test]
fn return_origin_dual_unit_enforces_independent_file_length_bounds() {
    let base = || return_origin::Input {
        source_len: UnitLengths {
            leaf: 25,
            wrapper: 90,
        },
        types: vec![TypeClass::PureMoveOnly, TypeClass::PureMoveOnly],
        fields: vec![Field {
            owner: 0,
            ty: 1,
            span: unit(2),
            stable: true,
        }],
        leaf: signature(0, 10),
        returned: FieldReturn {
            root: 0,
            field: 0,
            span: unit(20),
        },
        wrapper: signature(1, 30),
        exits: vec![Forward {
            arguments: [1, 0],
            span: unit(80),
        }],
    };

    assert_eq!(return_origin::check_units(&base()), Ok(()));

    // leaf 文件越界不能被 wrapper 更大的长度掩盖。
    let mut bad_leaf = base();
    bad_leaf.returned.span = unit(25);
    assert!(matches!(
        return_origin::check_units(&bad_leaf),
        Err(UnitFailure::Invalid(_))
    ));

    // wrapper 出口越界同样必须拒绝。
    let mut bad_wrapper = base();
    bad_wrapper.exits[0].span = unit(90);
    assert!(matches!(
        return_origin::check_units(&bad_wrapper),
        Err(UnitFailure::Invalid(_))
    ));
}

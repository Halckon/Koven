//! `destructure`、`field_reborrow` 与 `field_values` 的有界穷举规格验证。
//!
//! 用独立参考预言机（reference oracle）在全组合空间内逐案比对核心代数与安全不变量：
//! - `destructure`：资源守恒（`handoffs` 与 `drops` 构成所有 `LexicalResource` 字段的不交划分）、
//!   逆声明序析构、`copy` 标记一致性与首次移交归因；
//! - `field_reborrow`：`check_with_bindings` 与 `diagnostics` 首项一致、权限检查（`L0134`）先于别名冲突（`L0135`）、
//!   被拒访问不产生授出记录、不同字段永不冲突；
//! - `field_values`：`check` 与 `diagnostics` 首项一致、非法部分移交（`L0132`）不消耗根、
//!   整根移交后的所有后续访问均归因于首次整根移交（`L0131`）。

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::destructure;
use lang_frontend_kernel::field_reborrow;
use lang_frontend_kernel::field_values::{self, Field, ValueParameter};
use lang_frontend_kernel::input::{Mode, Span, TypeClass};

const RESOLVED_CLASSES: [TypeClass; 3] = [
    TypeClass::Copyable,
    TypeClass::PureMoveOnly,
    TypeClass::LexicalResource,
];

fn s(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn unit(start: usize) -> Span {
    s(start, start + 1)
}

fn destructure_oracle(input: &destructure::Input) -> destructure::Outcome {
    if input.copy {
        return destructure::Outcome::Accepted {
            handoffs: Vec::new(),
            drops: Vec::new(),
        };
    }
    if let Some(origin) = input.prior_handoff {
        return destructure::Outcome::Rejected {
            primary: input.initializer,
            origin,
            parameter: None,
        };
    }
    let mut moved: Vec<Option<Span>> = vec![None; input.fields.len()];
    let mut handoffs = Vec::new();
    for u in &input.uses {
        let Some(field_idx) = u.field else {
            return destructure::Outcome::Rejected {
                primary: u.span,
                origin: input.initializer,
                parameter: Some(u.parameter),
            };
        };
        let class = input.fields[field_idx].1;
        if class == TypeClass::Copyable {
            continue;
        }
        if let Some(first_move) = moved[field_idx] {
            return destructure::Outcome::Rejected {
                primary: u.span,
                origin: first_move,
                parameter: Some(u.parameter),
            };
        }
        moved[field_idx] = Some(u.span);
        if class == TypeClass::LexicalResource {
            handoffs.push((field_idx, u.span));
        }
    }
    let drops = input
        .bindings
        .iter()
        .rev()
        .copied()
        .filter(|&idx| input.fields[idx].1 == TypeClass::LexicalResource && moved[idx].is_none())
        .collect();
    destructure::Outcome::Accepted { handoffs, drops }
}

#[test]
fn destructure_exhaustive_type_classes_bindings_and_uses() {
    const PERMS: [[usize; 3]; 6] = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    const TARGETS: [Option<usize>; 4] = [None, Some(0), Some(1), Some(2)];

    let mut sequences: Vec<Vec<Option<usize>>> = vec![Vec::new()];
    for t0 in TARGETS {
        sequences.push(vec![t0]);
        for t1 in TARGETS {
            sequences.push(vec![t0, t1]);
            for t2 in TARGETS {
                sequences.push(vec![t0, t1, t2]);
            }
        }
    }

    let mut checked = 0usize;
    for c0 in RESOLVED_CLASSES {
        for c1 in RESOLVED_CLASSES {
            for c2 in RESOLVED_CLASSES {
                let classes = [c0, c1, c2];
                let copy = classes.iter().all(|&c| c == TypeClass::Copyable);
                let fields = vec![(unit(1), c0), (unit(3), c1), (unit(5), c2)];
                for bindings in PERMS {
                    for prior_handoff in [None, Some(unit(10))] {
                        for seq in &sequences {
                            let uses = seq
                                .iter()
                                .enumerate()
                                .map(|(i, &field)| destructure::ValueUse {
                                    field,
                                    span: unit(30 + i * 2),
                                    parameter: unit(80 + i * 2),
                                })
                                .collect();
                            let input = destructure::Input {
                                source_len: 100,
                                prior_handoff,
                                initializer: unit(20),
                                copy,
                                fields: fields.clone(),
                                bindings: bindings.to_vec(),
                                uses,
                            };
                            let actual = destructure::check(&input)
                                .expect("valid exhaustive destructure input must succeed");
                            let expected = destructure_oracle(&input);
                            assert_eq!(
                                actual, expected,
                                "mismatch for classes={classes:?}, bindings={bindings:?}, prior={prior_handoff:?}, seq={seq:?}"
                            );

                            if let destructure::Outcome::Accepted { handoffs, drops } = &actual {
                                // 资源守恒：所有 LexicalResource 字段恰好出现一次（移交或析构，不重不漏）。
                                let mut seen = [false; 3];
                                let mut prev_start = 0usize;
                                for &(idx, span) in handoffs {
                                    assert_eq!(classes[idx], TypeClass::LexicalResource);
                                    assert!(!seen[idx], "duplicate handoff for field {idx}");
                                    seen[idx] = true;
                                    assert!(
                                        span.start > prev_start,
                                        "handoffs not in source order"
                                    );
                                    prev_start = span.start;
                                }
                                for &idx in drops {
                                    assert_eq!(classes[idx], TypeClass::LexicalResource);
                                    assert!(!seen[idx], "field {idx} both handed off and dropped");
                                    seen[idx] = true;
                                }
                                for (idx, &class) in classes.iter().enumerate() {
                                    assert_eq!(
                                        seen[idx],
                                        class == TypeClass::LexicalResource,
                                        "resource conservation violated for field {idx}"
                                    );
                                }
                            }
                            checked += 1;
                        }
                    }
                }
            }
        }
    }
    assert_eq!(checked, 27 * 6 * 2 * 85);
}

#[test]
fn destructure_exhaustive_copy_flag_consistency() {
    for c0 in RESOLVED_CLASSES {
        for c1 in RESOLVED_CLASSES {
            for c2 in RESOLVED_CLASSES {
                let all_copyable = [c0, c1, c2].iter().all(|&c| c == TypeClass::Copyable);
                for copy in [false, true] {
                    let input = destructure::Input {
                        source_len: 100,
                        prior_handoff: None,
                        initializer: unit(20),
                        copy,
                        fields: vec![(unit(1), c0), (unit(3), c1), (unit(5), c2)],
                        bindings: vec![0, 1, 2],
                        uses: Vec::new(),
                    };
                    let result = destructure::check(&input);
                    let classes = [c0, c1, c2];
                    if copy == all_copyable {
                        assert!(
                            result.is_ok(),
                            "expected Ok for copy={copy}, classes={classes:?}"
                        );
                    } else {
                        assert!(
                            matches!(result, Err(Failure::Invalid(_))),
                            "expected Invalid for copy={copy}, classes={classes:?}, got {result:?}"
                        );
                    }
                }
            }
        }
    }
}

const REBORROW_ROOT_SPAN: Span = Span {
    start: 140,
    end: 144,
};

fn field_reborrow_oracle<const N: usize>(
    input: &field_reborrow::Input<N>,
    bindings: [usize; N],
) -> Vec<field_reborrow::Rejection> {
    let root_writable = match input.root {
        field_reborrow::Root::ParentLoan(p) => p.mode == Mode::Inout,
        field_reborrow::Root::LocalOwner { .. } => true,
    };
    let mut granted: Vec<Vec<(Mode, Span)>> = vec![Vec::new(); input.fields.len()];
    let mut rejections = Vec::new();

    for (arg_idx, arg) in input.arguments.iter().enumerate() {
        let param = input.parameters[bindings[arg_idx]];
        let access = arg.ampersand.unwrap_or(arg.place);
        let field_decl = input.fields[arg.field];

        if param.mode == Mode::Inout && (!root_writable || !field_decl.mutable) {
            rejections.push(field_reborrow::Rejection {
                code: "L0134",
                primary: access,
                origin: REBORROW_ROOT_SPAN,
                parameter: param.span,
            });
            continue;
        }

        let conflict = granted[arg.field]
            .iter()
            .find_map(|&(prev_mode, prev_span)| {
                let conflicts = param.mode == Mode::Inout || prev_mode == Mode::Inout;
                conflicts.then_some(prev_span)
            });
        if let Some(origin) = conflict {
            rejections.push(field_reborrow::Rejection {
                code: "L0135",
                primary: access,
                origin,
                parameter: param.span,
            });
            continue;
        }

        granted[arg.field].push((param.mode, access));
    }

    rejections
}

fn verify_field_reborrow_case<const N: usize>(
    root: field_reborrow::Root,
    field_muts: [bool; 2],
    param_modes: [Mode; N],
    bindings: [usize; N],
    arg_fields: [usize; N],
    is_identity: bool,
) {
    let fields = vec![
        field_reborrow::FieldDecl {
            field: Field {
                owner: 0,
                ty: 1,
                span: s(10, 14),
            },
            mutable: field_muts[0],
        },
        field_reborrow::FieldDecl {
            field: Field {
                owner: 0,
                ty: 1,
                span: s(20, 24),
            },
            mutable: field_muts[1],
        },
    ];
    let parameters = std::array::from_fn(|i| ValueParameter {
        ty: 1,
        mode: param_modes[i],
        span: s(50 + i * 15, 60 + i * 15),
    });
    let arguments = std::array::from_fn(|i| {
        let start = 160 + i * 15;
        let mode = param_modes[bindings[i]];
        field_reborrow::Argument {
            field: arg_fields[i],
            place: s(start + 1, start + 11),
            ampersand: (mode == Mode::Inout).then_some(s(start, start + 1)),
        }
    });
    let input = field_reborrow::Input {
        source_len: 300,
        types: vec![TypeClass::PureMoveOnly, TypeClass::PureMoveOnly],
        root,
        fields,
        parameters,
        arguments,
    };

    let expected_rejections = field_reborrow_oracle(&input, bindings);
    let actual_rejections: Vec<_> = field_reborrow::diagnostics(&input, bindings)
        .expect("valid exhaustive field_reborrow input must succeed")
        .collect();
    assert_eq!(actual_rejections, expected_rejections);

    let expected_outcome = match expected_rejections.first() {
        None => field_reborrow::Outcome::Accepted,
        Some(r) => field_reborrow::Outcome::Rejected {
            code: r.code,
            primary: r.primary,
            origin: r.origin,
            parameter: r.parameter,
        },
    };
    let actual_outcome = field_reborrow::check_with_bindings(&input, bindings)
        .expect("check_with_bindings must succeed");
    assert_eq!(actual_outcome, expected_outcome);

    if is_identity {
        assert_eq!(field_reborrow::check(&input), Ok(expected_outcome));
    }
}

#[test]
fn field_reborrow_exhaustive_two_and_three_args() {
    let roots = [
        field_reborrow::Root::ParentLoan(ValueParameter {
            ty: 0,
            mode: Mode::Shared,
            span: REBORROW_ROOT_SPAN,
        }),
        field_reborrow::Root::ParentLoan(ValueParameter {
            ty: 0,
            mode: Mode::Inout,
            span: REBORROW_ROOT_SPAN,
        }),
        field_reborrow::Root::LocalOwner {
            ty: 0,
            span: REBORROW_ROOT_SPAN,
        },
    ];
    let modes = [Mode::Shared, Mode::Inout];

    // N = 2: 3 roots * 4 mutability pairs * 4 mode pairs * 2 perms * 4 field pairs = 384 cases.
    let mut checked_n2 = 0usize;
    for root in roots {
        for m0 in [false, true] {
            for m1 in [false, true] {
                for pm0 in modes {
                    for pm1 in modes {
                        for bindings in [[0, 1], [1, 0]] {
                            for f0 in [0, 1] {
                                for f1 in [0, 1] {
                                    verify_field_reborrow_case(
                                        root,
                                        [m0, m1],
                                        [pm0, pm1],
                                        bindings,
                                        [f0, f1],
                                        bindings == [0, 1],
                                    );
                                    checked_n2 += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(checked_n2, 3 * 4 * 4 * 2 * 4);

    // N = 3: 3 roots * 4 mutability pairs * 8 mode triples * 6 perms * 8 field triples = 4,608 cases.
    const PERMS3: [[usize; 3]; 6] = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    let mut checked_n3 = 0usize;
    for root in roots {
        for m0 in [false, true] {
            for m1 in [false, true] {
                for pm0 in modes {
                    for pm1 in modes {
                        for pm2 in modes {
                            for bindings in PERMS3 {
                                for f0 in [0, 1] {
                                    for f1 in [0, 1] {
                                        for f2 in [0, 1] {
                                            verify_field_reborrow_case(
                                                root,
                                                [m0, m1],
                                                [pm0, pm1, pm2],
                                                bindings,
                                                [f0, f1, f2],
                                                bindings == [0, 1, 2],
                                            );
                                            checked_n3 += 1;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(checked_n3, 3 * 4 * 8 * 6 * 8);
}

fn field_values_oracle(
    input: &field_values::Input,
) -> (field_values::Outcome, Vec<field_values::Rejection>) {
    let mut moved_at: Option<Span> = None;
    let mut rejections = Vec::new();

    for u in &input.uses {
        let param_span = input.parameters[u.parameter].span;
        if let Some(origin) = moved_at {
            rejections.push(field_values::Rejection {
                code: "L0131",
                primary: u.span,
                origin,
                parameter: param_span,
            });
            continue;
        }
        match u.field {
            None => {
                moved_at = Some(u.span);
            }
            Some(field_idx) => {
                let field = input.fields[field_idx];
                if input.types[field.ty] != TypeClass::Copyable {
                    rejections.push(field_values::Rejection {
                        code: "L0132",
                        primary: u.span,
                        origin: field.span,
                        parameter: param_span,
                    });
                }
            }
        }
    }

    let outcome = match rejections.first() {
        Some(r) => field_values::Outcome::Rejected {
            code: r.code,
            primary: r.primary,
            origin: r.origin,
            parameter: r.parameter,
        },
        None if moved_at.is_some() => field_values::Outcome::Transferred,
        None => field_values::Outcome::Retained,
    };
    (outcome, rejections)
}

#[test]
fn field_values_exhaustive_owner_field_classes_and_use_sequences() {
    const TARGETS: [Option<usize>; 3] = [None, Some(0), Some(1)];
    let mut sequences: Vec<Vec<Option<usize>>> = vec![Vec::new()];
    for t0 in TARGETS {
        sequences.push(vec![t0]);
        for t1 in TARGETS {
            sequences.push(vec![t0, t1]);
            for t2 in TARGETS {
                sequences.push(vec![t0, t1, t2]);
                for t3 in TARGETS {
                    sequences.push(vec![t0, t1, t2, t3]);
                }
            }
        }
    }

    let mut checked = 0usize;
    for owner_class in [TypeClass::PureMoveOnly, TypeClass::LexicalResource] {
        for c0 in RESOLVED_CLASSES {
            for c1 in RESOLVED_CLASSES {
                let types = vec![owner_class, c0, c1];
                let fields = vec![
                    Field {
                        owner: 0,
                        ty: 1,
                        span: unit(2),
                    },
                    Field {
                        owner: 0,
                        ty: 2,
                        span: unit(4),
                    },
                ];
                let parameters = vec![
                    ValueParameter {
                        ty: 0,
                        mode: Mode::Own,
                        span: unit(10),
                    },
                    ValueParameter {
                        ty: 1,
                        mode: Mode::Own,
                        span: unit(12),
                    },
                    ValueParameter {
                        ty: 2,
                        mode: Mode::Own,
                        span: unit(14),
                    },
                ];
                for seq in &sequences {
                    let uses = seq
                        .iter()
                        .enumerate()
                        .map(|(i, &field)| field_values::ValueUse {
                            field,
                            parameter: match field {
                                None => 0,
                                Some(0) => 1,
                                Some(1) => 2,
                                _ => unreachable!(),
                            },
                            span: unit(25 + i * 2),
                        })
                        .collect();
                    let input = field_values::Input {
                        source_len: 100,
                        types: types.clone(),
                        owner: 0,
                        fields: fields.clone(),
                        parameters: parameters.clone(),
                        uses,
                    };
                    let (expected_outcome, expected_rejections) = field_values_oracle(&input);
                    let actual_rejections: Vec<_> = field_values::diagnostics(&input)
                        .expect("valid exhaustive field_values input must succeed")
                        .collect();
                    assert_eq!(actual_rejections, expected_rejections);
                    assert_eq!(field_values::check(&input), Ok(expected_outcome));
                    checked += 1;
                }
            }
        }
    }
    assert_eq!(checked, 2 * 9 * 121);
}

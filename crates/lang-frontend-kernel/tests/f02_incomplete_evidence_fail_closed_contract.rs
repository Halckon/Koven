//! P1 / F02 缺证据拒绝推断（Incomplete-Evidence Fail-Closed）负向契约测试。
//!
//! 严格位于 ADR-0048 只读内核契约边界内：对应路线图 F02 要求（“先补缺证据时拒绝推断的反例”），
//! 核对 `TypeClass::Unknown`/`Error` 与非自有根在核心内核入口处一律返回 `Failure::Unsupported`，
//! 绝不静默降级为 Copyable 或推断清理义务。

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::cleanup::{flow_flags, trace};
use lang_frontend_kernel::destructure;
use lang_frontend_kernel::field_reborrow;
use lang_frontend_kernel::field_values;
use lang_frontend_kernel::input::{
    Block, Edge, Field, Input, Local, Mode, Op, Root, Span, Statement, TypeClass, ValueParameter,
};
use lang_frontend_kernel::ownership::check_flow;
use lang_frontend_kernel::return_origin;

fn sp(start: usize, end: usize) -> Span {
    Span { start, end }
}

#[test]
fn f02_unknown_and_error_types_refuse_inference_across_flow_cleanup_and_destructure() {
    for unresolved in [TypeClass::Unknown, TypeClass::Error] {
        let cfg = Input {
            source_len: 40,
            types: vec![unresolved],
            callees: vec![],
            locals: vec![Local {
                ty: 0,
                scoped: false,
                root: Root::Owned,
                mutable: false,
            }],
            entry: 0,
            blocks: vec![Block {
                statements: vec![Statement {
                    op: Op::Init(0),
                    span: sp(0, 4),
                }],
                edge: Edge::Return,
                span: sp(0, 16),
            }],
        };
        assert!(
            matches!(check_flow(cfg.clone()), Err(Failure::Unsupported(_))),
            "check_flow must refuse {unresolved:?}"
        );
        assert!(
            matches!(flow_flags(&cfg), Err(Failure::Unsupported(_))),
            "flow_flags must refuse {unresolved:?}"
        );

        let destr = destructure::Input {
            source_len: 40,
            prior_handoff: None,
            initializer: sp(10, 14),
            copy: true,
            fields: vec![(sp(0, 4), unresolved)],
            bindings: vec![0],
            uses: vec![],
        };
        assert!(
            matches!(destructure::check(&destr), Err(Failure::Unsupported(_))),
            "destructure::check must refuse {unresolved:?}"
        );
    }
}

#[test]
fn f02_unresolved_field_and_return_origin_types_refuse_inference() {
    for unresolved in [TypeClass::Unknown, TypeClass::Error] {
        // field_values: 未解析字段类型须返回 Unsupported。
        let fv = field_values::Input {
            source_len: 80,
            types: vec![TypeClass::PureMoveOnly, unresolved],
            owner: 0,
            fields: vec![Field {
                owner: 0,
                ty: 1,
                span: sp(2, 6),
            }],
            parameters: vec![ValueParameter {
                ty: 1,
                mode: Mode::Own,
                span: sp(10, 14),
            }],
            uses: vec![field_values::ValueUse {
                field: Some(0),
                parameter: 0,
                span: sp(20, 24),
            }],
        };
        assert!(matches!(
            field_values::check(&fv),
            Err(Failure::Unsupported(_))
        ));

        // field_reborrow: 未解析字段类型须返回 Unsupported。
        let fr = field_reborrow::Input {
            source_len: 80,
            types: vec![TypeClass::PureMoveOnly, unresolved],
            root: field_reborrow::Root::LocalOwner {
                ty: 0,
                span: sp(18, 22),
            },
            fields: vec![field_reborrow::FieldDecl {
                field: Field {
                    owner: 0,
                    ty: 1,
                    span: sp(2, 4),
                },
                mutable: false,
            }],
            parameters: [ValueParameter {
                ty: 1,
                mode: Mode::Shared,
                span: sp(8, 12),
            }],
            arguments: [field_reborrow::Argument {
                field: 0,
                place: sp(30, 38),
                ampersand: None,
            }],
        };
        assert!(matches!(
            field_reborrow::check(&fr),
            Err(Failure::Unsupported(_))
        ));

        // return_origin: 未解析返回类型须返回 Unsupported。
        let sig = |from: usize, base: usize| return_origin::Signature {
            parameters: [
                return_origin::Formal {
                    ty: 0,
                    mode: Mode::Shared,
                    span: sp(base, base + 2),
                },
                return_origin::Formal {
                    ty: 0,
                    mode: Mode::Shared,
                    span: sp(base + 3, base + 5),
                },
            ],
            from,
            result: 1,
        };
        let ro = return_origin::Input {
            source_len: 100,
            types: vec![TypeClass::PureMoveOnly, unresolved],
            fields: vec![return_origin::Field {
                owner: 0,
                ty: 1,
                span: sp(2, 6),
                stable: true,
            }],
            leaf: sig(0, 10),
            returned: return_origin::FieldReturn {
                root: 0,
                field: 0,
                span: sp(20, 28),
            },
            wrapper: sig(0, 30),
            exits: vec![return_origin::Forward {
                arguments: [0, 1],
                span: sp(40, 50),
            }],
        };
        assert!(matches!(
            return_origin::check(&ro),
            Err(Failure::Unsupported(_))
        ));
    }
}

#[test]
fn f02_non_owned_roots_refuse_cleanup_and_trace_inference() {
    for (root, mutable) in [
        (Root::Shared, false),
        (Root::Exclusive, true),
        (Root::Captured, false),
    ] {
        let cfg = Input {
            source_len: 40,
            types: vec![TypeClass::LexicalResource],
            callees: vec![],
            locals: vec![Local {
                ty: 0,
                scoped: false,
                root,
                mutable,
            }],
            entry: 0,
            blocks: vec![Block {
                statements: vec![Statement {
                    op: Op::Init(0),
                    span: sp(0, 4),
                }],
                edge: Edge::Return,
                span: sp(0, 16),
            }],
        };
        assert!(
            matches!(flow_flags(&cfg), Err(Failure::Unsupported(_))),
            "flow_flags must refuse non-owned root {root:?}"
        );
        assert!(
            matches!(trace::all_returns(&cfg), Err(Failure::Unsupported(_))),
            "trace::all_returns must refuse non-owned root {root:?}"
        );
    }
}

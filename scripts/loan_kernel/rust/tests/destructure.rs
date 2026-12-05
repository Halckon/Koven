//! 字段下标标识入口已有的分量，模式顺序只决定新绑定的声明顺序。
use koven_offline_kernel::Failure;
use koven_offline_kernel::destructure::{Input, Outcome, ValueUse, check};
use koven_offline_kernel::input::{Span, TypeClass::*};

fn at(start: usize) -> Span {
    Span {
        start,
        end: start + 1,
    }
}

fn use_at(field: Option<usize>, start: usize) -> ValueUse {
    ValueUse {
        field,
        span: at(start),
        parameter: at(80),
    }
}

fn pair(uses: Vec<ValueUse>) -> Input {
    Input {
        source_len: 100,
        prior_handoff: None,
        initializer: at(20),
        copy: false,
        fields: vec![(at(1), LexicalResource), (at(3), LexicalResource)],
        bindings: vec![1, 0],
        uses,
    }
}

#[test]
fn reversed_pattern_preserves_each_resource_and_changes_only_exit_order() {
    let mut input = pair(vec![]);
    assert_eq!(
        check(&input),
        Ok(Outcome::Accepted {
            handoffs: vec![],
            drops: vec![0, 1]
        })
    );
    input.bindings.reverse();
    assert_eq!(
        check(&input),
        Ok(Outcome::Accepted {
            handoffs: vec![],
            drops: vec![1, 0]
        })
    );
    input.uses.push(use_at(Some(1), 30));
    assert_eq!(
        check(&input),
        Ok(Outcome::Accepted {
            handoffs: vec![(1, at(30))],
            drops: vec![0]
        })
    );
    input.uses.push(use_at(Some(0), 40));
    assert_eq!(
        check(&input),
        Ok(Outcome::Accepted {
            handoffs: vec![(1, at(30)), (0, at(40))],
            drops: vec![]
        })
    );
}

#[test]
fn copying_keeps_the_source_and_all_bindings_reusable() {
    let mut input = pair(vec![
        use_at(None, 30),
        use_at(Some(1), 40),
        use_at(None, 50),
        use_at(Some(1), 60),
    ]);
    input.copy = true;
    // 类型可以在使用它的函数之后声明。
    input.fields = vec![(at(85), Copyable), (at(87), Copyable)];
    for prior in [None, Some(at(19))] {
        input.prior_handoff = prior;
        assert_eq!(
            check(&input),
            Ok(Outcome::Accepted {
                handoffs: vec![],
                drops: vec![]
            })
        );
    }
}

#[test]
fn prior_move_rejects_before_bindings_can_transfer_or_drop_the_same_resources_again() {
    let mut input = pair(vec![use_at(Some(0), 30)]);
    input.prior_handoff = Some(at(19));
    let rejected = Ok(Outcome::Rejected {
        primary: at(20),
        origin: at(19),
        parameter: None,
    });
    assert_eq!(check(&input), rejected);

    // 即使没有词法资源，也在解构处拒绝，优先于后续再次使用根。
    input.fields = vec![(at(1), PureMoveOnly), (at(3), Copyable)];
    input.uses.push(use_at(None, 40));
    assert_eq!(check(&input), rejected);
}

#[test]
fn even_a_copy_requires_a_valid_prior_argument_before_the_initializer() {
    let mut input = pair(vec![]);
    input.copy = true;
    input.fields = vec![(at(1), Copyable), (at(3), Copyable)];
    for span in [
        Span { start: 10, end: 10 },
        Span { start: 19, end: 21 },
        at(22),
        at(100),
    ] {
        input.prior_handoff = Some(span);
        assert!(matches!(check(&input), Err(Failure::Invalid(_))));
    }
}

#[test]
fn consume_moves_the_root_once_but_a_copyable_binding_stays_reusable() {
    let mut input = pair(vec![
        use_at(Some(0), 30),
        use_at(Some(0), 40),
        use_at(Some(1), 50),
    ]);
    input.fields[0].1 = Copyable;
    input.fields[1].1 = PureMoveOnly;
    assert_eq!(
        check(&input),
        Ok(Outcome::Accepted {
            handoffs: vec![],
            drops: vec![]
        })
    );
    input.uses.push(use_at(None, 60));
    assert_eq!(
        check(&input),
        Ok(Outcome::Rejected {
            primary: at(60),
            origin: at(20),
            parameter: Some(at(80))
        })
    );
}

#[test]
fn repeated_binding_move_reports_its_first_call_and_current_parameter() {
    for class in [PureMoveOnly, LexicalResource] {
        let mut input = pair(vec![
            use_at(Some(0), 30),
            use_at(Some(1), 40),
            use_at(Some(0), 50),
            use_at(None, 60),
        ]);
        input.fields[0].1 = class;
        input.uses[2].parameter = at(90);
        assert_eq!(
            check(&input),
            Ok(Outcome::Rejected {
                primary: at(50),
                origin: at(30),
                parameter: Some(at(90))
            })
        );
    }
}

#[test]
fn split_requires_a_nonempty_bijection_and_resolved_consistent_capabilities() {
    let mut input = pair(vec![]);
    input.prior_handoff = Some(at(10));
    for bindings in [vec![0], vec![0, 0], vec![0, 2], vec![0, 1, 1]] {
        input.bindings = bindings;
        assert!(matches!(check(&input), Err(Failure::Invalid(_))));
    }
    input.bindings.clear();
    input.fields.clear();
    input.copy = true;
    assert!(matches!(check(&input), Err(Failure::Invalid(_))));
    let mut input = pair(vec![]);
    input.prior_handoff = Some(at(10));
    input.copy = true;
    assert!(matches!(check(&input), Err(Failure::Invalid(_))));
    input.copy = false;
    input.fields = vec![(at(1), Copyable), (at(3), Copyable)];
    assert!(matches!(check(&input), Err(Failure::Invalid(_))));
    for class in [Unknown, Error] {
        input.fields[1].1 = class;
        assert!(matches!(check(&input), Err(Failure::Unsupported(_))));
    }
}

#[test]
fn malformed_input_cannot_publish_a_prefix_even_when_the_root_was_moved() {
    let mut input = pair(vec![use_at(None, 30), use_at(Some(2), 40)]);
    input.prior_handoff = Some(at(10));
    assert!(matches!(check(&input), Err(Failure::Invalid(_))));
    input.uses[1] = use_at(Some(1), 30);
    assert!(matches!(check(&input), Err(Failure::Invalid(_))));
    input.uses[1] = use_at(Some(1), 40);
    input.uses[1].parameter = at(100);
    assert!(matches!(check(&input), Err(Failure::Invalid(_))));
    input.uses = vec![use_at(Some(0), 20)];
    assert!(matches!(check(&input), Err(Failure::Invalid(_))));
    input.uses.clear();
    input.initializer.end = input.initializer.start;
    assert!(matches!(check(&input), Err(Failure::Invalid(_))));
    input.initializer = at(20);
    input.fields[1].0 = input.fields[0].0;
    assert!(matches!(check(&input), Err(Failure::Invalid(_))));
}

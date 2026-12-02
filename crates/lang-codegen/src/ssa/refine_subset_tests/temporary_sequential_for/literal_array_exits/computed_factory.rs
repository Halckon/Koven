//! Proof that a computed factory argument is the actual earlier caller Value.

use super::super::super::routing::from_same_producer;
use crate::ssa::model::{EntityId, Function, Instruction, Operation, Program};

pub(super) fn assert_computed_factory_argument(
    program: &Program,
    function: &Function,
    before: &[&Instruction],
    argument: EntityId,
) {
    let pick = program
        .module(function.id.module())
        .unwrap()
        .functions
        .iter()
        .find(|function| function.name.starts_with("koven.p.pick.d"))
        .expect("source-qualified Boolean producer");
    let [production] = before
        .iter()
        .filter(|row| {
            matches!(&row.operation,
                    Operation::DirectCall { callee, receiver: None, arguments, .. }
                        if *callee == pick.id && arguments.is_empty())
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("exactly one real Value producer before the factory");
    };
    let [produced @ EntityId::Value(_)] = production.results.as_slice() else {
        panic!("computed Boolean result");
    };
    assert!(from_same_producer(function, argument, *produced));
}

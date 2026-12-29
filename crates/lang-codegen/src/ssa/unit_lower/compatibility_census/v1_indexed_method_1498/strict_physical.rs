//! Source-qualified real SSA: original construction, bounds-checking place,
//! actual Shared receiver loan, selected member call, end then original drop.
use crate::ssa::{
    model::{EntityId, Function, LoanKind, Operation, Origin, Program, ScalarConstant},
    refine_subset_tests::from_same_producer,
};
use lang_frontend::source::Span;
pub(super) struct Sites {
    pub creation: Span,
    pub element: Span,
    pub index_at: Span,
    pub call_at: Span,
    pub method_at: Span,
    pub root_at: Span,
}
pub(super) fn assert_indexed_shared_member(program: &Program, caller: &Function, sites: Sites) {
    let Sites {
        creation,
        element,
        index_at,
        call_at,
        method_at,
        root_at,
    } = sites;
    let functions = || program.modules.iter().flat_map(|m| &m.functions);
    let [method] = functions()
        .filter(|f| f.origin == Origin::Source(method_at))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual selected source member")
    };
    let [construct] = caller
        .instructions
        .iter()
        .filter(|r| {
            r.origin == Origin::Source(creation)
                && matches!(r.operation, Operation::ContainerConstruct { .. })
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual source container creation")
    };
    let [owner @ EntityId::Value(_)] = construct.results.as_slice() else {
        panic!("actual unique owned container result")
    };
    let [constant] = caller
        .instructions
        .iter()
        .filter(|r| {
            r.origin == Origin::Source(index_at)
                && r.operation == Operation::Constant(ScalarConstant::Integer(0))
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual original zero index")
    };
    let [value @ EntityId::Value(_)] = constant.results.as_slice() else {
        panic!("actual index value")
    };
    let same = |actual, expected| from_same_producer(caller, actual, expected);
    let [project]=caller.instructions.iter().filter(|r|r.origin==Origin::Source(element) && matches!(r.operation,Operation::ContainerElementPlace{owner:actual,index} if same(actual,*owner) && same(EntityId::Value(index),*value))).collect::<Vec<_>>()[..] else{panic!("actual bounds-checking element place uses original owner and index")};
    let [place @ EntityId::Place(_)] = project.results.as_slice() else {
        panic!("actual place")
    };
    let [begin]=caller.instructions.iter().filter(|r|r.origin==Origin::Source(element) && matches!(r.operation,Operation::BorrowBegin{place:actual,kind:LoanKind::Shared} if same(EntityId::Place(actual),*place))).collect::<Vec<_>>()[..] else{panic!("one actual Shared element loan")};
    let [loan @ EntityId::Loan(_)] = begin.results.as_slice() else {
        panic!("actual shared loan")
    };
    let [call]=caller.instructions.iter().filter(|r|r.origin==Origin::Source(call_at) && matches!(&r.operation,Operation::DirectCall{callee,receiver:Some(actual),arguments} if *callee==method.id() && same(*actual,*loan) && arguments.is_empty())).collect::<Vec<_>>()[..] else{panic!("actual source-selected zero-argument member receives same exact loan")};
    let [end]=caller.instructions.iter().filter(|r|matches!(r.operation,Operation::BorrowEnd{loan:actual} if same(EntityId::Loan(actual),*loan))).collect::<Vec<_>>()[..] else {panic!("exactly one actual end of borrowed element")};
    let [drop]=caller.instructions.iter().filter(|r|matches!(r.operation,Operation::Drop{owner:actual} if same(EntityId::Value(actual),*owner))).collect::<Vec<_>>()[..] else{panic!("exactly one original container root Drop")};
    assert_eq!(drop.origin, Origin::Source(root_at));
    let rows = [construct, constant, project, begin, call, end, drop];
    println!(
        "actual strict indexed Shared chain={:?}",
        rows.map(|r| (r.id, r.block, &r.origin))
    );
    let [block] = caller
        .blocks
        .iter()
        .filter(|b| b.id == construct.block)
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual linear owner path")
    };
    assert!(rows.iter().all(|row| row.block == block.id));
    let order = rows.map(|row| {
        block
            .instructions
            .iter()
            .position(|&id| id == row.id)
            .unwrap()
    });
    assert!(
        order.windows(2).all(|w| w[0] < w[1]),
        "actual element retirement before root Drop {order:?}"
    );
}

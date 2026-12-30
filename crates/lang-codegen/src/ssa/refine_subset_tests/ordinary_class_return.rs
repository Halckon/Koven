//! Plain and lexical-resource owners live across an if: ordinary Refine and exact returns.
use lang_frontend::name_resolution::SymbolKind;

use super::{
    observe_routing,
    routing::{routes_from_entry, routes_with_sibling},
};
use crate::{
    native_tests::boxed_enum_tests::{
        assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
    },
    ssa::{
        model::{
            Edge, EntityId, Function, LoanId, Operation, PlaceId, Program, TerminatorKind, ValueId,
        },
        verify::verify_program,
    },
};

const CHOOSE: &str = r#"
class Packet(val first: Int, val second: Int, val label: String)
fun choose(stop: Boolean): Int {
    val packet = Packet(7, 11, "plain")
    if (stop) { return packet.first }
    return packet.second
}
"#;

const ENTRY: &str = r#"
fun entry(): Unit {
    if (choose(true) == 7) { println("early") }
    if (choose(false) == 11) { println("normal") }
}
"#;

#[derive(Clone, Copy, Default)]
struct ReturnTrace {
    owner: Option<ValueId>,
    place: Option<PlaceId>,
    loan: Option<LoanId>,
    read: Option<ValueId>,
    dropped: bool,
    field: Option<usize>,
}

impl ReturnTrace {
    fn on_edge(mut self, function: &Function, edge: &Edge) -> Self {
        assert!(self.loan.is_none(), "the field loan is local to its read");
        self.place = None;
        let target = function.block(edge.target).expect("actual edge target");
        assert_eq!(edge.arguments.len(), target.parameters.len());
        let rebind = |value| {
            let mut destinations =
                edge.arguments
                    .iter()
                    .zip(&target.parameters)
                    .filter_map(|(arg, parameter)| {
                        (*arg == EntityId::Value(value)).then_some(*parameter)
                    });
            let Some(EntityId::Value(mapped)) = destinations.next() else {
                panic!("tracked SSA value must be transported into the actual successor");
            };
            assert!(destinations.next().is_none(), "no duplicated edge value");
            mapped
        };
        if !self.dropped {
            self.owner = self.owner.map(rebind);
        }
        self.read = self.read.map(rebind);
        self
    }
}

fn assert_ordinary_returns(program: &Program, routes: &[String], inline: bool) {
    verify_program(program).expect("no use after drop, duplicate drop, or leaked owner");
    let choose: &Function = program.modules[0]
        .functions
        .iter()
        .find(|function| function.name.contains(".choose.d"))
        .expect("the selected ordinary choose function");
    assert!(routes.contains(&choose.name), "{routes:?}");
    let mut pending = vec![(choose.blocks[0].id, ReturnTrace::default())];
    let mut returns = [0, 0];
    let mut visits = 0;
    while let Some((block, mut trace)) = pending.pop() {
        visits += 1;
        assert!(visits <= 32, "bounded branch-only fixture");
        let block = choose.block(block).expect("block");
        for id in &block.instructions {
            let instruction = choose.instruction(*id).expect("instruction");
            let result = || {
                let [result] = instruction.results.as_slice() else {
                    panic!("expected one result: {instruction:?}");
                };
                *result
            };
            match &instruction.operation {
                Operation::HeapAllocate { .. } if !inline => {
                    let EntityId::Value(owner) = result() else {
                        panic!("heap owner")
                    };
                    assert!(trace.owner.replace(owner).is_none());
                }
                Operation::AggregateConstruct { fields, .. } if inline && fields.len() == 3 => {
                    let EntityId::Value(owner) = result() else {
                        panic!("inline owner")
                    };
                    assert!(trace.owner.replace(owner).is_none());
                }
                Operation::RootPlace { owner } if trace.owner == Some(*owner) => {
                    let EntityId::Place(place) = result() else {
                        panic!("exact owner root place")
                    };
                    trace.place = Some(place);
                }
                Operation::BorrowBegin { place, .. } if trace.place == Some(*place) => {
                    let EntityId::Loan(loan) = result() else {
                        panic!("exact owner root loan")
                    };
                    trace.loan = Some(loan);
                }
                Operation::HeapFieldRead { receiver, field } => {
                    assert!(!inline && trace.loan == Some(*receiver));
                    assert_eq!(trace.field, Some(*field));
                    let EntityId::Value(read) = result() else {
                        panic!("scalar field read")
                    };
                    assert!(!trace.dropped && trace.read.replace(read).is_none());
                }
                Operation::AggregateProject { aggregate, field } if inline => {
                    assert_eq!(trace.owner, Some(*aggregate));
                    assert_eq!(trace.field, Some(*field));
                    let EntityId::Value(read) = result() else {
                        panic!("scalar field read")
                    };
                    assert!(!trace.dropped && trace.read.replace(read).is_none());
                }
                Operation::BorrowEnd { loan } if trace.loan == Some(*loan) => {
                    trace.loan = None;
                }
                Operation::Drop { owner } => {
                    assert_eq!(trace.owner, Some(*owner));
                    assert!(trace.read.is_some() && trace.loan.is_none() && !trace.dropped);
                    trace.dropped = true;
                }
                _ => {}
            }
        }
        match &block.terminator.as_ref().expect("terminator").kind {
            TerminatorKind::Return { values } => {
                assert!(trace.dropped);
                assert_eq!(
                    values.as_slice(),
                    &[trace.read.expect("returned field read")]
                );
                let field = trace.field.expect("selected path");
                returns[field - usize::from(inline)] += 1;
            }
            TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } => {
                assert!(
                    trace.owner.is_some()
                        && trace.read.is_none()
                        && !trace.dropped
                        && trace.field.is_none(),
                    "exact owner live before split"
                );
                for (index, edge) in [when_true, when_false].into_iter().enumerate() {
                    let mut next = trace.on_edge(choose, edge);
                    next.field = Some(index + usize::from(inline));
                    pending.push((edge.target, next));
                }
            }
            TerminatorKind::Branch(edge) => {
                pending.push((edge.target, trace.on_edge(choose, edge)))
            }
            other => panic!("unexpected terminal shape: {other:?}"),
        }
    }
    assert_eq!(returns, [1, 1], "check both actual CFG histories");
}

fn assert_source_layouts(choose: &str, inline: bool) {
    let file = format!("{choose}{ENTRY}");
    let (program, routes) = routes_from_entry(&file, "entry");
    assert_ordinary_returns(
        &program.expect("ordinary rooted single source"),
        &routes,
        inline,
    );

    let caller = format!("import q.choose\n{ENTRY}");
    let (program, routes) = routes_with_sibling(&caller, choose, false);
    assert_ordinary_returns(
        &program.expect("ordinary cross-file source set"),
        &routes,
        inline,
    );
}

#[test]
fn ordinary_class_early_return_refines_and_retires_the_owner_on_both_paths() {
    assert_source_layouts(CHOOSE, false);
    let file = format!("{CHOOSE}{ENTRY}");
    let unit = UnitSource::analyze("ordinary-class-return.ko", &file).unwrap();
    unit.assert_frontend_clean();
    let (lowered, routes) =
        observe_routing(|| unit.lower_entry(unit.declaration("entry", SymbolKind::Function)));
    let (program, entry) = lowered.expect("ordinary in-memory entry");
    assert_ordinary_returns(&program, &routes, false);
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    // The literal payload needs no allocation and the class has no deinit.
    let output = run_counted_allocations_in_order(&llvm, &[0, 1]);
    assert_success(&output, b"early\nnormal\n");
}

#[test]
fn lexical_resource_scalar_early_return_refines_with_exact_owner_on_both_edges() {
    let ordinary = CHOOSE
        .replace(
            "class Packet(val first: Int, val second: Int, val label: String)",
            r#"class Packet(val first: Int, val second: Int) { deinit() { println("release") } }"#,
        )
        .replace(r#"Packet(7, 11, "plain")"#, "Packet(7, 11)");
    assert_source_layouts(&ordinary, false);

    let inline = CHOOSE
        .replace(
            "class Packet(val first: Int, val second: Int, val label: String)",
            r#"class Guard() { deinit() { println("release") } }
value class Packet(private val guard: Guard, val first: Int, val second: Int)"#,
        )
        .replace(r#"Packet(7, 11, "plain")"#, "Packet(Guard(), 7, 11)");
    assert_source_layouts(&inline, true);
}

#[test]
fn plain_long_factory_route_does_not_admit_other_constructor_families() {
    const SOURCE: &str = r#"
class LongOwner(val n: Long)
class IntOwner(val n: Int)
class TwoLongs(val a: Long, val b: Long)
fun renamed(): LongOwner = LongOwner(9L)
fun intFactory(): IntOwner = IntOwner(9)
fun parameterFactory(unused: Long): LongOwner = LongOwner(9L)
fun pairFactory(): TwoLongs = TwoLongs(9L, 7L)
fun entry(): Unit {
    val first = renamed()
    val second = intFactory()
    val third = parameterFactory(9L)
    val fourth = pairFactory()
    println("done")
}
"#;
    let (program, routes) = routes_from_entry(SOURCE, "entry");
    let program = program.expect("legal ordinary constructor families");
    verify_program(&program).expect("all constructor routes must still verify");
    let [entry] = program
        .modules
        .iter()
        .flat_map(|module| &module.functions)
        .filter(|function| function.name.starts_with("koven.p.entry.d"))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual caller")
    };
    for (name, refined) in [
        ("renamed", true),
        ("intFactory", false),
        ("parameterFactory", false),
        ("pairFactory", false),
    ] {
        let prefix = format!("koven.p.{name}.d");
        let [actor] = program
            .modules
            .iter()
            .flat_map(|module| &module.functions)
            .filter(|function| function.name.starts_with(&prefix))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual actor {name}")
        };
        assert_eq!(
            entry
                .instructions
                .iter()
                .filter(|row| matches!(
                    row.operation, Operation::DirectCall { callee, .. } if callee == actor.id()
                ))
                .count(),
            1,
            "one actual call of {name}"
        );
        assert_eq!(routes.contains(&actor.name), refined, "{name}: {routes:?}");
    }
}

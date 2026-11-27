use crate::{
    native_tests::boxed_enum_tests::unit_source::UnitSource,
    ssa::model::{ClosureCaptureOperand, EntityId, Function, Operation, TerminatorKind},
};
use lang_frontend::name_resolution::SymbolKind;

const SOURCE: &str = "fun run(flags: List<Int>) { var g: move () -> Unit = move {}\nvar f: move () -> Unit = move {}\nfor (_ in flags) { block { f = move { g() } }\ng = move {} }\nval used = f() }";

#[test]
fn exact_prior_thin_capture_precedes_reset_and_drains_the_other_owner() {
    assert_eq!(SOURCE.len(), 170);
    for (file, unit) in [
        (
            "MemoryDocument",
            UnitSource::analyze("prior-thin.ko", SOURCE),
        ),
        (
            "Rooted",
            UnitSource::analyze_rooted("prior-thin.ko", SOURCE),
        ),
    ] {
        let unit = unit.unwrap();
        unit.assert_frontend_clean();
        let (program, run) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .unwrap_or_else(|error| {
                panic!(
                    "{file}: {error:?} at {:?}",
                    error.span.map(|s| unit.sources().slice(s))
                )
            });
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let function = program.module(run.module()).unwrap().function(run).unwrap();
        assert_physical_transport(function);
        let extra = SOURCE.replace("\ng = move {} }", "\ng = move {}\nval marker = 1 }");
        assert_ne!(extra, SOURCE);
        let near = if file == "Rooted" {
            UnitSource::analyze_rooted("prior-thin-extra.ko", &extra)
        } else {
            UnitSource::analyze("prior-thin-extra.ko", &extra)
        }
        .unwrap();
        near.assert_frontend_clean();
        assert!(
            near.lower_entry(near.declaration("run", SymbolKind::Function))
                .is_err(),
            "extra legal body statement must not receive the narrow carrier"
        );
    }
}

fn assert_physical_transport(function: &Function) {
    let one = |op: &crate::ssa::model::Instruction| {
        let [EntityId::Value(v)] = op.results.as_slice() else {
            panic!("actual owner");
        };
        EntityId::Value(*v)
    };
    let addresses: Vec<_> = function
        .instructions
        .iter()
        .filter(|i| matches!(i.operation, Operation::FunctionAddress { .. }))
        .collect();
    let initial_g = addresses
        .iter()
        .find(|i| i.origin.span().start() == SOURCE.find("move {}").unwrap())
        .unwrap();
    let initial_f = addresses
        .iter()
        .find(|i| i.origin.span().start() == SOURCE.match_indices("move {}").nth(1).unwrap().0)
        .unwrap();
    let reset: Vec<_> = addresses
        .iter()
        .filter(|i| i.origin.span().start() == SOURCE.rfind("move {}").unwrap())
        .collect();
    let [reset_first, reset_steady] = reset.as_slice() else {
        panic!("separate actual resets");
    };
    let forms: Vec<_> = function
        .instructions
        .iter()
        .filter_map(|i| {
            let Operation::ClosureConstruct { captures, .. } = &i.operation else {
                return None;
            };
            let [ClosureCaptureOperand::Owned(g)] = captures.as_slice() else {
                panic!("sole owned prior g");
            };
            Some((i, EntityId::Value(*g)))
        })
        .collect();
    let [(first, captured_initial), (steady, captured_prior)] = forms.as_slice() else {
        panic!("exact first and steady formations");
    };
    let edge = |i: &crate::ssa::model::Instruction| {
        let TerminatorKind::Branch(edge) = &function
            .block(i.block)
            .unwrap()
            .terminator
            .as_ref()
            .unwrap()
            .kind
        else {
            panic!("actual carry");
        };
        edge
    };
    let (entry, back) = (edge(first), edge(steady));
    assert_eq!(entry.target, back.target);
    let f_col = entry
        .arguments
        .iter()
        .position(|p| *p == one(first))
        .unwrap();
    let g_col = entry
        .arguments
        .iter()
        .position(|p| *p == one(reset_first))
        .unwrap();
    assert_ne!(f_col, g_col);
    assert_eq!(back.arguments[f_col], one(steady));
    assert_eq!(back.arguments[g_col], one(reset_steady));
    let header = function.block(entry.target).unwrap();
    let TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    } = &header.terminator.as_ref().unwrap().kind
    else {
        panic!("actual provider");
    };
    assert_eq!(when_true.target, steady.block);
    let through = |edge: &crate::ssa::model::Edge, value| {
        edge.arguments
            .iter()
            .position(|v| *v == value)
            .map_or(value, |p| {
                function.block(edge.target).unwrap().parameters[p]
            })
    };
    let first_block = function.block(first.block).unwrap();
    let (actual_body_entry, zero) = function
        .blocks
        .iter()
        .find_map(|b| {
            let TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } = &b.terminator.as_ref()?.kind
            else {
                return None;
            };
            (when_true.target == first_block.id).then_some((when_true, when_false))
        })
        .unwrap();
    assert_eq!(
        *captured_initial,
        through(actual_body_entry, one(initial_g))
    );
    assert_eq!(
        *captured_prior,
        through(when_true, header.parameters[g_col])
    );
    assert_ne!(*captured_prior, one(reset_steady));
    for (formed, reset, prior_f) in [
        (
            *first,
            *reset_first,
            through(actual_body_entry, one(initial_f)),
        ),
        (
            *steady,
            *reset_steady,
            through(when_true, header.parameters[f_col]),
        ),
    ] {
        let block = function.block(formed.block).unwrap();
        let pos = |id| block.instructions.iter().position(|op| *op == id).unwrap();
        let old_drops = block
            .instructions
            .iter()
            .filter_map(|id| {
                matches!(function.instruction(*id).unwrap().operation,
                Operation::Drop { owner } if EntityId::Value(owner) == prior_f)
                .then_some(pos(*id))
            })
            .collect::<Vec<_>>();
        let [retire] = old_drops.as_slice() else {
            panic!("only exact specialized prior f retires");
        };
        assert!(pos(formed.id) < *retire && *retire < pos(reset.id));
    }
    for (edge, g, f) in [
        (zero, one(initial_g), one(initial_f)),
        (
            when_false,
            header.parameters[g_col],
            header.parameters[f_col],
        ),
    ] {
        let exhausted = function.block(edge.target).unwrap();
        let carried_g = through(edge, g);
        let carried_f = through(edge, f);
        let ops: Vec<_> = exhausted
            .instructions
            .iter()
            .map(|i| &function.instruction(*i).unwrap().operation)
            .collect();
        let [
            Operation::BorrowEnd { .. },
            Operation::Drop { owner: g },
            Operation::CallableInvoke { callable, .. },
            Operation::Drop { owner: f },
        ] = ops.as_slice()
        else {
            panic!("actual provider end then separate g and f terminal");
        };
        assert_eq!(EntityId::Value(*g), carried_g);
        assert_eq!(EntityId::Value(*callable), carried_f);
        assert_ne!(g, f);
        assert_eq!(f, callable);
    }
}

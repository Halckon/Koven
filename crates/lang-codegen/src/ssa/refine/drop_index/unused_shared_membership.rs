//! ClosedUnusedShared checks presence, never unique selection. Both existing
//! immutable Unit indices include ambiguous keys, so absence stays fail-closed.
use super::RefineDropIndex;
use lang_frontend::type_checking::{CompilationUnitTypes, UnitExpressionId};

impl RefineDropIndex {
    pub(in crate::ssa::refine) fn closed_unused_shared_typed_absent(
        &self,
        typed: &CompilationUnitTypes,
        expression: UnitExpressionId,
    ) -> bool {
        #[cfg(test)]
        work::observe(|counts| {
            if self.r05_typed_effects.get().is_none() {
                counts.effects += typed.constructions().len() + typed.ownership_primitives().len();
            }
            counts.effect_probes += 1;
        });
        if self.r05_typed_effect_present(typed, expression) {
            return false;
        }
        #[cfg(test)]
        work::observe(|counts| {
            if self.r06_projections.get().is_none() {
                counts.projections += typed.aggregate_projections().len();
            }
            counts.projection_probes += 1;
        });
        !self.r06_projection_present(typed, expression)
    }
}

#[cfg(test)]
mod work {
    use std::{cell::Cell, fmt::Write};

    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub(super) struct Counts {
        pub(super) effects: usize,
        pub(super) projections: usize,
        pub(super) effect_probes: usize,
        pub(super) projection_probes: usize,
    }

    thread_local! {
        static WORK: Cell<Option<Counts>> = const { Cell::new(None) };
    }

    pub(super) fn observe(update: impl FnOnce(&mut Counts)) {
        WORK.with(|work| {
            if let Some(mut value) = work.get() {
                update(&mut value);
                work.set(Some(value));
            }
        });
    }

    fn measure(action: impl FnOnce()) -> Counts {
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                WORK.with(|work| work.set(None));
            }
        }
        WORK.with(|work| assert!(work.replace(Some(Counts::default())).is_none()));
        let _reset = Reset;
        action();
        WORK.with(|work| work.take().unwrap())
    }

    #[test]
    fn closed_unused_shared_block_queries_reuse_actual_unit_membership() {
        use crate::{
            native_tests::boxed_enum_tests::unit_source::UnitSource,
            ssa::{model::Operation, refine::observe_routing},
        };
        use lang_frontend::name_resolution::SymbolKind;
        let count = |size| {
            let mut source = String::from("class P(val x: Int)\n");
            // Separate uncalled declarations supply actual typed rows, none
            // related to the selected scalar function. Their population grows
            // with the number of expressions in that function.
            for i in 0..size {
                writeln!(source, "fun unrelated{i}(): Int {{ val p = P(1); var n = 7; val old = replace(&n, 2); return p.x + old }}").unwrap();
            }
            source += "fun f(limit: Int, text: String): Int { var i = 0; loop { ";
            for _ in 0..size {
                source += "i = i + 1; ";
            }
            source += "if (i >= limit) { break } }; return i }";
            let unit = UnitSource::analyze("closed-unused-shared-work.ko", &source).unwrap();
            unit.assert_frontend_clean();
            let typed = unit.types();
            assert_eq!(typed.constructions().len(), size);
            assert_eq!(typed.ownership_primitives().len(), size);
            assert_eq!(typed.aggregate_projections().len(), size);
            let counts = measure(|| {
                let (lowered, routes) = observe_routing(|| {
                    unit.lower_entry(unit.declaration("f", SymbolKind::Function))
                });
                let (program, entry) = lowered.expect("ordinary scalar loop");
                crate::ssa::verify::verify_program(&program).unwrap();
                crate::llvm::render_verified_program(&program).unwrap();
                let function = program
                    .module(entry.module())
                    .unwrap()
                    .function(entry)
                    .unwrap();
                assert!(routes.contains(&function.name), "{routes:?}");
                assert_eq!(
                    function
                        .instructions
                        .iter()
                        .filter(|inst| matches!(
                            inst.operation,
                            Operation::CheckedArithmetic { .. }
                        ))
                        .count(),
                    size
                );
            });
            // Count only this proof's actual cold-cache row visits and probes,
            // not walltime, parsing, unrelated lowering, or hash-map internals.
            assert_eq!(counts.effects, 2 * size, "one typed effect index build");
            assert_eq!(counts.projections, size, "one typed projection index build");
            assert_eq!(counts.effect_probes, counts.projection_probes);
            assert!(
                counts.effect_probes >= 4 * size,
                "actual expression membership probes"
            );
            counts
        };
        let small = count(8);
        let large = count(16);
        assert_eq!(large.effects, 2 * small.effects);
        assert_eq!(large.projections, 2 * small.projections);
        assert!(large.effect_probes > small.effect_probes);
        assert!(large.effect_probes <= 2 * small.effect_probes);
    }
}

use super::*;

#[test]
fn loop_phi_completed_body_edges_use_the_replacement_environment() {
    use lang_frontend::ownership_checking::{
        CleanupCaptureValue, CleanupCondition, IterationPhiBoundary, IterationPhiIncomingKind,
    };
    for (transfer, boundary) in [
        ("", IterationPhiBoundary::Header),
        ("continue", IterationPhiBoundary::Header),
        ("break", IterationPhiBoundary::Exit),
    ] {
        let (sources, parsed, owned) = checked(&format!(
            "fun read(xs: List<Int>) {{}}\nfun run(own xs: List<Int>, own ys: List<Int>, flags: List<Boolean>) {{
                var f: () -> Unit = {{ read(xs) }}
                for (_ in flags) {{ f = ({{ read(ys) }})\n{transfer} }}
                val used = f()
            }}"
        ));
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        let names = unit_local_names(&sources, &parsed, &standard_environments().0);
        let f = names
            .symbols()
            .iter()
            .find(|symbol| sources.slice(symbol.span()).unwrap() == "f")
            .unwrap()
            .id();
        let plan = &owned.iterations()[0];
        let incoming = plan
            .closure_phi_incomings()
            .iter()
            .find(|incoming| {
                incoming.boundary() == boundary
                    && matches!(
                        (transfer, incoming.kind()),
                        ("", IterationPhiIncomingKind::Fallthrough)
                            | ("continue", IterationPhiIncomingKind::Continue(_))
                            | ("break", IterationPhiIncomingKind::Break(_))
                    )
            })
            .unwrap();
        let phi = plan
            .closure_phis()
            .iter()
            .find(|phi| phi.boundary() == boundary && phi.symbol() == f)
            .unwrap();
        let binding = incoming
            .bindings()
            .iter()
            .find(|binding| binding.target() == phi.owner())
            .unwrap();
        assert_eq!(
            owned.cleanup_conditions().get(binding.available_when()),
            Some(&CleanupCondition::Always)
        );
        let mut selected = 0;
        for origin in phi.origins() {
            let input = binding
                .origins()
                .iter()
                .find(|input| input.target() == origin.selector())
                .unwrap();
            let text = sources
                .slice(
                    parsed
                        .ast()
                        .expressions()
                        .get(origin.closure())
                        .unwrap()
                        .span(),
                )
                .unwrap();
            if text.contains("read(ys)") {
                assert_eq!(
                    owned.cleanup_conditions().get(input.condition()),
                    Some(&CleanupCondition::Always)
                );
                assert_eq!(input.environments().len(), 1);
                let source = &input.environments()[0].sources()[0];
                assert_eq!(source.target(), Some(origin.sources()[0].owner()));
                assert!(matches!(source.value(), CleanupCaptureValue::Owner(_)));
                selected += 1;
            } else {
                assert_eq!(
                    owned.cleanup_conditions().get(input.condition()),
                    Some(&CleanupCondition::Never)
                );
            }
        }
        assert_eq!(selected, 1, "{transfer}");
    }
}

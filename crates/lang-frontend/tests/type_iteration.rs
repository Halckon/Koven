//! SPEC-0179：compiler-bound 借用迭代的 Phase 2 契约。
//! 原八组同源测试及事实已由 type_iteration_unit 的双入口固定 oracle 承接；
//! 名称失败后，Unit 恢复仍不得级联诊断或发布 provider。
#[path = "type_iteration/map_binding_controls/analysis.rs"]
mod map_binding_analysis;

use lang_frontend::{
    analysis::{UnitSourceDescriptor, analyze_parsed_unit_names, analyze_unit_recovery},
    source::SourceMap,
    type_checking::standard_environments,
};

#[path = "support/parser_test_assertions.rs"]
mod parser_test_assertions;

#[path = "type_iteration/map_borrowed.rs"]
mod map_borrowed;

#[path = "type_iteration/map_binding_controls.rs"]
mod map_binding_controls;

#[path = "type_iteration/pattern_recovery_neighbors.rs"]
mod pattern_recovery_neighbors;

#[test]
fn upstream_errors_inside_element_types_do_not_publish_recovery_plans() {
    for rooted in [false, true] {
        let mut sources = SourceMap::new();
        let source = sources
            .add_source(
                "poison.ko",
                "fun run(xs: List<Missing>) { for (n in xs) {} }",
            )
            .unwrap();
        let parsed = parser_test_assertions::parse_file_twice(&sources, source, "poison");
        let (names, types) = standard_environments();
        let descriptor = if rooted {
            UnitSourceDescriptor::new("root", "poison.ko", source)
        } else {
            UnitSourceDescriptor::memory_document(source)
        };
        let snapshot =
            analyze_parsed_unit_names(sources, vec![(descriptor, parsed)], names).unwrap();
        let [diagnostic] = snapshot.names().diagnostics() else {
            panic!("one name error: {:?}", snapshot.names().diagnostics());
        };
        assert_eq!(
            snapshot.sources().slice(diagnostic.primary_span()),
            Ok("Missing")
        );
        assert!(snapshot.validated_names().is_none());
        let (typed, owned) = analyze_unit_recovery(&snapshot, &types).unwrap();
        assert!(
            typed.body_diagnostics().is_empty(),
            "no iteration cascade: {:?}",
            typed.diagnostics()
        );
        assert!(typed.sequential_iterations().is_empty());
        assert!(owned.iterations().is_empty());
        assert!(typed.validate().is_err());
        assert!(owned.validate().is_err());
    }
}

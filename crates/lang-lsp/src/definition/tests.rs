use lang_frontend::{
    lexer::lex,
    name_resolution::{
        SourceUnitId, SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names,
    },
    parser::{ParsedFile, parse_file},
    source::{SourceId, SourceMap},
    type_checking::{check_compilation_unit_types, standard_environments},
};

use crate::analysis::analyze;

use super::UnitDefinitionIndex;

#[test]
fn indexes_declarations_names_types_enum_cases_later_locals_and_null_targets() {
    let source = "enum class Choice { First; }\n\
        fun choose(): Choice = Choice.First\n\
        fun later(): Unit {\n\
            val before = deferred\n\
            val deferred = 1\n\
        }\n\
        fun identity(choice: Choice): Choice = choice\n\
        fun external(value: List<Int>): Unit {}\n\
        fun missingUse(): Unit = missing";
    let analysis = analyze("file:///names.ko", source).expect("analysis");

    assert_target(source, &analysis, "Choice", 1, "Choice", 0);
    assert_target(source, &analysis, "Choice", 2, "Choice", 0);
    assert_target(source, &analysis, "First", 1, "First", 0);
    assert_target(source, &analysis, "deferred", 0, "deferred", 1);
    assert_target(source, &analysis, "choice", 1, "choice", 0);
    assert_no_target(source, &analysis, "List", 0);
    assert_no_target(source, &analysis, "missing", 1);
}

#[test]
fn typed_calls_and_fields_narrow_overload_and_member_targets() {
    let source = "class Holder(val field: Int) { fun read(): Int = this.field }\n\
        fun pick(value: Int): Int = value\n\
        fun pick(value: String): String = value\n\
        fun failed(): Int = pick(true)\n\
        fun use(holder: Holder): Int = holder.read() + pick(1)";
    let analysis = analyze("file:///typed.ko", source).expect("analysis");

    assert_target(source, &analysis, "field", 1, "field", 0);
    assert_target(source, &analysis, "read", 1, "read", 0);
    assert_target(source, &analysis, "pick", 3, "pick", 0);

    let failed = occurrence(source, "pick", 2);
    let targets = analysis.1.definitions().targets_at(
        source_unit(analysis.1.name_snapshot().names(), analysis.0),
        failed,
    );
    assert_eq!(targets.len(), 2);
    assert_eq!(targets[0].span.start(), occurrence(source, "pick", 0));
    assert_eq!(targets[1].span.start(), occurrence(source, "pick", 1));
}

#[test]
fn component_method_definition_requires_a_declared_method() {
    let source = "value class Pair(val field: Int)\n\
        value class Explicit(val field: Int) { fun component1(): Int = this.field }\n\
        fun missing(pair: Pair): Int = pair.component1()\n\
        fun existing(value: Explicit): Int = value.component1()";
    let analysis = analyze("file:///components.ko", source).expect("analysis");

    assert_no_target(source, &analysis, "component1", 1);
    assert_target(source, &analysis, "component1", 2, "component1", 0);
    assert_target(source, &analysis, "field", 2, "field", 1);
}

#[test]
fn indexes_call_after_utf16_surrogate_content() {
    let source = "fun target(): Unit {}\nfun use(): Unit { /* 😀 */ target() }";
    let analysis = analyze("file:///unicode.ko", source).expect("analysis");

    assert_target(source, &analysis, "target", 1, "target", 0);
}

#[test]
fn unit_typed_facts_narrow_overloads_and_cross_file_members() {
    let provider_source = "package lib\n\
        public class Holder(val field: Int) { fun read(): Int = this.field }\n\
        public fun pick(item: Int): Int = item\n\
        public fun pick(item: String): String = item";
    let consumer_source = "package app\nimport lib.Holder\nimport lib.pick\n\
        fun failed(): Int = pick(true)\n\
        fun use(holder: Holder): Int = holder.read() + holder.field + pick(1)";
    let mut sources = SourceMap::new();
    let (provider_id, provider) = parsed(&mut sources, "provider.ko", provider_source);
    let (consumer_id, consumer) = parsed(&mut sources, "consumer.ko", consumer_source);
    // UnitDefinitionIndex consumes ParsedFile in canonical SourceUnitId order, not caller order.
    let parsed = vec![consumer, provider];
    let inputs = [
        SourceUnitInput::new("root", "app/use.ko", consumer_id, &parsed[0]),
        SourceUnitInput::new("root", "lib/api.ko", provider_id, &parsed[1]),
    ];
    let (name_environment, type_environment) = standard_environments();
    let unit_index = index_compilation_unit(&sources, &inputs).expect("unit index");
    let names = resolve_compilation_unit_names(&sources, &inputs, &unit_index, &name_environment)
        .expect("unit names");
    let validated_names = names.clone().validate().expect("validated names");
    let typed =
        check_compilation_unit_types(&sources, &inputs, &validated_names, &type_environment)
            .expect("unit types");
    let definitions =
        UnitDefinitionIndex::build(&parsed, &names, Some(&typed)).expect("definitions");
    let provider_unit = source_unit(&names, provider_id);
    let consumer_unit = source_unit(&names, consumer_id);

    assert_unit_target(
        &definitions,
        consumer_unit,
        occurrence(consumer_source, "pick", 2),
        provider_unit,
        occurrence(provider_source, "pick", 0),
    );
    assert_unit_target(
        &definitions,
        consumer_unit,
        occurrence(consumer_source, "read", 0),
        provider_unit,
        occurrence(provider_source, "read", 0),
    );
    assert_unit_target(
        &definitions,
        consumer_unit,
        occurrence(consumer_source, "field", 0),
        provider_unit,
        occurrence(provider_source, "field", 0),
    );

    let failed = definitions.targets_at(consumer_unit, occurrence(consumer_source, "pick", 1));
    assert_eq!(failed.len(), 2);
    assert_eq!(failed[0].source_unit, provider_unit);
    assert_eq!(
        failed[0].span.start(),
        occurrence(provider_source, "pick", 0)
    );
    assert_eq!(failed[1].source_unit, provider_unit);
    assert_eq!(
        failed[1].span.start(),
        occurrence(provider_source, "pick", 1)
    );
}

/// SPEC-1332：扩展调用与扩展属性读取跳到所选扩展，与同名 local 的引用集合互不相交；
/// 因此重命名 local 不会改到扩展调用，反之亦然。
#[test]
fn extension_uses_and_same_named_locals_keep_separate_identities() {
    let provider_source = "package lib\nborrow fun String.trim(): String = this.clone()\n\
        val String.width: Int get() = 1";
    let consumer_source = "package app\nimport lib.*\n\
        fun use(a: String): Int { val trim = 1; val b = a.trim(); return trim + a.width }";
    let mut sources = SourceMap::new();
    let (provider_id, provider) = parsed(&mut sources, "provider.ko", provider_source);
    let (consumer_id, consumer) = parsed(&mut sources, "consumer.ko", consumer_source);
    let parsed = vec![consumer, provider];
    let inputs = [
        SourceUnitInput::new("root", "app/use.ko", consumer_id, &parsed[0]),
        SourceUnitInput::new("root", "lib/api.ko", provider_id, &parsed[1]),
    ];
    let (name_environment, mut type_environment) = standard_environments();
    type_environment
        .authorize_text_source(&sources, provider_id)
        .expect("trusted source");
    let unit_index = index_compilation_unit(&sources, &inputs).expect("unit index");
    let names = resolve_compilation_unit_names(&sources, &inputs, &unit_index, &name_environment)
        .expect("unit names");
    let validated = names.clone().validate().expect("validated names");
    let typed = check_compilation_unit_types(&sources, &inputs, &validated, &type_environment)
        .expect("unit types");
    assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    let definitions =
        UnitDefinitionIndex::build(&parsed, &names, Some(&typed)).expect("definitions");
    let provider_unit = source_unit(&names, provider_id);
    let consumer_unit = source_unit(&names, consumer_id);
    for (name, index) in [("trim", 1), ("width", 0)] {
        assert_unit_target(
            &definitions,
            consumer_unit,
            occurrence(consumer_source, name, index),
            provider_unit,
            occurrence(provider_source, name, 0),
        );
    }
    let plan = definitions
        .plan_rename_at(
            consumer_unit,
            occurrence(consumer_source, "trim", 0),
            &sources,
        )
        .expect("rename plan")
        .expect("renamable local");
    assert_eq!(
        plan.occurrences
            .iter()
            .map(|target| (target.source_unit, target.span.start()))
            .collect::<Vec<_>>(),
        [0, 2].map(|index| (consumer_unit, occurrence(consumer_source, "trim", index)))
    );
}

fn assert_target(
    source: &str,
    analysis: &(
        SourceId,
        crate::unit_analysis_snapshot::UnitAnalysisSnapshot,
    ),
    reference_name: &str,
    reference_index: usize,
    target_name: &str,
    target_index: usize,
) {
    let reference = occurrence(source, reference_name, reference_index);
    let target = occurrence(source, target_name, target_index);
    let unit = source_unit(analysis.1.name_snapshot().names(), analysis.0);
    let targets = analysis.1.definitions().targets_at(unit, reference);
    assert_eq!(
        targets.len(),
        1,
        "targets for {reference_name}[{reference_index}]"
    );
    assert_eq!(targets[0].span.start(), target);
    assert!(
        analysis
            .1
            .definitions()
            .targets_at(unit, reference + reference_name.len())
            .is_empty()
    );
}

fn assert_no_target(
    source: &str,
    analysis: &(
        SourceId,
        crate::unit_analysis_snapshot::UnitAnalysisSnapshot,
    ),
    name: &str,
    index: usize,
) {
    assert!(
        analysis
            .1
            .definitions()
            .targets_at(
                source_unit(analysis.1.name_snapshot().names(), analysis.0),
                occurrence(source, name, index)
            )
            .is_empty()
    );
}

fn assert_unit_target(
    definitions: &UnitDefinitionIndex,
    source_unit: SourceUnitId,
    reference: usize,
    target_unit: SourceUnitId,
    target: usize,
) {
    let targets = definitions.targets_at(source_unit, reference);
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0].source_unit, target_unit);
    assert_eq!(targets[0].span.start(), target);
}

fn parsed(sources: &mut SourceMap, name: &str, text: &str) -> (SourceId, ParsedFile) {
    let source = sources.add_source(name, text).expect("source");
    let lexed = lex(sources, source).expect("lex");
    let parsed = parse_file(sources, &lexed).expect("parse");
    assert!(
        parsed.diagnostics().is_empty(),
        "{:?}",
        parsed.diagnostics()
    );
    (source, parsed)
}

fn source_unit(
    names: &lang_frontend::name_resolution::CompilationUnitNames,
    source: SourceId,
) -> SourceUnitId {
    names
        .index()
        .source_units()
        .iter()
        .find(|unit| unit.source_id() == source)
        .expect("source unit")
        .id()
}

fn occurrence(source: &str, needle: &str, index: usize) -> usize {
    source
        .match_indices(needle)
        .nth(index)
        .map(|(offset, _)| offset)
        .unwrap_or_else(|| panic!("missing {needle}[{index}]"))
}

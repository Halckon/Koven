//! Shared source identity and assertions for Map replacement on three exits.
use lang_frontend::{ast::ExpressionId, parser::ParsedFile, source::SourceMap};

pub(super) fn expression(sources: &SourceMap, file: &ParsedFile, text: &str) -> ExpressionId {
    let found = file
        .ast()
        .expressions()
        .iter()
        .filter(|(_, n)| sources.slice(n.span()).is_ok_and(|s| s == text))
        .map(|(id, _)| id)
        .collect::<Vec<_>>();
    assert_eq!(found.len(), 1, "unique actual expression {text}");
    found[0]
}

// The same logical assertions consume each entry's own qualified IDs, never compare bare Unit symbols.
macro_rules! inspect_exit {
    ($owned:expr, $new:expr, $old:expr, $key:expr, $value:expr, $source:path, $action:ident, $exit:ident, $point:ident, $capture:expr, $transfer:expr, $saved:expr, $old_point:expr, $call:expr, $drop:ident) => {{
        let (owned, new, old, key, value) = ($owned, $new, $old, $key, $value);
        assert_eq!(owned.captures().len(), 2);
        for (closure, root) in [(old, if $capture == "value" { key } else { value }), (new, if $capture == "value" { value } else { key })] {
            let captured = owned.captures_of(closure).collect::<Vec<_>>();
            assert!(matches!(captured.as_slice(), [c] if c.source() == $source(root) && c.mode() == ClosureCaptureMode::Shared && c.effect() == ClosureCaptureEffect::Borrow), "actual lambda/root capture identity {captured:?}");
        }
        let [plan] = owned.map_iterations() else { panic!("one actual provider") };
        let exits = plan.exits().iter().filter(|e| match e.kind() {
            $exit::Break(_) => $transfer == "break", $exit::Continue(_) => $transfer == "continue", $exit::Return(_) => $transfer == "return", _ => false
        }).collect::<Vec<_>>();
        let [exit] = exits.as_slice() else { panic!("one actual transfer exit: {exits:?}") };
        let jump = match exit.kind() { $exit::Break(e) | $exit::Continue(e) | $exit::Return(e) => e, _ => unreachable!() };
        assert_eq!(exit.point(), $point::ControlTransfer(jump));
        let drops = owned.drops().iter().filter(|d| d.target() == $drop::Named($saved)).map(|d| d.point()).collect::<Vec<_>>();
        let expected = [$old_point, $point::ControlTransfer(jump), $point::CallReturn($call)];
        assert_eq!(drops.len(), expected.len(), "no overlong or duplicate closure drops: {drops:?}");
        for point in expected { assert_eq!(drops.iter().filter(|p| **p == point).count(), 1, "ASAP closure point {point:?}: {drops:?}"); }
        let actions = exit.actions();
        let positions = |test: &dyn Fn(&$action) -> bool| actions.iter().enumerate().filter(|(_, a)| test(a)).map(|(i, _)| i).collect::<Vec<_>>();
        let captures = positions(&|a| matches!(a, $action::EndCaptureLoan { closure, source, .. } if *closure == new && *source == $source(if $capture == "value" {value} else {key})));
        let keys = positions(&|a| matches!(a, $action::EndBinding { symbol, statement } if *symbol == key && *statement == plan.descriptor().statement()));
        let values = positions(&|a| matches!(a, $action::EndBinding { symbol, statement } if *symbol == value && *statement == plan.descriptor().statement()));
        let elements = positions(&|a| matches!(a, $action::EndElement(s) if *s == plan.descriptor().statement()));
        assert!(matches!((captures.as_slice(), keys.as_slice(), values.as_slice()), ([c],[k],[v]) if c < v && c < k && v < k), "capture→value→key at original Map transfer: {actions:?}");
        assert!(elements.is_empty(), "Map components use EndBinding, not Sequential EndElement: {actions:?}");
        let finishes = positions(&|a| matches!(a, $action::FinishProvider(s) if *s == plan.descriptor().statement()));
        let sources = positions(&|a| matches!(a, $action::EndSource(s) if *s == plan.descriptor().statement()));
        if $transfer == "continue" { assert!(finishes.is_empty() && sources.is_empty()); }
        else { assert!(matches!((finishes.as_slice(), sources.as_slice()), ([f],[s]) if keys[0] < *f && f < s), "finish then source: {actions:?}"); }
    }};
}

pub(super) fn old_declaration(
    sources: &SourceMap,
    file: &ParsedFile,
) -> lang_frontend::ast::StatementId {
    let found = file
        .ast()
        .statements()
        .iter()
        .filter(|(_, n)| {
            sources
                .slice(n.span())
                .is_ok_and(|t| t.starts_with("var saved:"))
        })
        .map(|(id, _)| id)
        .collect::<Vec<_>>();
    let [statement] = found.as_slice() else {
        panic!("one original saved declaration")
    };
    *statement
}

pub(super) use inspect_exit;

pub(super) fn replacement_body(component: &str, transfer: &str) -> String {
    let previous = if component == "key" { "value" } else { "key" };
    format!(
        "fun run(source: Map<String,String>, flag: Boolean): Unit {{ for ((key,value) in source) {{ var saved: () -> Unit = {{ read({previous}) }}; saved = ({{ read({component}) }}); if (flag) {{ {transfer} }}; saved() }} }}"
    )
}

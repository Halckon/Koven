//! Collect actual lowered SSA and LLVM without synthesizing owner evidence.
use super::*;

pub(super) fn lowering_error(sources: &SourceMap, error: crate::ssa::LoweringError) -> String {
    let origin = error
        .span
        .map(|span| (sources.source_name(span.source_id()), sources.slice(span)));
    format!("{error:?}; real source origin={origin:?}")
}

pub(super) fn observe(
    text: &str,
    unit: bool,
    stages: &mut Vec<String>,
) -> Result<Produced, String> {
    let mut sources = SourceMap::new();
    let source = step("source", sources.add_source("consume.ko", text), stages)?;
    let lexed = step("lex", lex(&sources, source), stages)?;
    let parsed = step("parse", parse_file(&sources, &lexed), stages)?;
    gate(
        "parse diagnostics",
        parsed.diagnostics().is_empty(),
        parsed.diagnostics(),
        stages,
    )?;
    let program = lower_source(&sources, &parsed, unit, stages)?;
    step(
        "verify SSA",
        crate::ssa::verify::verify_program(&program),
        stages,
    )?;
    // Read only the real program. Do not infer or manufacture owner identities.
    stages.push(format!(
        "actual SSA:\n{}",
        crate::ssa::render_program(&program)
    ));
    let llvm = step(
        "in-memory LLVM",
        crate::llvm::render_verified_program(&program),
        stages,
    )?;
    let headers: Vec<_> = llvm
        .lines()
        .filter(|line| line.starts_with("%koven.map.t"))
        .collect();
    stages.push(format!(
        "actual LLVM Map headers: {headers:?}; bytes={}",
        llvm.len()
    ));
    Ok(Produced {
        program,
        llvm,
        sources,
    })
}

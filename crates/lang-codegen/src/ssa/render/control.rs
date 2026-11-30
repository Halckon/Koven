//! Deterministic rendering for control flow and source locations.
use super::*;

pub(super) fn write_terminator(output: &mut String, terminator: &TerminatorKind) -> fmt::Result {
    match terminator {
        TerminatorKind::Branch(edge) => {
            output.write_str("branch ")?;
            write_edge(output, edge)
        }
        TerminatorKind::Conditional {
            condition,
            when_true,
            when_false,
        } => {
            output.write_str("cond ")?;
            write_entity_id(output, EntityId::Value(*condition))?;
            output.write_str(", ")?;
            write_edge(output, when_true)?;
            output.write_str(", ")?;
            write_edge(output, when_false)
        }
        TerminatorKind::NullableBranch {
            owner,
            when_null,
            when_non_null,
            view,
        } => {
            output.write_str("nullable.branch ")?;
            write_entity_id(output, EntityId::Value(*owner))?;
            output.write_str(", null ")?;
            write_edge(output, when_null)?;
            output.write_str(", non_null ")?;
            write_edge(output, when_non_null)?;
            output.write_str(" view ")?;
            write_entity_id(output, EntityId::Loan(*view))
        }
        TerminatorKind::NullableLoanBranch {
            source,
            when_null,
            when_non_null,
            view,
        } => {
            output.write_str("nullable.loan.branch ")?;
            write_entity_id(output, EntityId::Loan(*source))?;
            output.write_str(", null ")?;
            write_edge(output, when_null)?;
            output.write_str(", non_null ")?;
            write_edge(output, when_non_null)?;
            output.write_str(" view ")?;
            write_entity_id(output, EntityId::Loan(*view))
        }
        TerminatorKind::Return { values } => {
            output.write_str("return")?;
            if !values.is_empty() {
                output.push(' ');
                let entities = values
                    .iter()
                    .copied()
                    .map(EntityId::Value)
                    .collect::<Vec<_>>();
                write_entity_ids(output, &entities)?;
            }
            Ok(())
        }
        TerminatorKind::Abort => output.write_str("abort"),
        TerminatorKind::Unreachable => output.write_str("unreachable"),
        TerminatorKind::RangeReturn { view, source } => {
            write!(output, "range.return {view:?} from {source:?}")
        }
        TerminatorKind::BorrowReturn { loan } => {
            output.write_str("borrow.return ")?;
            write_entity_id(output, EntityId::Loan(*loan))
        }
    }
}

fn write_edge(output: &mut String, edge: &Edge) -> fmt::Result {
    write!(output, "bb{}(", edge.target.index())?;
    write_entity_ids(output, &edge.arguments)?;
    output.push(')');
    Ok(())
}

pub(super) fn write_origin(output: &mut String, origin: &Origin) -> fmt::Result {
    let span = origin.span();
    match origin {
        Origin::Source(_) => write!(
            output,
            "@source({:?}:{}..{})",
            span.source_id(),
            span.start(),
            span.end()
        ),
        Origin::Synthetic { reason, .. } => write!(
            output,
            "@synthetic({reason:?}, {:?}:{}..{})",
            span.source_id(),
            span.start(),
            span.end()
        ),
    }
}

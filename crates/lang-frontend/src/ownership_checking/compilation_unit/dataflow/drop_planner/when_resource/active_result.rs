//! Active Err case identity for the existing non-tail local Result when lane.
//! No permission arises from payload type equality or case spelling.
use super::*;
use crate::type_checking::{UnitAggregateProjectionReceiver, UnitTypeRefId};

pub(super) fn active_err_payload(
    checker: &Checker<'_>,
    control: ExpressionId,
    (consumed, retained): (usize, usize),
    take: ExpressionId,
    (symbol, extracted): (UnitSymbolId, UnitSymbolId),
) -> bool {
    let checked = || {
        let ast = checker.parsed.ast();
        let typed = checker.typed;
        let Expression::When {
            subject: Some(subject),
            entries,
            ..
        } = ast.expressions().get(control).ok()?.payload()
        else {
            return None;
        };
        if entries.len() != 2 || !matches!((consumed, retained), (0, 1) | (1, 0)) {
            return None;
        }
        let subject_node = ast.expressions().get(*subject).ok()?;
        let root_ty = typed.symbol_type(symbol)?;
        if !matches!(subject_node.payload(), Expression::Name)
            || checker.reference_symbol(subject_node.span())? != symbol
            || typed.expression_type(checker.unit_expression(*subject))? != root_ty
        {
            return None;
        }
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = typed.types().get(root_ty)?
        else {
            return None;
        };
        let [_, error] = arguments.as_slice() else {
            return None;
        };
        if *declaration != checker.names.builtin_result_declaration()?
            || typed.symbol_type(extracted)? != *error
            || typed.is_resource_type(*error) != Some(true)
            || typed.copyability(*error) != Copyability::MoveOnly
        {
            return None;
        }
        let nominal = typed.signatures().declaration(*declaration)?.nominal()?;
        let [ok_param, err_param] = nominal.type_parameters() else {
            return None;
        };
        if nominal.enum_cases().len() != 2 {
            return None;
        }
        // Resolve the original selector of each continuing predecessor. Its
        // case symbol selects the declared field and generic parameter, even
        // when Result<R,R> gives both instantiated payloads the same type.
        let selector = |entry: usize, parameter| {
            let [
                WhenCondition::TypeTest {
                    negated: false,
                    type_ref,
                    ..
                },
            ] = entries.get(entry)?.conditions.as_slice()
            else {
                return None;
            };
            let case_ty =
                typed.type_ref_type(UnitTypeRefId::new(checker.source_unit, *type_ref))?;
            let UnitTypeKind::EnumCase { root, case } = typed.types().get(case_ty)? else {
                return None;
            };
            if *root != root_ty {
                return None;
            }
            let mut cases = nominal
                .enum_cases()
                .iter()
                .filter(|row| row.type_symbol() == *case);
            let [payload] = cases.next()?.payloads() else {
                return None;
            };
            if cases.next().is_some()
                || !matches!(typed.types().get(payload.ty()),Some(UnitTypeKind::TypeParameter(actual)) if *actual==parameter)
            {
                return None;
            }
            Some((case_ty, payload.symbol()))
        };
        let (active, field) = selector(consumed, *err_param)?;
        let (other, other_field) = selector(retained, *ok_param)?;
        if active == other || field == other_field {
            return None;
        }
        let operand = checker.unit_expression(take);
        let projection = typed.aggregate_projection(operand)?;
        let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
            return None;
        };
        if receiver.source_unit() != checker.source_unit
            || projection.expression() != operand
            || projection.field() != field
            || projection.ty() != *error
            || typed.expression_type(receiver)? != active
            || typed.expression_type(operand)? != *error
        {
            return None;
        }
        let receiver_node = ast.expressions().get(receiver.expression()).ok()?;
        (matches!(receiver_node.payload(), Expression::Name)
            && checker.reference_symbol(receiver_node.span())? == symbol)
            .then_some(())
    };
    checked().is_some()
}

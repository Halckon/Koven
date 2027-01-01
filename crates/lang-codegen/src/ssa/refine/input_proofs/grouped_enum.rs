//! Transparent grouping of a typed, narrowed, Copyable enum name.
//! This is not an additional case test or a MoveOnly ownership proof.
use super::RefineInputs;
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    parser::Expression,
    type_checking::{
        BuiltinType, Copyability, NominalKind, UnitAggregateProjectionDescriptor,
        UnitAggregateProjectionKind, UnitAggregateProjectionReceiver, UnitExpressionId,
        UnitTypeKind,
    },
};

impl RefineInputs<'_> {
    /// Return the actual authored group-to-name chain and source-qualified
    /// binding. The original projection still points at the outer group.
    pub(in crate::ssa::refine) fn grouped_copy_enum_name(
        &self,
        projection: UnitAggregateProjectionDescriptor,
    ) -> Option<(Vec<ExpressionId>, UnitSymbolId)> {
        let typed = self.typed;
        let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
            return None;
        };
        if receiver.source_unit() != self.source_unit
            || projection.expression().source_unit() != self.source_unit
            || projection.kind() != UnitAggregateProjectionKind::Field
            || typed.types().get(projection.ty()) != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
        {
            return None;
        }
        let case_type = typed.expression_type(receiver)?;
        let UnitTypeKind::EnumCase { root, case } = typed.types().get(case_type)? else {
            return None;
        };
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = typed.types().get(*root)?
        else {
            return None;
        };
        if !arguments.is_empty() || typed.copyability(*root) != Copyability::Copyable {
            return None;
        }
        let nominal = typed.signatures().declaration(*declaration)?.nominal()?;
        if nominal.kind() != NominalKind::EnumClass
            || !nominal.enum_cases().iter().any(|row| {
                row.type_symbol() == *case
                    && row.payloads().iter().any(|field| {
                        field.symbol() == projection.field() && field.ty() == projection.ty()
                    })
            })
        {
            return None;
        }
        let nodes = self.parsed.ast().expressions();
        let member = nodes.get(projection.expression().expression()).ok()?;
        if !matches!(member.payload(), Expression::Member { receiver: original, safe: false, .. }
            if *original == receiver.expression())
        {
            return None;
        }
        let mut expression = receiver.expression();
        let mut chain = Vec::new();
        loop {
            let node = nodes.get(expression).ok()?;
            let id = UnitExpressionId::new(self.source_unit, expression);
            if node.span().source_id() != self.parsed.source_id()
                || typed.expression_type(id) != Some(case_type)
                || typed.expression_falls_through(id) != Some(true)
                || typed.non_null_use(id).is_some()
            {
                return None;
            }
            chain.push(expression);
            match node.payload() {
                Expression::Group { expression: inner } => expression = *inner,
                Expression::Name if chain.len() > 1 => {
                    let span = node.span();
                    let symbol = *self.references.get(&(span.start(), span.end()))?;
                    let narrowed_copy_enum = typed.symbol_type(symbol).is_some_and(|declared| {
                        matches!(
                            typed.types().get(declared),
                            Some(UnitTypeKind::Nullable(inner)) if *inner == *root
                        )
                    });
                    return (symbol.source_unit() == self.source_unit
                        && (typed.symbol_type(symbol) == Some(*root) || narrowed_copy_enum))
                        .then_some((chain, symbol));
                }
                _ => return None,
            }
        }
    }
}

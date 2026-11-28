//! Exact per-lane retirement for a scalar guard with one real tail transfer.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Site {
    pub(super) condition: UnitSymbolId,
    pub(super) control: UnitExpressionId,
    pub(super) jump: UnitExpressionId,
    pub(super) body: UnitStatementId,
    pub(super) transfer: UnitIterationExitKind,
}

#[derive(Default)]
pub(super) struct Cuts {
    valid: Option<bool>,
    binding: [Option<usize>; 2],
    element: [Option<usize>; 2],
}

impl Site {
    fn point(self, lane: usize) -> UnitDropPoint {
        if lane == 0 {
            UnitDropPoint::ControlTransfer(self.jump)
        } else {
            UnitDropPoint::AfterStatement(self.body)
        }
    }
}

impl Cuts {
    pub(super) fn binding(&mut self, site: Site, point: UnitDropPoint, index: usize) {
        let lane = (0..2).find(|lane| site.point(*lane) == point);
        self.valid = Some(
            self.valid != Some(false)
                && lane.is_some_and(|lane| {
                    self.element[lane].is_none() && self.binding[lane].replace(index).is_none()
                }),
        );
    }

    pub(super) fn element(
        &mut self,
        site: Site,
        kind: UnitIterationExitKind,
        point: UnitDropPoint,
        index: usize,
    ) {
        let lane = match kind {
            transfer if transfer == site.transfer => Some(0),
            UnitIterationExitKind::Fallthrough => Some(1),
            _ => None,
        };
        self.valid = Some(
            self.valid == Some(true)
                && lane.is_some_and(|lane| {
                    site.point(lane) == point
                        && self.binding[lane].is_some_and(|end| end < index)
                        && self.element[lane].replace(index).is_none()
                }),
        );
    }

    pub(super) fn complete(&self) -> Option<[[usize; 2]; 2]> {
        if self.valid != Some(true) {
            return None;
        }
        Some([
            [self.binding[0]?, self.element[0]?],
            [self.binding[1]?, self.element[1]?],
        ])
    }
}

pub(super) fn shape(checker: &Checker<'_>, tail: StatementId, body: StatementId) -> Option<Site> {
    let ast = checker.parsed.ast();
    let Statement::Expression { expression } = ast.statements().get(tail).ok()?.payload() else {
        return None;
    };
    let control = checker.unit_expression(*expression);
    let Expression::If {
        condition,
        then_branch,
        else_branch: None,
        ..
    } = ast.expressions().get(*expression).ok()?.payload()
    else {
        return None;
    };
    let checked_condition = checker.unit_expression(*condition);
    let condition = ast.expressions().get(*condition).ok()?;
    if !matches!(condition.payload(), Expression::Name)
        || checker
            .typed
            .expression_type(checked_condition)
            .and_then(|ty| checker.typed.types().get(ty))
            != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
    {
        return None;
    }
    let condition = checker.reference_symbol(condition.span())?;
    let Statement::ControlBody { elements } = ast.statements().get(*then_branch).ok()?.payload()
    else {
        return None;
    };
    let [jump] = elements.as_slice() else {
        return None;
    };
    let Statement::Expression { expression } = ast.statements().get(*jump).ok()?.payload() else {
        return None;
    };
    let jump = checker.unit_expression(*expression);
    let transfer = match ast.expressions().get(*expression).ok()?.payload() {
        Expression::Continue { .. } => UnitIterationExitKind::Continue(jump),
        Expression::Break { .. } => UnitIterationExitKind::Break(jump),
        _ => return None,
    };
    Some(Site {
        condition,
        control,
        jump,
        body: UnitStatementId::new(checker.source_unit, body),
        transfer,
    })
}

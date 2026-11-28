//! Source-bound callable producers held by the Unit candidate, not ABI authority.
use super::{Checker, Site};
use crate::{
    name_resolution::DeclarationId,
    ownership_checking::{
        LoanKind, UnitClosureCaptureDescriptor, UnitClosureDescriptor, UnitLoanFact, UnitLoanTarget,
    },
    parser::{Expression, Item, Statement, VariableKind},
    type_checking::{
        BuiltinType, ParameterMode, UnitCallDescriptor, UnitCallTarget, UnitExpressionId,
        UnitStatementId, UnitTypeId, UnitTypeKind,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct Callable {
    pub(in crate::ownership_checking::compilation_unit) descriptor: UnitClosureDescriptor,
    pub(in crate::ownership_checking::compilation_unit) body: UnitStatementId,
    pub(in crate::ownership_checking::compilation_unit) ty: UnitTypeId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct Dispatch {
    owner: DeclarationId,
    pub(in crate::ownership_checking::compilation_unit) callables: [Callable; 4],
    pub(in crate::ownership_checking::compilation_unit) shared_read: UnitCallDescriptor,
    pub(in crate::ownership_checking::compilation_unit) reader_loan: UnitLoanFact,
    pub(in crate::ownership_checking::compilation_unit) wrapper_calls: [UnitExpressionId; 2],
}

impl Dispatch {
    pub(super) fn collect(checker: &Checker<'_>, site: Site) -> Option<Self> {
        let source = site.function.source_unit();
        let ast = checker.parsed.ast();
        let mut declarations = checker
            .names
            .index()
            .declarations()
            .iter()
            .filter(|row| row.source_unit() == source && row.root() == site.function.item());
        let declaration = declarations.next()?;
        if declarations.next().is_some() {
            return None;
        }
        let owner = declaration.id();
        let signature = checker.typed.signatures().declaration(owner)?.callable()?;
        let [flags, next] = signature.parameters() else {
            return None;
        };
        if [flags, next]
            .iter()
            .any(|p| p.mode() != ParameterMode::Borrow)
            || checker.typed.types().get(signature.return_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
        {
            return None;
        }

        let formations = [
            site.atoms[0],
            site.atoms[1],
            site.capture.lambda(),
            site.outer,
        ];
        // Match four requested IDs in one pass; duplicate declaration is not a
        // license to pick the first row.
        let mut descriptors = [None; 4];
        for &row in checker.closures {
            if let Some(index) = formations.iter().position(|id| *id == row.expression())
                && descriptors[index].replace(row).is_some()
            {
                return None;
            }
        }
        let checked = |index: usize, captures: &[UnitClosureCaptureDescriptor]| {
            let id = formations[index];
            let descriptor = descriptors[index]?;
            let Expression::Lambda {
                body, parameters, ..
            } = ast.expressions().get(id.expression()).ok()?.payload()
            else {
                return None;
            };
            let ty = checker.typed.expression_type(id)?;
            let UnitTypeKind::Function {
                parameters: formals,
                return_type,
                ..
            } = checker.typed.types().get(ty)?
            else {
                return None;
            };
            (id.source_unit() == source
                && checker.visited_lambdas.contains(&id)
                && parameters.is_empty()
                && formals.is_empty()
                && checker.typed.types().get(*return_type)
                    == Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
                && descriptor.move_owned() == (index == 3)
                && checker
                    .captures_of(id.expression())
                    .eq(captures.iter().copied()))
            .then_some(Callable {
                descriptor,
                body: UnitStatementId::new(source, *body),
                ty,
            })
        };
        let callables = [
            checked(0, &[])?,
            checked(1, &[])?,
            checked(2, &[site.capture])?,
            checked(3, &site.outer_fields)?,
        ];
        let elements = |callable: Callable| match ast
            .statements()
            .get(callable.body.statement())
            .ok()?
            .payload()
        {
            Statement::LambdaBody { elements } => Some(elements.as_slice()),
            _ => None,
        };
        if !elements(callables[0])?.is_empty() || !elements(callables[1])?.is_empty() {
            return None;
        }
        let (shared_read, reader_loan) = checked_borrow_reader(
            checker,
            owner,
            callables[2].body,
            site.bindings[2],
            site.capture.ty(),
        )?;

        let [first_call, second_call] = elements(callables[3])? else {
            return None;
        };
        let invoke_field = |statement, field| {
            let Statement::LocalVariable { declaration } =
                ast.statements().get(statement).ok()?.payload()
            else {
                return None;
            };
            let Item::Variable {
                kind: VariableKind::Val,
                initializer,
                ..
            } = ast.items().get(*declaration).ok()?.payload()
            else {
                return None;
            };
            let Expression::Call {
                callee, arguments, ..
            } = ast.expressions().get(*initializer).ok()?.payload()
            else {
                return None;
            };
            let callee = ast.expressions().get(*callee).ok()?;
            let id = checker.unit_expression(*initializer);
            let call = checker.typed.call(id)?;
            (arguments.is_empty()
                && matches!(callee.payload(), Expression::Name)
                && checker.reference_symbol(callee.span())? == field
                && call.target() == UnitCallTarget::FunctionValue
                && normal_call(checker, id, call))
            .then_some(id)
        };
        Some(Self {
            owner,
            callables,
            shared_read,
            reader_loan,
            wrapper_calls: [
                invoke_field(*first_call, site.bindings[0])?,
                invoke_field(*second_call, site.bindings[1])?,
            ],
        })
    }

    pub(in crate::ownership_checking::compilation_unit) fn accepts(
        &self,
        named: DeclarationId,
    ) -> bool {
        self.owner == named
    }
}

pub(in crate::ownership_checking::compilation_unit::dataflow) fn normal_call(
    checker: &Checker<'_>,
    id: UnitExpressionId,
    call: &UnitCallDescriptor,
) -> bool {
    checker.entered_calls.contains(&id)
        && call.expression() == id
        && !call.aborts()
        && call.receiver().is_none()
        && call.borrow_return().is_none()
        && call.instance().type_arguments().is_empty()
        && checker.typed.types().get(call.return_type())
            == Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
}

/// Match the already-entered singleton Borrow call against its real checked loan.
pub(in crate::ownership_checking::compilation_unit::dataflow) fn checked_borrow_reader(
    checker: &Checker<'_>,
    owner: DeclarationId,
    body: UnitStatementId,
    root: crate::name_resolution::UnitSymbolId,
    capture_ty: UnitTypeId,
) -> Option<(UnitCallDescriptor, UnitLoanFact)> {
    let source = checker.source_unit;
    if body.source_unit() != source || root.source_unit() != source {
        return None;
    }
    let ast = checker.parsed.ast();
    let Statement::LambdaBody { elements } = ast.statements().get(body.statement()).ok()?.payload()
    else {
        return None;
    };
    let [read] = elements.as_slice() else {
        return None;
    };
    let Statement::Expression { expression } = ast.statements().get(*read).ok()?.payload() else {
        return None;
    };
    let read = checker.unit_expression(*expression);
    let call = checker.typed.call(read)?;
    let UnitCallTarget::Declaration(reader) = call.target() else {
        return None;
    };
    let reader_signature = checker.typed.signatures().declaration(reader)?.callable()?;
    let [formal] = reader_signature.parameters() else {
        return None;
    };
    let [contract] = checker.contracts_by_call.get(&read)?.as_slice() else {
        return None;
    };
    let argument = ast
        .expressions()
        .get(contract.argument().expression())
        .ok()?;
    if reader == owner
        || !normal_call(checker, read, call)
        || formal.mode() != ParameterMode::Borrow
        || contract.argument().source_unit() != source
        || checker.reference_symbol(argument.span())? != root
    {
        return None;
    }

    let [formal_argument] = call.arguments() else {
        return None;
    };
    let Expression::Call { arguments, .. } =
        ast.expressions().get(read.expression()).ok()?.payload()
    else {
        return None;
    };
    let [argument_expr] = arguments.as_slice() else {
        return None;
    };
    if formal_argument.mode() != ParameterMode::Borrow
        || formal_argument.argument_index() != 0
        || formal_argument.parameter_index() != 0
        || formal_argument.parameter_type() != capture_ty
        || formal_argument.crosses_thread()
        || contract.parameter_index() != 0
        || checker.unit_expression(argument_expr.value) != contract.argument()
    {
        return None;
    }
    // The actual checker acquisition, not a loan reconstructed from the
    // syntax or a guessed cleanup point.
    let mut acquisitions = checker.loans.iter().filter(|loan| loan.call() == read);
    let reader_loan = acquisitions.next()?;
    if acquisitions.next().is_some()
        || reader_loan.argument() != contract.argument()
        || reader_loan.kind() != LoanKind::Shared
        || reader_loan.begin_span() != contract.loan_begin_span()
        || reader_loan.end_span() != contract.call_span()
        || reader_loan.parameter_span() != contract.parameter_span()
        || !matches!(reader_loan.target(), UnitLoanTarget::Place(place)
            if place.is_root() && place.root() == root)
    {
        return None;
    }

    Some((call.clone(), reader_loan.clone()))
}

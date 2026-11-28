//! Bounded recognizer for the proof-shaped exact lexical loop; no names are compared by text.
use super::super::Checker;
use super::*;
use crate::{
    ast::{ExpressionId, StatementId},
    name_resolution::DeclarationId,
    parser::{AssignmentOperator, Expression, FunctionForm, Item, Statement, VariableKind},
    type_checking::{
        BuiltinType, IntrinsicTypeConstructor, IterationProvider, ParameterMode,
        SequentialContainerKind, UnitCallTarget, UnitSequentialIterationBinding, UnitTypeKind,
    },
};

#[derive(Clone, Copy, Debug)]
pub(in super::super::super) enum ShapeRejection {
    QualifiedDeclaration,
    FunctionScope,
    LocalBindings,
    LoopBody,
    Assignment,
    ConditionalArms,
    FormalSignature,
    Provider,
    AssignmentFact,
    ThinInitializer,
    XCaptureCall,
    YCaptureCall,
    TerminalCall,
    FinalQualification,
}

#[derive(Clone, Copy)]
pub(super) enum Completion {
    Fallthrough,
    Break(ExpressionId),
    Continue(ExpressionId),
}

impl Completion {
    fn matches(self, id: ExpressionId, expression: &Expression) -> bool {
        match (self, expression) {
            (Self::Break(expected), Expression::Break { .. }) => expected == id,
            (Self::Continue(expected), Expression::Continue { .. }) => expected == id,
            _ => false,
        }
    }
}

pub(super) fn recognize(
    checker: &Checker<'_>,
    declaration: DeclarationId,
    item: UnitItemId,
    completion: Completion,
) -> Result<(Site, StatementId), ShapeRejection> {
    use ShapeRejection::*;
    let mut phase = QualifiedDeclaration;
    let accepted = (|| {
        if item.source_unit() != checker.source_unit {
            return None;
        }
        let ast = checker.parsed.ast();
        let stmt = |id| ast.statements().get(id).ok();
        let expr = |id| ast.expressions().get(id).ok();
        let q = |id| checker.unit_expression(id);
        let s = |id| UnitStatementId::new(checker.source_unit, id);
        let symbol = |id| {
            let node = expr(id)?;
            if matches!(node.payload(), Expression::Name) {
                checker.reference_symbol(node.span())
            } else {
                None
            }
        };
        let local = |id, expected| {
            let Statement::LocalVariable { declaration } = stmt(id)?.payload() else {
                return None;
            };
            let Item::Variable {
                kind,
                name,
                initializer,
                ..
            } = ast.items().get(*declaration).ok()?.payload()
            else {
                return None;
            };
            if *kind != expected {
                return None;
            }
            Some((*checker.marker_symbol(*name)?, *initializer))
        };
        let decl = checker
            .names
            .index()
            .declarations()
            .get(declaration.index())?;
        if decl.id() != declaration
            || decl.source_unit() != item.source_unit()
            || decl.root() != item.item()
        {
            return None;
        }
        phase = FunctionScope;
        let node = ast.items().get(decl.root()).ok()?;
        let Item::Function {
            form: FunctionForm::ImplicitUnitBlock(scope),
            ..
        } = node.payload()
        else {
            return None;
        };
        let Statement::Block { elements } = stmt(*scope)?.payload() else {
            return None;
        };
        let [initial, provider, terminal_stmt] = elements.as_slice() else {
            return None;
        };
        phase = LocalBindings;
        let (holder, initial) = local(*initial, VariableKind::Var)?;
        let (_, terminal) = local(*terminal_stmt, VariableKind::Val)?;
        phase = LoopBody;
        let Statement::For {
            source,
            body: loop_body,
            ..
        } = stmt(*provider)?.payload()
        else {
            return None;
        };
        let Statement::Block { elements } = stmt(*loop_body)?.payload() else {
            return None;
        };
        let replace = match elements.as_slice() {
            [replace] if matches!(completion, Completion::Fallthrough) => replace,
            [replace, end]
                if matches!(
                    stmt(*end)?.payload(),
                    Statement::Expression { expression }
                        if completion.matches(*expression, expr(*expression)?.payload())
                ) =>
            {
                replace
            }
            _ => return None,
        };
        let Statement::Expression {
            expression: assignment,
        } = stmt(*replace)?.payload()
        else {
            return None;
        };
        phase = Assignment;
        let assignment_node = expr(*assignment)?;
        let Expression::Assignment {
            target,
            operator: AssignmentOperator::Assign,
            value: rhs,
            ..
        } = assignment_node.payload()
        else {
            return None;
        };
        if symbol(*target)? != holder {
            return None;
        }
        phase = ConditionalArms;
        let Expression::If {
            condition,
            then_branch,
            else_branch: Some(other),
            ..
        } = expr(*rhs)?.payload()
        else {
            return None;
        };
        let lambda = |branch| {
            let branch = stmt(branch)?;
            let mut leaf = match branch.payload() {
                Statement::Expression { expression } => *expression,
                Statement::ControlBody { elements } => {
                    let [single] = elements.as_slice() else {
                        return None;
                    };
                    let Statement::Expression { expression } = stmt(*single)?.payload() else {
                        return None;
                    };
                    *expression
                }
                _ => return None,
            };
            while let Expression::Group { expression } = expr(leaf)?.payload() {
                leaf = *expression;
            }
            matches!(expr(leaf)?.payload(), Expression::Lambda { .. }).then_some(leaf)
        };
        let (x_leaf, y_leaf) = (lambda(*then_branch)?, lambda(*other)?);
        phase = FormalSignature;
        let signatures = checker.typed.signatures();
        let signature = signatures.declaration(declaration)?.callable()?;
        let [x, y, flags] = signature.parameters() else {
            return None;
        };
        let roots = [x.symbol()?, y.symbol()?];
        let provider_source = flags.symbol()?;
        let int_list = |ty, builtin| {
            matches!(checker.typed.types().get(ty),
        Some(UnitTypeKind::Intrinsic { constructor: IntrinsicTypeConstructor::List, arguments })
        if matches!(arguments.as_slice(), [element]
            if checker.typed.types().get(*element) == Some(&UnitTypeKind::Builtin(builtin))))
        };
        if signature.receiver().is_some()
            || signature.borrow_return().is_some()
            || x.mode() != ParameterMode::Value
            || y.mode() != ParameterMode::Value
            || flags.mode() != ParameterMode::Borrow
            || x.ty() != y.ty()
            || !int_list(x.ty(), BuiltinType::Int)
            || !int_list(flags.ty(), BuiltinType::Boolean)
            || symbol(*source)? != provider_source
            || !checker.is_move_only_variable(holder)
            || checker.captures_of(initial).next().is_some()
        {
            return None;
        }
        phase = Provider;
        let sequential = checker.typed.sequential_iteration(s(*provider))?;
        let UnitSequentialIterationBinding::Name(element) = sequential.binding() else {
            return None;
        };
        if sequential.provider() != IterationProvider::Sequential(SequentialContainerKind::List)
            || sequential.delivery() != ParameterMode::Borrow
            || sequential.source() != q(*source)
            || sequential.source_type() != flags.ty()
            || symbol(*condition)? != *element
        {
            return None;
        }
        phase = AssignmentFact;
        let replace = checker.indexed_break_assignment(q(*assignment))?;
        if replace.operator() != AssignmentOperator::Assign
            || replace.target() != q(*target)
            || replace.value() != q(*rhs)
            || !replace.falls_through()
        {
            return None;
        }

        // Only the terminal call may use the holder. Both capture bodies are one
        // direct, typed nonescaping Borrow call on their own formal, with no moves.
        phase = ThinInitializer;
        let zero_arg_unit = |expr| {
            matches!(checker.typed.expression_type(q(expr))
        .and_then(|t| checker.typed.types().get(t)),
        Some(UnitTypeKind::Function { parameters, return_type, .. })
        if parameters.is_empty() && checker.typed.types().get(*return_type)
            == Some(&UnitTypeKind::Builtin(BuiltinType::Unit)))
        };
        let Expression::Lambda {
            parameters,
            move_span: None,
            body: initial_body,
            ..
        } = expr(initial)?.payload()
        else {
            return None;
        };
        if !parameters.is_empty()
            || !zero_arg_unit(initial)
            || !matches!(stmt(*initial_body)?.payload(), Statement::LambdaBody { elements } if elements.is_empty())
        {
            return None;
        }
        let capture = |leaf: ExpressionId, index: usize| {
            let Expression::Lambda {
                parameters,
                move_span: None,
                body,
                ..
            } = expr(leaf)?.payload()
            else {
                return None;
            };
            if !parameters.is_empty() || !zero_arg_unit(leaf) {
                return None;
            }
            let Statement::LambdaBody { elements } = stmt(*body)?.payload() else {
                return None;
            };
            let [one] = elements.as_slice() else {
                return None;
            };
            let Statement::Expression { expression } = stmt(*one)?.payload() else {
                return None;
            };
            let Expression::Call {
                arguments,
                type_arguments,
                ..
            } = expr(*expression)?.payload()
            else {
                return None;
            };
            let [argument] = arguments.as_slice() else {
                return None;
            };
            let call = checker.typed.call(q(*expression))?;
            let UnitCallTarget::Declaration(target) = call.target() else {
                return None;
            };
            let [delivery] = call.arguments() else {
                return None;
            };
            let mut captures = checker.captures_of(leaf);
            let capture = captures.next()?;
            if captures.next().is_some()
                || !type_arguments.is_empty()
                || argument.mode_marker.is_some()
                || symbol(argument.value)? != roots[index]
                || capture.reference_span() != expr(argument.value)?.span()
                || capture.ty() != x.ty()
                || call.aborts()
                || call.receiver().is_some()
                || call.borrow_return().is_some()
                || checker.typed.types().get(call.return_type())
                    != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
                || delivery.mode() != ParameterMode::Borrow
                || delivery.parameter_type() != capture.ty()
                || delivery.argument_index() != 0
                || delivery.parameter_index() != 0
            {
                return None;
            }
            Some((capture, target))
        };
        phase = XCaptureCall;
        let (left, left_target) = capture(x_leaf, 0)?;
        phase = YCaptureCall;
        let (right, right_target) = capture(y_leaf, 1)?;
        phase = TerminalCall;
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = expr(terminal)?.payload()
        else {
            return None;
        };
        let term = checker.typed.call(q(terminal))?;
        let read_decl = checker
            .names
            .index()
            .declarations()
            .get(left_target.index())?;
        if read_decl.id() != left_target || read_decl.source_unit() != checker.source_unit {
            return None;
        }
        if left_target != right_target
            || left_target == declaration
            || !arguments.is_empty()
            || !type_arguments.is_empty()
            || symbol(*callee)? != holder
            || term.target() != UnitCallTarget::FunctionValue
            || term.aborts()
            || term.receiver().is_some()
            || term.borrow_return().is_some()
            || checker.typed.types().get(term.return_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
        {
            return None;
        }
        phase = FinalQualification;
        let found = Site {
            function: item,
            scope: s(*scope),
            provider: s(*provider),
            body: s(*loop_body),
            source_file: node.span().source_id(),
            provider_source,
            element: *element,
            holder,
            initial: q(initial),
            assignment: q(*assignment),
            rhs: q(*rhs),
            terminal: q(terminal),
            tail: s(*terminal_stmt),
            prior_origin: checker.symbol_span(holder).ok()?,
            assignment_origin: assignment_node.span(),
            root_origins: [
                checker.symbol_span(roots[0]).ok()?,
                checker.symbol_span(roots[1]).ok()?,
            ],
            roots,
            captures: [left, right],
        };
        found.qualified().then_some((found, *terminal_stmt))
    })();
    accepted.ok_or(phase)
}

//! SPEC-1451：同型、同签名的一元消费函数交错出现时，调用点与被调声明都必须吻合。
use super::*;
use lang_frontend::ownership_checking::UnitCallArgumentOwnershipKind;

const SUCCESS: &str = "class Handle(val id: Int) { deinit() {} }
fun acceptA(own h: Handle): Unit {}
fun acceptB(own h: Handle): Unit {}
fun transfer(): Unit {
    var x = Handle(1)
    var y = Handle(2)
    val kept = Handle(3)
    acceptA(x)
    acceptB(y)
    x = Handle(4)
    y = Handle(5)
    acceptA(y)
    acceptB(x)
}
";

const CALLS: [(&str, &str); 4] = [
    ("acceptA", "x"),
    ("acceptB", "y"),
    ("acceptA", "y"),
    ("acceptB", "x"),
];

// 以原样本登记位置，解析候选源码时只借用同轮声明和 SourceId。
// 不从待验证的调用描述符推导所期望的目标。
fn sites<'a>(
    unit: &'a call_graph::Unit<'_>,
    original: &str,
) -> Result<Vec<ExpectedCall<'a>>, String> {
    let user = unit.snapshot.parsed_files()[0].source_id();
    let body = unit.function("transfer")?;
    CALLS
        .into_iter()
        .map(|(name, arg)| {
            let call = format!("{name}({arg})");
            let start = original.find(&call).ok_or("missing fixture call")?;
            let span = unit
                .snapshot
                .sources()
                .span(user, start, start + call.len())
                .map_err(host::message)?;
            let at = original
                .find(&format!("var {arg} ="))
                .ok_or("missing root declaration")?
                + 4;
            let variable = unit
                .snapshot
                .sources()
                .span(user, at, at + arg.len())
                .map_err(host::message)?;
            Ok(ExpectedCall {
                site: span,
                declaration: host::function(unit.snapshot.names(), name)?,
                root: body.facts().symbol_at(variable, SymbolKind::Variable)?,
            })
        })
        .collect()
}

fn verify(unit: &call_graph::Unit<'_>, original: &str) -> Result<Vec<Expected>, String> {
    let mut rows = references(unit, &["acceptA", "acceptB"])?;
    let body = unit.function("transfer")?;
    let targets = sites(unit, original)?;
    let trial = check_with_targets(unit, &body, &projected(unit, &body)?, Some(&targets))?;
    let owned = unit.observe()?;
    assert_eq!(owned.call_argument_contracts().len(), targets.len());
    let contracts = owned.call_argument_contracts();
    let f = body.facts();
    let matches = |expected: ExpectedCall<'_>,
                   call: UnitExpressionId,
                   argument,
                   span|
     -> Result<bool, String> {
        let selected = f.typed.call(call).ok_or("missing call")?;
        let node = f.expression(call.expression())?;
        let Expression::Call { arguments, .. } = node.payload() else {
            return Err("missing call syntax".into());
        };
        let [arg] = arguments.as_slice() else {
            return Err("expected one operand".into());
        };
        Ok(
            selected.target() == UnitCallTarget::Declaration(expected.declaration.id())
                && call.source_unit() == f.unit
                && node.span() == expected.site
                && f.id(arg.value) == argument
                && f.expression(arg.value)?.span() == span
                && f.named_symbol(arg.value)? == expected.root,
        )
    };
    for (contract, expected) in contracts.iter().zip(&targets) {
        let decl = expected.declaration;
        let formal = &unit.function(decl.name())?.signature().parameters()[0];
        assert_eq!(contract.call_span(), expected.site);
        assert_eq!(contract.parameter_span(), Some(formal.span()));
        assert_eq!(contract.parameter_index(), 0);
        assert_eq!(contract.parameter_type(), formal.ty());
        assert_eq!(contract.kind(), UnitCallArgumentOwnershipKind::Value);
        assert!(matches(
            *expected,
            contract.call(),
            contract.argument(),
            contract.argument_span()
        )?);
    }
    // 保留第三个调用的显示区间与形参，不能用第一个同声明调用的实参或调用 ID 冒充。
    let (first, third) = (contracts[0], contracts[2]);
    assert!(!matches(
        targets[2],
        third.call(),
        first.argument(),
        first.argument_span()
    )?);
    assert!(!matches(
        targets[2],
        first.call(),
        third.argument(),
        third.argument_span()
    )?);
    rows.push(trial);
    let evidence = compare_product(unit, &rows, owned)?;
    if original == SUCCESS {
        assert_eq!(evidence, [Checked(1, 0), Checked(1, 0), Checked(1, 0)]);
    } else {
        assert_eq!(evidence, [MissingUnitDrops, MissingUnitDrops, Rejected(2)]);
    }
    Ok(rows)
}

#[test]
fn interleaved_calls_move_each_instance_to_its_selected_formal() -> Result<(), String> {
    with_source(SUCCESS, |unit| {
        let mut rows = verify(unit, SUCCESS)?;
        let [x, y, new_y, new_x] = rows[2].moves.as_slice() else {
            return Err("expected four moves".into());
        };
        assert_ne!(x.2, y.2);
        assert_eq!((x.2, y.2), (new_x.2, new_y.2));
        assert_ne!(x.4, y.4);
        assert_eq!((x.4, y.4), (new_y.4, new_x.4));
        rows[2].moves[0].4 = y.4;
        assert!(
            compare_unit(unit, &rows).is_err(),
            "wrong formal with same type"
        );
        Ok(())
    })
}

#[test]
fn rejected_calls_point_to_the_prior_move_and_the_current_formal() -> Result<(), String> {
    let source = SUCCESS.replace("    x = Handle(4)\n    y = Handle(5)\n", "");
    with_source(&source, |unit| {
        let mut rows = verify(unit, &source)?;
        let [x, y] = rows[2].moves.as_slice() else {
            return Err("expected two successful moves".into());
        };
        let [a, b] = rows[2].errors.as_slice() else {
            return Err("expected two rejections".into());
        };
        assert_ne!(x.4, y.4);
        assert_eq!((a.2, a.3), (bytes(y.3), bytes(x.4)));
        assert_eq!((b.2, b.3), (bytes(x.3), bytes(y.4)));
        let original = *a;
        rows[2].errors[0].3 = b.3;
        assert!(
            compare_unit(unit, &rows).is_err(),
            "first move's formal substituted for current formal"
        );
        rows[2].errors[0] = original;
        let (_, _, prior, formal) = &mut rows[2].errors[0];
        std::mem::swap(prior, formal);
        assert!(
            compare_unit(unit, &rows).is_err(),
            "swapped prior move and selected formal"
        );
        Ok(())
    })
}

#[test]
fn the_same_signature_or_a_second_call_cannot_replace_a_site() -> Result<(), String> {
    let edited = SUCCESS.replace("acceptA(x)", "acceptB(x)");
    with_source(&edited, |unit| {
        let body = unit.function("transfer")?;
        let projection = projected(unit, &body)?;
        assert!(linear_diagnostics(&projection.input).unwrap().is_empty());
        let targets = sites(unit, SUCCESS)?;
        assert_eq!(
            check_with_targets(unit, &body, &projection, Some(&targets))
                .err()
                .as_deref(),
            Some("different call, formal or owner")
        );
        Ok(())
    })?;
    let exchanged = SUCCESS
        .replace("acceptA(x)", "acceptA(y)")
        .replace("acceptB(y)", "acceptB(x)");
    with_source(&exchanged, |unit| {
        let body = unit.function("transfer")?;
        let projection = projected(unit, &body)?;
        assert!(linear_diagnostics(&projection.input).unwrap().is_empty());
        let targets = sites(unit, SUCCESS)?;
        assert!(
            check_with_targets(unit, &body, &projection, Some(&targets)).is_err(),
            "wrong root at a matching call site"
        );
        Ok(())
    })?;
    with_source(SUCCESS, |unit| {
        let body = unit.function("transfer")?;
        let mut projection = projected(unit, &body)?;
        let mut targets = sites(unit, SUCCESS)?;
        let check =
            |p: &Projected, targets: &[_]| check_with_targets(unit, &body, p, Some(targets));
        check(&projection, &targets)?;
        assert!(check(&projection, &targets[..3]).is_err());
        targets.push(targets[0]);
        assert!(check(&projection, &targets).is_err());
        targets.pop();
        targets.swap(0, 2);
        assert_eq!(
            check(&projection, &targets).err().as_deref(),
            Some("different call site")
        );
        targets.swap(0, 2);
        projection.input.callees[0][0].mode = Mode::Shared;
        assert!(check(&projection, &targets).is_err());
        Ok(())
    })
}

//! 形参返回来源与一层具名包装的 Shared 返回来源。宿主给出已解析的形参、稳定字段和所有正常返回。
//! 类型及字段按本份输入的表项编号；形参身份是其所在函数的借用形参下标。
pub mod caller;

use crate::Failure;
use crate::input::{self, DuplicateFields, Mode, Span, TypeClass};

/// 函数的一个形参。
#[derive(Clone, Copy, Debug)]
pub struct Formal {
    /// 形参类型，下标指向 `Input::types`。
    pub ty: usize,
    /// 形参传递模式。
    pub mode: Mode,
    /// 形参名的声明区间，用于 from 来源不匹配的关联诊断。
    pub span: Span,
}

/// 返回借用的函数签名，固定两个形参。
#[derive(Clone, Copy, Debug)]
pub struct Signature {
    /// 两个形参，按声明顺序排列。
    pub parameters: [Formal; 2],
    /// `from` 声明所指的来源形参，下标指向 `parameters`。
    pub from: usize,
    /// 返回值类型，下标指向 `Input::types`。
    pub result: usize,
}

/// 一级字段声明。
#[derive(Clone, Copy, Debug)]
pub struct Field {
    /// 所属的实例化类型，下标指向 `Input::types`。
    pub owner: usize,
    /// 字段类型，下标指向 `Input::types`。
    pub ty: usize,
    /// 字段声明在 leaf 所在源码文件中的区间。
    pub span: Span,
    /// 字段是否稳定，只有稳定字段的借用才能作为返回来源。
    pub stable: bool,
}

/// leaf 返回其某个形参的一级字段。
#[derive(Clone, Copy, Debug)]
pub struct FieldReturn {
    /// 被返回字段所属的 leaf 形参，下标指向 `Signature::parameters`。
    pub root: usize,
    /// 被返回的字段，下标指向 `Input::fields`。
    pub field: usize,
    /// leaf 返回的整个字段表达式。
    pub span: Span,
}

/// wrapper 在一个正常出口返回同一个已解析 leaf 的调用结果。
#[derive(Clone, Copy, Debug)]
pub struct Forward {
    /// 按 leaf 形参顺序列出对应的 wrapper 形参下标。
    pub arguments: [usize; 2],
    /// 该出口返回表达式在 wrapper 源码文件中的区间。
    pub span: Span,
}

/// 两个源码文件的字节长度。宿主须将所有字段声明取自 leaf 所在文件。
#[derive(Clone, Copy, Debug)]
pub struct UnitLengths {
    /// leaf 所在源码文件的字节长度。
    pub leaf: usize,
    /// wrapper 所在源码文件的字节长度。
    pub wrapper: usize,
}

/// 返回来源不匹配时出错的函数。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OriginUnit {
    /// 被包装的 leaf 函数。
    Leaf,
    /// 包装 leaf 的 wrapper 函数。
    Wrapper,
}

/// 双文件返回来源检查的失败。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnitFailure {
    /// 输入自身不一致，属宿主投影缺陷。
    Invalid(&'static str),
    /// 输入合法，但内核尚不支持其表达的情形。
    Unsupported(&'static str),
    /// L0162：实际来源形参的下标、返回表达式和声明的来源形参名均属于 unit。
    Mismatch {
        /// 出错的函数。
        unit: OriginUnit,
        /// 实际来源形参的下标。
        local: usize,
        /// 返回表达式的区间。
        span: Span,
        /// 声明的来源形参名的区间。
        declared: Span,
    },
}

/// leaf 与 wrapper 返回来源检查的输入；`S` 为源码长度的表示，单文件用 `usize`，双文件用 [`UnitLengths`]。
#[derive(Debug)]
pub struct Input<S = usize> {
    /// 源码长度，所有区间须落在其内。
    pub source_len: S,
    /// 类型表，类型下标均指向这里。
    pub types: Vec<TypeClass>,
    /// 字段声明表，`FieldReturn::field` 指向这里。
    pub fields: Vec<Field>,
    /// 被包装的 leaf 的签名。
    pub leaf: Signature,
    /// leaf 实际返回的字段。
    pub returned: FieldReturn,
    /// 包装 leaf 的 wrapper 的签名。
    pub wrapper: Signature,
    /// wrapper 的全部正常返回出口，一个或两个。
    pub exits: Vec<Forward>,
}

/// 借用已核对的包装签名，并保留 leaf 返回字段的身份。
#[derive(Debug)]
pub struct Proof<'a, S = usize> {
    input: &'a Input<S>,
}

impl<S> Proof<'_, S> {
    /// wrapper 声明的来源形参，下标指向其签名的 `parameters`。
    pub fn source_parameter(&self) -> usize {
        self.input.wrapper.from
    }

    /// 已核对的 wrapper 签名。
    pub fn signature(&self) -> &Signature {
        &self.input.wrapper
    }

    /// leaf 返回字段在 `Input::fields` 中的下标。
    pub fn field(&self) -> usize {
        self.input.returned.field
    }

    /// 字段下标只在所属输入表内有效，直接返回这份证明所核对的声明。
    pub fn field_declaration(&self) -> &Field {
        &self.input.fields[self.field()]
    }
}

impl<S> Input<S> {
    /// 先核对全部已解析身份；任一出口输入损坏就不能对函数给出语义判定。
    fn validate(&self, lengths: UnitLengths) -> Result<&Field, UnitFailure> {
        let type_exists = |ty: usize| ty < self.types.len();
        let valid_span = |span: Span, len: usize| span.start < span.end && span.end <= len;
        for (signature, len) in [(&self.leaf, lengths.leaf), (&self.wrapper, lengths.wrapper)] {
            if signature.from >= signature.parameters.len()
                || !type_exists(signature.result)
                || signature
                    .parameters
                    .iter()
                    .any(|p| !type_exists(p.ty) || !valid_span(p.span, len))
            {
                return Err(UnitFailure::Invalid("invalid borrow-return signature"));
            }
        }
        input::validate_field_table(
            lengths.leaf,
            self.types.len(),
            DuplicateFields::AllowIdentical,
            self.fields.iter().map(|f| {
                (
                    input::Field {
                        owner: f.owner,
                        ty: f.ty,
                        span: f.span,
                    },
                    Some(f.stable),
                )
            }),
        )
        .map_err(UnitFailure::Invalid)?;
        let field = self
            .fields
            .get(self.returned.field)
            .ok_or(UnitFailure::Invalid("unknown returned field"))?;
        let root = self
            .leaf
            .parameters
            .get(self.returned.root)
            .ok_or(UnitFailure::Invalid("unknown leaf return root"))?;
        if !valid_span(self.returned.span, lengths.leaf)
            || field.owner != root.ty
            || field.ty != self.leaf.result
            || self.leaf.result != self.wrapper.result
        {
            return Err(UnitFailure::Invalid(
                "return projection or result type mismatch",
            ));
        }
        for exit in &self.exits {
            if !valid_span(exit.span, lengths.wrapper) {
                return Err(UnitFailure::Invalid("invalid wrapper return span"));
            }
            for (actual, formal) in exit.arguments.iter().zip(self.leaf.parameters) {
                let parameter = self
                    .wrapper
                    .parameters
                    .get(*actual)
                    .ok_or(UnitFailure::Invalid("unknown wrapper argument"))?;
                if parameter.ty != formal.ty {
                    return Err(UnitFailure::Invalid(
                        "argument differs from instantiated formal type",
                    ));
                }
            }
        }
        Ok(field)
    }
}

/// 核对一个正常返回的实际根与 `from` 声明的形参。宿主须在同一函数的同一槽表中解析两者，
/// 实际根可为形参或独立持有值的局部，不可用借用别名的槽替代其来源。区间分别为形参声明名
/// 与完整返回表达式。此项不证明字段、调用或流本身合法。
pub fn check_parameter(
    (source, declared): (input::LocalId, Span),
    (actual, span): (input::LocalId, Span),
) -> Result<(), Failure> {
    if source == actual {
        Ok(())
    } else {
        Err(reject(actual, span, declared))
    }
}

fn reject(local: usize, span: Span, declared: Span) -> Failure {
    Failure::Reject {
        code: "L0162",
        local,
        span,
        conflict: Some(declared),
    }
}

fn check_unit_parameter(
    unit: OriginUnit,
    signature: &Signature,
    actual: usize,
    span: Span,
) -> Result<(), UnitFailure> {
    let declared = signature.parameters[signature.from].span;
    check_parameter((signature.from, declared), (actual, span)).map_err(|_| UnitFailure::Mismatch {
        unit,
        local: actual,
        span,
        declared,
    })
}

fn prove<S>(input: &Input<S>, lengths: UnitLengths) -> Result<Proof<'_, S>, UnitFailure> {
    let field = input.validate(lengths)?;
    if !(1..=2).contains(&input.exits.len()) || !field.stable {
        return Err(UnitFailure::Unsupported(
            "requires a stable field and one or two normal exits",
        ));
    }
    let resolved = |ty: usize| !matches!(input.types[ty], TypeClass::Unknown | TypeClass::Error);
    for signature in [&input.leaf, &input.wrapper] {
        if !resolved(signature.result)
            || signature
                .parameters
                .iter()
                .any(|p| p.mode != Mode::Shared || !resolved(p.ty))
        {
            return Err(UnitFailure::Unsupported(
                "requires resolved Shared formals and result",
            ));
        }
    }
    let root = input.returned.root;
    check_unit_parameter(OriginUnit::Leaf, &input.leaf, root, input.returned.span)?;
    // 同一份输入的出口可按 CFG 任意顺序排列；诊断取源码中最早的不匹配。
    if let Some((_, error)) = input
        .exits
        .iter()
        .filter_map(|exit| {
            let actual = exit.arguments[root];
            check_unit_parameter(OriginUnit::Wrapper, &input.wrapper, actual, exit.span)
                .err()
                .map(|error| ((exit.span, actual), error))
        })
        .min_by_key(|(key, _)| *key)
    {
        return Err(error);
    }
    Ok(Proof { input })
}

/// 以各自文件的字节区间核对 leaf 和 wrapper 的返回来源。
pub fn check_units(input: &Input<UnitLengths>) -> Result<(), UnitFailure> {
    prove_units(input).map(|_| ())
}

/// 返回借用双文件输入的证明；字段声明取自 leaf，包装签名取自 wrapper。
pub fn prove_units(input: &Input<UnitLengths>) -> Result<Proof<'_, UnitLengths>, UnitFailure> {
    prove(input, input.source_len)
}

/// 只有同源的实际 leaf 返回与每个正常转发出口都符合各自的 from 声明才交付证明。
pub fn check(input: &Input) -> Result<Proof<'_>, Failure> {
    let lengths = UnitLengths {
        leaf: input.source_len,
        wrapper: input.source_len,
    };
    prove(input, lengths).map_err(|error| match error {
        UnitFailure::Invalid(reason) => Failure::Invalid(reason),
        UnitFailure::Unsupported(reason) => Failure::Unsupported(reason),
        UnitFailure::Mismatch {
            local,
            span,
            declared,
            ..
        } => reject(local, span, declared),
    })
}

#[cfg(kani)]
#[path = "return_origin_kani.rs"]
mod kani_proofs;

#[cfg(test)]
mod tests {
    use super::*;

    fn span(start: usize) -> Span {
        Span {
            start,
            end: start + 1,
        }
    }

    fn signature(from: usize, start: usize) -> Signature {
        Signature {
            parameters: [0, 1].map(|i| Formal {
                ty: 0,
                mode: Mode::Shared,
                span: span(start + i),
            }),
            from,
            result: 2,
        }
    }

    fn input() -> Input {
        Input {
            source_len: 100,
            types: vec![TypeClass::PureMoveOnly; 3],
            fields: vec![Field {
                owner: 0,
                ty: 2,
                stable: true,
                span: span(2),
            }],
            leaf: signature(1, 10),
            returned: FieldReturn {
                root: 1,
                field: 0,
                span: span(20),
            },
            wrapper: signature(0, 30),
            exits: vec![
                Forward {
                    arguments: [1, 0],
                    span: span(50),
                },
                Forward {
                    arguments: [0, 0],
                    span: span(80),
                },
            ],
        }
    }

    #[test]
    fn origin_tracks_the_actual_field_and_argument_position_on_every_return() {
        let mut cfg = input();
        cfg.fields.push(cfg.fields[0]);
        cfg.returned.field = 1;
        let proof = check(&cfg).unwrap();
        assert_eq!((proof.source_parameter(), proof.field()), (0, 1));
        assert!(std::ptr::eq(proof.field_declaration(), &cfg.fields[1]));

        // 从另一个形参借用合法时，所选实参位置也随之变化。
        cfg.leaf.from = 0;
        cfg.returned.root = 0;
        assert_eq!(
            check(&cfg).unwrap_err(),
            Failure::Reject {
                code: "L0162",
                local: 1,
                span: span(50),
                conflict: Some(span(30)),
            }
        );
        cfg.exits[0].arguments.swap(0, 1);
        assert_eq!(check(&cfg).unwrap().source_parameter(), 0);
    }

    #[test]
    fn diagnostic_is_source_ordered_for_bad_exits_and_checks_leaf_first() {
        let mut cfg = input();
        for exit in &mut cfg.exits {
            exit.arguments = [0, 1];
        }
        cfg.exits.reverse();
        assert_eq!(
            check(&cfg).unwrap_err(),
            Failure::Reject {
                code: "L0162",
                local: 1,
                span: span(50),
                conflict: Some(span(30)),
            }
        );

        cfg.returned.root = 0;
        assert_eq!(
            check(&cfg).unwrap_err(),
            Failure::Reject {
                code: "L0162",
                local: 0,
                span: span(20),
                conflict: Some(span(11)),
            }
        );
    }

    #[test]
    fn a_second_entry_cannot_make_an_unstable_return_provable() {
        let mut cfg = input();
        cfg.fields[0].stable = false;
        cfg.fields.push(Field {
            stable: true,
            ..cfg.fields[0]
        });
        // 两行描述同一声明。选择任一行都不能把矛盾输入解释为有效证明或范围外。
        for field in [1, 0] {
            cfg.returned.field = field;
            let result = check(&cfg);
            assert!(matches!(result, Err(Failure::Invalid(_))), "{result:?}");
        }
    }

    #[test]
    fn all_declaration_identities_and_return_operands_must_be_well_typed() {
        let invalid: &[fn(&mut Input)] = &[
            |i| i.returned.field = 1,
            |i| i.returned.root = 2,
            |i| i.leaf.from = 2,
            |i| i.wrapper.from = 2,
            // 即使冲突的两行都没有被选中，整张字段表仍然无效。
            |i| {
                i.fields.extend([1, 2].map(|ty| Field {
                    owner: 1,
                    ty,
                    span: span(4),
                    stable: true,
                }))
            },
            |i| i.fields[0].owner = 3,
            |i| i.fields[0].owner = 1,
            |i| i.fields[0].ty = 1,
            |i| i.leaf.result = 3,
            |i| i.wrapper.result = 1,
            |i| i.wrapper.parameters[1].ty = 3,
            |i| i.wrapper.parameters[1].ty = 1,
            |i| i.exits[1].arguments[0] = 2,
            |i| i.fields[0].span = span(100),
            |i| i.returned.span = Span { start: 20, end: 20 },
            |i| i.leaf.parameters[0].span = span(100),
            |i| i.wrapper.parameters[1].span = Span { start: 35, end: 30 },
            |i| i.exits[1].span = span(100),
        ];
        for change in invalid {
            let mut cfg = input();
            // 形参身份变更本该触发 L0162；损坏的类型化输入优先被拒绝。
            cfg.returned.root = 0;
            change(&mut cfg);
            assert!(matches!(check(&cfg), Err(Failure::Invalid(_))));
        }
    }

    #[test]
    fn unsupported_shapes_do_not_yield_an_origin() {
        let unsupported: &[fn(&mut Input)] = &[
            |i| i.leaf.parameters[0].mode = Mode::Inout,
            |i| i.wrapper.parameters[1].mode = Mode::Own,
            |i| i.types[0] = TypeClass::Unknown,
            |i| i.types[2] = TypeClass::Error,
            |i| i.fields[0].stable = false,
            |i| i.exits.clear(),
            |i| {
                i.exits.push(Forward {
                    arguments: [1, 0],
                    span: span(90),
                })
            },
        ];
        for change in unsupported {
            let mut cfg = input();
            change(&mut cfg);
            assert!(matches!(check(&cfg), Err(Failure::Unsupported(_))));
        }
    }
}

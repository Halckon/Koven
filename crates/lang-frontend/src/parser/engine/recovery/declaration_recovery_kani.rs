use super::super::boundary::DeclarationStops;
use super::super::class::ClassifierHeaderOwner;
use super::declaration_recovery::{
    RecoveryTokenEffect, can_push_paired_group_closer, classify_recovery_token_effect,
    may_pair_recovery_group, recovery_delimiter_shield_flags, recovery_owner_baseline,
    recovery_should_accept_soft_comma, recovery_should_stop_at_eof_or_proven_closer,
    supertype_header_owner,
};
use crate::lexer::{
    FloatLiteralSuffix, IntegerLiteralSuffix, InvalidKind, Keyword, LexemeKind, ReservedWord,
    Symbol, TokenKind, TriviaKind,
};
use crate::parser::trial::{CallTrial, RecoveryTypeListAction, recovery_type_list_action};

macro_rules! define_exhaustive_unit_enum_any {
    ($fn_name:ident, $enum_ty:ty, [$($variant:ident),+ $(,)?]) => {
        fn $fn_name() -> $enum_ty {
            #[deny(unreachable_patterns)]
            const fn assert_exhaustive(value: $enum_ty) {
                match value {
                    $(<$enum_ty>::$variant => {},)+
                }
            }

            const ALL: &[$enum_ty] = &[$(<$enum_ty>::$variant),+];
            let idx: usize = kani::any();
            kani::assume(idx < ALL.len());
            let picked = ALL[idx];
            assert_exhaustive(picked);
            picked
        }
    };
}

define_exhaustive_unit_enum_any!(
    any_integer_literal_suffix,
    IntegerLiteralSuffix,
    [None, Long, Unsigned, UnsignedLong]
);

define_exhaustive_unit_enum_any!(any_float_literal_suffix, FloatLiteralSuffix, [None, Float]);

define_exhaustive_unit_enum_any!(
    any_keyword,
    Keyword,
    [
        Class, Companion, Const, Enum, Extern, Fun, Import, Interface, Object, Package, Typealias,
        Val, Var, Vararg, Break, Continue, Else, For, If, In, Is, Return, When, While, Unsafe,
        Internal, Private, Public, As, False, Null, Operator, Override, Super, This, True,
    ]
);

define_exhaustive_unit_enum_any!(
    any_reserved_word,
    ReservedWord,
    [
        Async, Await, Suspend, Actor, Spawn, Sealed, Dyn, Where, Yield, Macro, Reify,
    ]
);

define_exhaustive_unit_enum_any!(
    any_symbol,
    Symbol,
    [
        LeftParen,
        RightParen,
        LeftBracket,
        RightBracket,
        LeftBrace,
        RightBrace,
        Comma,
        Colon,
        Semicolon,
        At,
        Dot,
        QuestionDot,
        Question,
        QuestionColon,
        BangBang,
        Bang,
        ColonColon,
        Arrow,
        Star,
        Slash,
        Percent,
        Plus,
        Minus,
        DotDot,
        DotDotLess,
        Less,
        Greater,
        LessEqual,
        GreaterEqual,
        EqualEqual,
        BangEqual,
        Ampersand,
        AndAnd,
        OrOr,
        PlusEqual,
        MinusEqual,
        StarEqual,
        SlashEqual,
        PercentEqual,
        Equal,
        AsQuestion,
        BangIn,
        BangIs,
    ]
);

define_exhaustive_unit_enum_any!(
    any_trivia_kind,
    TriviaKind,
    [Whitespace, Newline, LineComment, BlockComment]
);

define_exhaustive_unit_enum_any!(
    any_invalid_kind,
    InvalidKind,
    [
        UnexpectedCharacter,
        UnterminatedBlockComment,
        InvalidStringEscape,
        InvalidCharLiteral,
        InvalidNumericLiteral,
    ]
);

macro_rules! define_exhaustive_enum_any {
    (
        $fn_name:ident,
        $enum_ty:ty,
        [$($pat:pat => $ctor:expr),+ $(,)?]
    ) => {
        fn $fn_name() -> $enum_ty {
            #[deny(unreachable_patterns)]
            const fn assert_exhaustive(value: $enum_ty) {
                match value {
                    $($pat => {},)+
                }
            }

            const COUNT: usize = 0usize $(+ {
                let _ = stringify!($pat);
                1usize
            })+;
            let tag: usize = kani::any();
            kani::assume(tag < COUNT);

            let mut cursor = 0usize;
            $(
                if tag == cursor {
                    let picked = $ctor;
                    assert_exhaustive(picked);
                    return picked;
                }
                cursor += 1;
            )+
            unreachable!()
        }
    };
}

define_exhaustive_enum_any!(
    any_token_kind,
    TokenKind,
    [
        TokenKind::Identifier => TokenKind::Identifier,
        TokenKind::IntegerLiteral(_) => TokenKind::IntegerLiteral(any_integer_literal_suffix()),
        TokenKind::FloatLiteral(_) => TokenKind::FloatLiteral(any_float_literal_suffix()),
        TokenKind::CharLiteral => TokenKind::CharLiteral,
        TokenKind::StringStart => TokenKind::StringStart,
        TokenKind::StringText => TokenKind::StringText,
        TokenKind::InterpolationStart => TokenKind::InterpolationStart,
        TokenKind::InterpolationEnd => TokenKind::InterpolationEnd,
        TokenKind::StringEnd => TokenKind::StringEnd,
        TokenKind::Keyword(_) => TokenKind::Keyword(any_keyword()),
        TokenKind::ReservedWord(_) => TokenKind::ReservedWord(any_reserved_word()),
        TokenKind::Symbol(_) => TokenKind::Symbol(any_symbol()),
    ]
);

define_exhaustive_enum_any!(
    any_lexeme_kind,
    LexemeKind,
    [
        LexemeKind::Token(_) => LexemeKind::Token(any_token_kind()),
        LexemeKind::Trivia(_) => LexemeKind::Trivia(any_trivia_kind()),
        LexemeKind::Invalid(_) => LexemeKind::Invalid(any_invalid_kind()),
        LexemeKind::Eof => LexemeKind::Eof,
    ]
);

#[kani::proof]
#[kani::unwind(8)]
fn verify_owner_and_paired_group_stack_invariants_len_6() {
    let proven_type_closer: Option<usize> = if kani::any() { Some(kani::any()) } else { None };
    let mut owners = [(0u8, 0usize); 6];
    let mut owners_len = 0usize;
    let mut delimiters_len = 0usize;
    let mut paired_groups = [(0usize, 0usize); 6];
    let mut paired_len = 0usize;

    let steps: usize = kani::any();
    kani::assume(steps <= 6);

    let mut step = 0usize;
    while step < steps {
        let op: u8 = kani::any();
        kani::assume(op < 6);
        match op {
            0 => {
                let owner_kind: u8 = if kani::any() { 0 } else { 1 };
                owners[owners_len] = (owner_kind, delimiters_len);
                owners_len += 1;
            }
            1 => {
                if owners_len > 0 {
                    owners_len -= 1;
                    let baseline = owners[owners_len].1;
                    assert!(baseline <= delimiters_len);
                    delimiters_len = baseline;
                }
            }
            2 => {
                delimiters_len += 1;
            }
            3 => {
                let top_depth = if owners_len > 0 {
                    Some(owners[owners_len - 1].1)
                } else {
                    None
                };
                let baseline = recovery_owner_baseline(top_depth);
                if delimiters_len > baseline {
                    delimiters_len -= 1;
                    assert!(delimiters_len >= baseline);
                }
            }
            4 => {
                let closer: usize = kani::any();
                let outer = if paired_len > 0 {
                    Some(paired_groups[paired_len - 1].0)
                } else {
                    None
                };
                if can_push_paired_group_closer(closer, proven_type_closer, outer) {
                    paired_groups[paired_len] = (closer, delimiters_len);
                    paired_len += 1;
                }
            }
            _ => {
                if paired_len > 0 {
                    paired_len -= 1;
                }
            }
        }

        step += 1;
    }

    let mut i = 0usize;
    while i < owners_len {
        assert!(owners[i].1 <= delimiters_len);
        if i > 0 {
            assert!(owners[i - 1].1 <= owners[i].1);
        }
        i += 1;
    }

    let mut j = 0usize;
    while j < paired_len {
        if let Some(limit) = proven_type_closer {
            assert!(paired_groups[j].0 < limit);
        }
        if j > 0 {
            assert!(paired_groups[j].0 < paired_groups[j - 1].0);
        }
        j += 1;
    }
}

#[kani::proof]
fn verify_recovery_type_list_action_and_token_effect_exhaustive() {
    let allow_poison: bool = kani::any();
    let tag: u8 = kani::any();
    kani::assume(tag < 4);
    let trial = match tag {
        0 => None,
        1 => Some(CallTrial::Match {
            closing_raw: kani::any(),
            suffix_raw: kani::any(),
            additional_depth: kani::any(),
        }),
        2 => Some(CallTrial::NoMatch {
            additional_depth: kani::any(),
            closed_list_raw: Some(kani::any()),
        }),
        _ => Some(CallTrial::NoMatch {
            additional_depth: kani::any(),
            closed_list_raw: None,
        }),
    };

    let action = recovery_type_list_action(trial, allow_poison);
    match trial {
        Some(CallTrial::Match { closing_raw, .. }) => {
            assert_eq!(action, RecoveryTypeListAction::Found(closing_raw));
        }
        Some(CallTrial::NoMatch {
            closed_list_raw: Some(closer),
            ..
        }) => {
            assert_eq!(action, RecoveryTypeListAction::Found(closer));
        }
        Some(CallTrial::NoMatch {
            closed_list_raw: None,
            ..
        }) => {
            if allow_poison {
                assert_eq!(action, RecoveryTypeListAction::FallbackPoisonScan);
            } else {
                assert_eq!(action, RecoveryTypeListAction::None);
            }
        }
        None => {
            assert_eq!(action, RecoveryTypeListAction::None);
        }
    }

    let kind = any_lexeme_kind();
    let raw_index: usize = kani::any();
    let proven_closer: Option<usize> = if kani::any() { Some(kani::any()) } else { None };
    let expected_stop = matches!(kind, LexemeKind::Eof) || proven_closer == Some(raw_index);
    assert_eq!(
        recovery_should_stop_at_eof_or_proven_closer(kind, raw_index, proven_closer),
        expected_stop
    );

    let expected_effect = match kind {
        LexemeKind::Token(TokenKind::StringStart) => RecoveryTokenEffect::PushStringOwner,
        LexemeKind::Token(TokenKind::StringEnd) => RecoveryTokenEffect::PopStringOwner,
        LexemeKind::Token(TokenKind::InterpolationStart) => {
            RecoveryTokenEffect::PushInterpolationOwner
        }
        LexemeKind::Token(TokenKind::InterpolationEnd) => {
            RecoveryTokenEffect::PopInterpolationOwner
        }
        LexemeKind::Invalid(InvalidKind::InvalidStringEscape) => {
            RecoveryTokenEffect::MarkStringPoison
        }
        LexemeKind::Token(TokenKind::Symbol(Symbol::LeftParen)) => {
            RecoveryTokenEffect::PushDelimiter(Symbol::RightParen)
        }
        LexemeKind::Token(TokenKind::Symbol(Symbol::LeftBracket)) => {
            RecoveryTokenEffect::PushDelimiter(Symbol::RightBracket)
        }
        LexemeKind::Token(TokenKind::Symbol(Symbol::LeftBrace)) => {
            RecoveryTokenEffect::PushDelimiter(Symbol::RightBrace)
        }
        _ => RecoveryTokenEffect::NoOp,
    };
    assert_eq!(classify_recovery_token_effect(kind), expected_effect);
}

#[kani::proof]
fn verify_supertype_owner_and_pairing_and_shield_guards_exhaustive() {
    let raw_bits: u32 = kani::any();
    let stops = DeclarationStops(raw_bits);
    let owner = supertype_header_owner(stops);
    if stops.has_class_file_boundary() {
        assert!(matches!(owner, ClassifierHeaderOwner::File));
    } else if stops.stops_at_class_member() {
        assert!(matches!(owner, ClassifierHeaderOwner::Member));
    } else {
        assert!(matches!(owner, ClassifierHeaderOwner::Declaration));
    }

    let symbol: Option<Symbol> = if kani::any() {
        Some(any_symbol())
    } else {
        None
    };
    let supertype_suffix: bool = kani::any();
    let proven_groups: bool = kani::any();
    let paired_empty: bool = kani::any();
    let has_file_angle: bool = kani::any();
    let unclosed_angle: bool = kani::any();

    let (nested_greater, protected_suffix) =
        recovery_delimiter_shield_flags(supertype_suffix, proven_groups, !paired_empty, symbol);
    assert_eq!(
        nested_greater,
        symbol == Some(Symbol::Greater) && !paired_empty
    );
    assert_eq!(
        protected_suffix,
        (supertype_suffix || proven_groups) && !paired_empty
    );
    if paired_empty {
        assert!(!nested_greater);
        assert!(!protected_suffix);
    }

    assert_eq!(
        recovery_should_accept_soft_comma(unclosed_angle, symbol),
        !unclosed_angle || symbol != Some(Symbol::Comma)
    );

    let expected_pair = (supertype_suffix
        && paired_empty
        && matches!(symbol, Some(Symbol::LeftParen | Symbol::LeftBracket)))
        || (has_file_angle
            && stops.has_greater()
            && matches!(
                symbol,
                Some(Symbol::LeftParen | Symbol::LeftBracket | Symbol::LeftBrace)
            ));
    assert_eq!(
        may_pair_recovery_group(
            supertype_suffix,
            paired_empty,
            has_file_angle,
            stops,
            symbol
        ),
        expected_pair
    );
    if symbol == Some(Symbol::LeftBrace) && !(has_file_angle && stops.has_greater()) {
        assert!(!may_pair_recovery_group(
            supertype_suffix,
            paired_empty,
            has_file_angle,
            stops,
            symbol
        ));
    }
}

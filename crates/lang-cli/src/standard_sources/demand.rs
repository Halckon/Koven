//! SPEC-1590：按需追加的标准源。`koven/math/big.ko` 只在编译单元的某份用户源导入它时追加，
//! 未导入的程序不为任意精度数值付出解析与检查成本。判定只看词法 token，不看注释、字符串或路径。
use lang_frontend::{
    lexer::{Keyword, LexemeKind, Symbol, TokenKind, lex},
    source::{SourceId, SourceMap},
};

use crate::unit_build::UnitBuildError;

/// big 源公开的顶层名称；`import koven.math.<其一>` 或 `import koven.math.*` 才追加该源。
const BIG_NUMBER_NAMES: [&str; 4] = ["BigInt", "BigDecimal", "RoundingMode", "MathError"];

/// 任一给定用户源含 `import koven.math.*` 或精确导入 big 源的公开名称时为 true。
/// 只导入 `koven.math` 的浮点、整数函数（如 `import koven.math.abs`）不追加。
pub(super) fn imports_big_numbers(
    sources: &SourceMap,
    users: &[SourceId],
) -> Result<bool, UnitBuildError> {
    for &source in users {
        let lexed = lex(sources, source).map_err(UnitBuildError::Lexer)?;
        let tokens: Vec<(TokenKind, &str)> = lexed
            .lexemes()
            .iter()
            .filter_map(|lexeme| match lexeme.kind() {
                LexemeKind::Token(kind) => Some((kind, sources.slice(lexeme.span()).unwrap_or(""))),
                _ => None,
            })
            .collect();
        if tokens.windows(6).any(is_big_number_import) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn is_big_number_import(window: &[(TokenKind, &str)]) -> bool {
    let identifier = |index: usize, text: &str| {
        window[index].0 == TokenKind::Identifier && window[index].1 == text
    };
    let dot = |index: usize| window[index].0 == TokenKind::Symbol(Symbol::Dot);
    window[0].0 == TokenKind::Keyword(Keyword::Import)
        && identifier(1, "koven")
        && dot(2)
        && identifier(3, "math")
        && dot(4)
        && (window[5].0 == TokenKind::Symbol(Symbol::Star)
            || (window[5].0 == TokenKind::Identifier && BIG_NUMBER_NAMES.contains(&window[5].1)))
}

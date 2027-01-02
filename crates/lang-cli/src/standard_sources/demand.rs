//! 按需追加的标准源（SPEC-1590、SPEC-1591）。只有内建环境（result、pair、display、builtin members）、
//! ranges 与 transforms（`in` 成员关系降低为它的私有算法）常驻；其余标准 package 只在编译单元的用户源以 import 或绝对限定名引用 `koven.<package>` 时追加，
//! 未引用的程序不为它们付出解析与检查成本。判定只看词法 token，不看注释、字符串或路径。
use std::collections::BTreeSet;

use lang_frontend::{
    lexer::{Keyword, LexemeKind, Symbol, TokenKind, lex},
    source::{SourceId, SourceMap},
};

use crate::unit_build::UnitBuildError;

/// big 源公开的顶层名称；`import koven.math.<其一>` 或 `import koven.math.*` 才追加该源。
const BIG_NUMBER_NAMES: [&str; 4] = ["BigInt", "BigDecimal", "RoundingMode", "MathError"];

/// environment 源公开的顶层名称（SPEC-1594 getenv、SPEC-1600 调用名与工作目录）。
const ENVIRONMENT_NAMES: [&str; 6] = [
    "getenv",
    "invocationName",
    "currentDirectory",
    "Process",
    "ExitStatus",
    "ProcessOutput",
];

/// 按需追加的标准 package（`koven.` 之后的段）。
pub(super) const ON_DEMAND_PACKAGES: [&str; 9] = [
    "text",
    "io",
    "math",
    "concurrent",
    "net",
    "system",
    "algorithms",
    "time",
    "collections",
];

/// 标准源自身对其他按需 package 的引用（big 另计）；`standard_dependencies_match_sources` 核对它与源码一致。
pub(super) const PACKAGE_DEPENDENCIES: [(&str, &str); 3] =
    [("net", "time"), ("time", "math"), ("collections", "text")];

/// 一个编译单元需要追加的按需标准源。
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Demand {
    packages: BTreeSet<&'static str>,
    big_numbers: bool,
    environment: bool,
}

impl Demand {
    /// 测试用：全部按需 package 与 big 源。
    #[cfg(test)]
    pub(super) fn all() -> Self {
        Self {
            packages: ON_DEMAND_PACKAGES.into_iter().collect(),
            big_numbers: true,
            environment: true,
        }
    }

    /// 是否追加 `koven.<package>` 的标准源。
    pub(super) fn package(&self, package: &str) -> bool {
        self.packages.contains(package)
    }

    /// 是否追加 `koven/math/big.ko`。
    pub(super) const fn big_numbers(&self) -> bool {
        self.big_numbers
    }

    /// SPEC-1594／SPEC-1600：是否追加 `koven/system/environment.ko`。
    pub(super) const fn environment(&self) -> bool {
        self.environment
    }
}

/// 扫描用户源：任一处 `koven.<package>`（import 路径或绝对限定名）追加该 package，big 源另按导入判定；
/// 再按标准源之间的依赖补全闭包（big 读 `koven.text`）。
pub(super) fn demand(sources: &SourceMap, users: &[SourceId]) -> Result<Demand, UnitBuildError> {
    let mut demand = Demand::default();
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
        for start in 0..tokens.len() {
            if let Some(package) = referenced_package(&tokens[start..]) {
                demand.packages.insert(package);
            }
            if is_big_number_import(&tokens[start..]) {
                demand.big_numbers = true;
            }
            if is_environment_reference(&tokens[start..]) {
                demand.environment = true;
            }
        }
    }
    if demand.big_numbers {
        demand.packages.insert("text");
    }
    // SPEC-1594／SPEC-1600：environment 源的公开函数返回 `koven.io.IoError`。
    if demand.environment {
        demand.packages.insert("io");
    }
    loop {
        let before = demand.packages.len();
        for (from, to) in PACKAGE_DEPENDENCIES {
            if demand.packages.contains(from) {
                demand.packages.insert(to);
            }
        }
        if demand.packages.len() == before {
            return Ok(demand);
        }
    }
}

/// `tokens` 以 `koven . <package>` 开头、且 package 为按需 package 时返回它。
pub(super) fn referenced_package(tokens: &[(TokenKind, &str)]) -> Option<&'static str> {
    let [first, dot, name, ..] = tokens else {
        return None;
    };
    if first.0 != TokenKind::Identifier
        || first.1 != "koven"
        || dot.0 != TokenKind::Symbol(Symbol::Dot)
        || name.0 != TokenKind::Identifier
    {
        return None;
    }
    ON_DEMAND_PACKAGES
        .iter()
        .copied()
        .find(|package| *package == name.1)
}

/// `tokens` 从候选 `import` 开始。精确导入的名称之后若仍接 `.`，路径指向同名前缀下的用户子包
/// （如 `koven.math.BigInt.Helper`、`koven.math.BigInt.*`），不是 big 源的名称；wildcard 只认紧跟
/// `koven.math.` 的 `*`，`koven.math.sub.*` 等子包通配不触发。
fn is_big_number_import(tokens: &[(TokenKind, &str)]) -> bool {
    if tokens.len() < 6 {
        return false;
    }
    let identifier = |index: usize, text: &str| {
        tokens[index].0 == TokenKind::Identifier && tokens[index].1 == text
    };
    let dot = |index: usize| {
        tokens
            .get(index)
            .is_some_and(|token| token.0 == TokenKind::Symbol(Symbol::Dot))
    };
    let prefix = tokens[0].0 == TokenKind::Keyword(Keyword::Import)
        && identifier(1, "koven")
        && dot(2)
        && identifier(3, "math")
        && dot(4);
    if !prefix {
        return false;
    }
    if tokens[5].0 == TokenKind::Symbol(Symbol::Star) {
        return true;
    }
    tokens[5].0 == TokenKind::Identifier && BIG_NUMBER_NAMES.contains(&tokens[5].1) && !dot(6)
}

/// SPEC-1594／SPEC-1600：`tokens` 从 `koven . system . <environment 名称>`（后面不再接 `.`：import
/// 或绝对限定引用）或 `import koven . system . *` 开始时，需要 environment 源。
fn is_environment_reference(tokens: &[(TokenKind, &str)]) -> bool {
    let identifier = |index: usize, text: &str| {
        tokens
            .get(index)
            .is_some_and(|token| token.0 == TokenKind::Identifier && token.1 == text)
    };
    let dot = |index: usize| {
        tokens
            .get(index)
            .is_some_and(|token| token.0 == TokenKind::Symbol(Symbol::Dot))
    };
    let path = |at: usize| {
        identifier(at, "koven") && dot(at + 1) && identifier(at + 2, "system") && dot(at + 3)
    };
    let environment_name = tokens.get(4).is_some_and(|token| {
        token.0 == TokenKind::Identifier && ENVIRONMENT_NAMES.contains(&token.1)
    });
    if path(0) && environment_name && !dot(5) {
        return true;
    }
    tokens
        .first()
        .is_some_and(|token| token.0 == TokenKind::Keyword(Keyword::Import))
        && path(1)
        && tokens
            .get(5)
            .is_some_and(|token| token.0 == TokenKind::Symbol(Symbol::Star))
}

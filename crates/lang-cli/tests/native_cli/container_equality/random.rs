//! 随机比较对：编译器的判等结果与按 Guide 03 独立写出的模型对照。
use std::fmt::Write;

use super::super::assert_both_native_entries;

struct Random(u64);

impl Random {
    fn below(&mut self, limit: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (mixed ^ (mixed >> 31)) % limit
    }
}

#[derive(Clone)]
enum Type {
    Int,
    Double,
    Text,
    Record,
    Choice,
    Nullable(Box<Type>),
    Boxed(Box<Type>),
    Sequence(&'static str, &'static str, Box<Type>),
}

#[derive(Clone)]
enum Value {
    Int(i64),
    Double(f64),
    Text(String),
    Null,
    Record(f64, Vec<Value>),
    Choice(usize, Vec<Value>),
    Boxed(Box<Value>),
    Sequence(Vec<Value>),
}

const DECLARATIONS: &str = r#"
value class Record(val weight: Double, val names: List<String>)
enum class Choice { Words(words: Array<String>), More(next: Box<Choice>), Empty }
fun nan(): Double { val zero = 0.0
    return zero / zero }
fun <T : Equatable> same(a: T, b: T): Boolean = a == b
fun expect(equal: Boolean, unequal: Boolean, bound: Boolean, wanted: Boolean, pair: Int): Unit {
    if (equal != wanted || unequal == wanted || bound != wanted) { println("pair ${pair}: ${equal} ${unequal} ${bound}, wanted ${wanted}") }
}
"#;

fn random_type(random: &mut Random, depth: u32) -> Type {
    let kinds = if depth == 0 { 5 } else { 10 };
    match random.below(kinds) {
        0 => Type::Int,
        1 => Type::Double,
        2 => Type::Text,
        3 => Type::Record,
        4 => Type::Choice,
        5 => match random_type(random, depth - 1) {
            nullable @ Type::Nullable(_) => nullable,
            // 可空元素容器的可空形式还不能建值（SPEC-1397“仍不支持的形状”），与判等无关。
            Type::Sequence(name, constructor, element) if matches!(*element, Type::Nullable(_)) => {
                Type::Sequence(name, constructor, element)
            }
            inner => Type::Nullable(inner.into()),
        },
        6 => Type::Boxed(
            [Type::Record, Type::Choice][random.below(2) as usize]
                .clone()
                .into(),
        ),
        kind => {
            let (name, constructor) = [
                ("Array", "arrayOf"),
                ("List", "listOf"),
                ("MutableList", "mutableListOf"),
            ][kind as usize - 7];
            Type::Sequence(name, constructor, random_type(random, depth - 1).into())
        }
    }
}

fn type_text(ty: &Type) -> String {
    match ty {
        Type::Int => "Int".into(),
        Type::Double => "Double".into(),
        Type::Text => "String".into(),
        Type::Record => "Record".into(),
        Type::Choice => "Choice".into(),
        Type::Nullable(inner) => format!("{}?", type_text(inner)),
        Type::Boxed(inner) => format!("Box<{}>", type_text(inner)),
        Type::Sequence(name, _, element) => format!("{name}<{}>", type_text(element)),
    }
}

/// 小值域使相等与只差一处的情形都常见。
fn random_value(random: &mut Random, ty: &Type, depth: u32) -> Value {
    let several = |random: &mut Random, ty: &Type| {
        (0..random.below(3))
            .map(|_| random_value(random, ty, depth + 1))
            .collect::<Vec<_>>()
    };
    match ty {
        Type::Int => Value::Int(random.below(2) as i64),
        Type::Double => Value::Double([0.0, -0.0, 1.5, f64::NAN][random.below(4) as usize]),
        Type::Text => Value::Text(["", "a", "b", "aa"][random.below(4) as usize].into()),
        Type::Record => Value::Record(
            [0.0, -0.0, 2.0][random.below(3) as usize],
            several(random, &Type::Text),
        ),
        Type::Choice => match random.below(if depth > 4 { 2 } else { 3 }) {
            0 => Value::Choice(0, several(random, &Type::Text)),
            1 => Value::Choice(2, Vec::new()),
            _ => Value::Choice(1, vec![random_value(random, ty, depth + 1)]),
        },
        Type::Nullable(_) if random.below(3) == 0 => Value::Null,
        Type::Nullable(inner) => random_value(random, inner, depth),
        Type::Boxed(inner) => Value::Boxed(random_value(random, inner, depth + 1).into()),
        Type::Sequence(_, _, element) => Value::Sequence(several(random, element)),
    }
}

/// 只重抽一处内层值，得到与原值仅可能相差一处的副本。
fn nudge(random: &mut Random, ty: &Type, value: &Value, depth: u32) -> Value {
    match (ty, value) {
        (Type::Sequence(_, _, element), Value::Sequence(items)) if !items.is_empty() => {
            let mut items = items.clone();
            let index = random.below(items.len() as u64) as usize;
            items[index] = nudge(random, element, &items[index], depth + 1);
            Value::Sequence(items)
        }
        (Type::Boxed(inner), Value::Boxed(item)) => {
            Value::Boxed(nudge(random, inner, item, depth + 1).into())
        }
        (Type::Nullable(inner), present) if !matches!(present, Value::Null) => {
            nudge(random, inner, present, depth)
        }
        _ => random_value(random, ty, depth),
    }
}

/// Guide 03：长度相同且逐元素相等；先比较变体；浮点按 IEEE 754。
fn model_equal(left: &Value, right: &Value) -> bool {
    let all = |left: &[Value], right: &[Value]| {
        left.len() == right.len() && left.iter().zip(right).all(|(l, r)| model_equal(l, r))
    };
    match (left, right) {
        (Value::Int(l), Value::Int(r)) => l == r,
        (Value::Double(l), Value::Double(r)) => l == r,
        (Value::Text(l), Value::Text(r)) => l == r,
        (Value::Null, Value::Null) => true,
        (Value::Record(l, ls), Value::Record(r, rs)) => l == r && all(ls, rs),
        (Value::Choice(l, ls), Value::Choice(r, rs)) => l == r && all(ls, rs),
        (Value::Boxed(l), Value::Boxed(r)) => model_equal(l, r),
        (Value::Sequence(l), Value::Sequence(r)) => all(l, r),
        _ => false,
    }
}

fn double_text(value: f64) -> String {
    if value.is_nan() {
        "nan()".into()
    } else {
        format!("{value:?}")
    }
}

fn value_text(ty: &Type, value: &Value) -> String {
    let list = |ty: &Type, items: &[Value]| {
        let items: Vec<_> = items.iter().map(|item| value_text(ty, item)).collect();
        items.join(", ")
    };
    match (ty, value) {
        (_, Value::Null) => "null".into(),
        (Type::Nullable(inner), value) => value_text(inner, value),
        (_, Value::Int(value)) => value.to_string(),
        (_, Value::Double(value)) => double_text(*value),
        (_, Value::Text(value)) => format!("\"{value}\""),
        (_, Value::Record(weight, names)) => format!(
            "Record({}, listOf<String>({}))",
            double_text(*weight),
            list(&Type::Text, names)
        ),
        (_, Value::Choice(0, words)) => {
            format!(
                "Choice.Words(arrayOf<String>({}))",
                list(&Type::Text, words)
            )
        }
        (_, Value::Choice(1, next)) => {
            format!("Choice.More(Box<Choice>({}))", list(&Type::Choice, next))
        }
        (_, Value::Choice(..)) => "Choice.Empty".into(),
        (Type::Boxed(inner), Value::Boxed(item)) => {
            format!("Box<{}>({})", type_text(inner), value_text(inner, item))
        }
        (Type::Sequence(_, constructor, element), Value::Sequence(items)) => {
            format!(
                "{constructor}<{}>({})",
                type_text(element),
                list(element, items)
            )
        }
        _ => unreachable!("value was generated for its type"),
    }
}

/// 生成一个程序；返回源码与其中模型判为相等的对数。
fn program(seed: u64, pairs: usize) -> (String, usize) {
    let mut random = Random(seed);
    let mut source = DECLARATIONS.to_owned();
    let mut calls = String::new();
    let mut equal = 0;
    for pair in 0..pairs {
        let ty = Type::Sequence("List", "listOf", random_type(&mut random, 3).into());
        let left = random_value(&mut random, &ty, 0);
        let right = match random.below(3) {
            0 => left.clone(),
            1 => nudge(&mut random, &ty, &left, 0),
            _ => random_value(&mut random, &ty, 0),
        };
        let wanted = model_equal(&left, &right);
        equal += usize::from(wanted);
        let name = type_text(&ty);
        writeln!(
            source,
            "fun pair{pair}(): Unit {{\n    val a: {name} = {}\n    val b: {name} = {}\n    expect(a == b, a != b, same(a, b), {wanted}, {pair})\n}}",
            value_text(&ty, &left),
            value_text(&ty, &right),
        )
        .unwrap();
        writeln!(calls, "    pair{pair}()").unwrap();
    }
    write!(
        source,
        "fun main(): Unit {{\n{calls}    println(\"done\")\n}}\n"
    )
    .unwrap();
    (source, equal)
}

/// `KOVEN_EQUALITY_SEEDS` 可扩大本地抽样；默认种子固定，结果可复现。
#[test]
fn random_nested_pairs_match_the_independent_model() {
    let seeds = std::env::var("KOVEN_EQUALITY_SEEDS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(2);
    for seed in 0..seeds {
        let (source, equal) = program(seed, 60);
        // 两种结果都要有足够样本，否则对照没有意义。
        assert!(
            (10..=50).contains(&equal),
            "seed {seed}: {equal} equal pairs"
        );
        assert_both_native_entries(&source, b"done\n");
    }
}

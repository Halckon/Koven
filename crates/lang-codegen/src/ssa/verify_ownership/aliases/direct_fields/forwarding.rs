//! 基本块参数到其唯一来源值的归一。
use super::*;

/// 逐个消去平凡参数：除自身外，所有入边（含回边）归一后只带来同一个值的参数就是该值。
/// 循环体内的参数由此归一到合流点的参数，而不是各自成为不同身份；带来不同值的参数
/// 不在结果里。入口块与没有入边的参数没有来源。
pub(super) fn value_forwarding(function: &Function) -> BTreeMap<ValueId, ValueId> {
    let mut arguments = BTreeMap::<ValueId, BTreeSet<ValueId>>::new();
    for block in &function.blocks {
        for edge in edges(&block.terminator.as_ref().expect("verified terminator").kind) {
            if edge.target.index() == 0 {
                continue;
            }
            let parameters = &function.block(edge.target).unwrap().parameters;
            for (parameter, argument) in parameters.iter().zip(&edge.arguments) {
                if let (EntityId::Value(parameter), EntityId::Value(argument)) =
                    (*parameter, *argument)
                {
                    arguments.entry(parameter).or_default().insert(argument);
                }
            }
        }
    }
    let mut forwards = BTreeMap::new();
    loop {
        let resolved = forwards.len();
        arguments.retain(|&parameter, incoming| {
            let mut sources = incoming
                .iter()
                .map(|&argument| forwarded_value(&forwards, argument))
                .filter(|&source| source != parameter);
            let Some(source) = sources.next() else {
                return true;
            };
            if sources.any(|other| other != source) {
                return true;
            }
            forwards.insert(parameter, source);
            false
        });
        if forwards.len() == resolved {
            return forwards;
        }
    }
}

/// 每次只登记已归一的来源，且来源不是参数自身，因此链条无环。
pub(super) fn forwarded_value(forwards: &BTreeMap<ValueId, ValueId>, start: ValueId) -> ValueId {
    let mut value = start;
    while let Some(&previous) = forwards.get(&value) {
        value = previous;
    }
    value
}

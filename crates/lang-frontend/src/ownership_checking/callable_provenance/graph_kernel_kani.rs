//! Kani 有界模型检验 harness：验证 `callable_provenance/graph_kernel` 的平坦半格律、叶子提取与均匀合并折叠。

use super::graph::NodeId;
use super::graph_kernel::{OriginValue, collapse_merge_inputs};

fn any_origin_value() -> OriginValue<u32> {
    match kani::any::<u8>() % 3 {
        0 => OriginValue::Bottom,
        1 => OriginValue::Known(kani::any()),
        _ => OriginValue::Unknown,
    }
}

fn lattice_rank<O>(value: OriginValue<O>) -> u8 {
    match value {
        OriginValue::Bottom => 0,
        OriginValue::Known(_) => 1,
        OriginValue::Unknown => 2,
    }
}

#[kani::proof]
fn verify_origin_value_lattice_laws_full_u32() {
    let a = any_origin_value();
    let b = any_origin_value();
    let c = any_origin_value();

    // Commutativity, associativity, idempotence
    assert_eq!(a.join(b), b.join(a));
    assert_eq!(a.join(b).join(c), a.join(b.join(c)));
    assert_eq!(a.join(a), a);

    // Bottom identity & top absorber
    assert_eq!(OriginValue::Bottom.join(a), a);
    assert_eq!(OriginValue::Unknown.join(a), OriginValue::Unknown);

    // Distinct Known values join to Unknown (flat lattice, no conflicting origin kept)
    match (a, b) {
        (OriginValue::Known(x), OriginValue::Known(y)) if x != y => {
            assert_eq!(a.join(b), OriginValue::Unknown);
        }
        _ => {}
    }

    // Monotonic rank bounded by height 2, strictly increasing whenever the value changes
    let ab = a.join(b);
    assert!(lattice_rank(a) <= lattice_rank(ab));
    assert!(lattice_rank(b) <= lattice_rank(ab));
    if ab != a {
        assert!(lattice_rank(a) < lattice_rank(ab));
    }
    if ab != b {
        assert!(lattice_rank(b) < lattice_rank(ab));
    }
    assert!(lattice_rank(ab) <= 2);
}

#[kani::proof]
fn verify_leaf_and_extract_origin_full_u32() {
    let origin: u32 = kani::any();
    let valid: bool = kani::any();
    let val = OriginValue::from_leaf(origin, valid);
    assert_eq!(val.into_known(), if valid { Some(origin) } else { None });
    assert_eq!(OriginValue::<u32>::Bottom.into_known(), None);
    assert_eq!(OriginValue::<u32>::Unknown.into_known(), None);
}

#[kani::proof]
#[kani::unwind(6)]
fn verify_collapse_merge_inputs_bounded_4() {
    let len: usize = kani::any();
    kani::assume(len <= 4);
    let arr = [
        NodeId::from_raw_for_verification(kani::any()),
        NodeId::from_raw_for_verification(kani::any()),
        NodeId::from_raw_for_verification(kani::any()),
        NodeId::from_raw_for_verification(kani::any()),
    ];
    let slice = &arr[..len];
    let res = collapse_merge_inputs(slice);

    if len == 0 {
        assert_eq!(res, Some(NodeId::default()));
    } else {
        let mut all_eq = true;
        let mut i = 1;
        while i < len {
            if slice[i] != slice[0] {
                all_eq = false;
            }
            i += 1;
        }
        if all_eq {
            assert_eq!(res, Some(slice[0]));
        } else {
            assert_eq!(res, None);
        }
    }
}

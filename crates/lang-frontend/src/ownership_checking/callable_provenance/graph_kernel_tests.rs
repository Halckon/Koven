use super::graph::NodeId;
use super::graph_kernel::{OriginValue, collapse_merge_inputs};

#[test]
fn origin_value_flat_lattice_laws_and_extraction() {
    assert_eq!(
        OriginValue::<u32>::Bottom.join(OriginValue::Known(7)),
        OriginValue::Known(7)
    );
    assert_eq!(
        OriginValue::Known(7).join(OriginValue::Known(7)),
        OriginValue::Known(7)
    );
    assert_eq!(
        OriginValue::Known(7).join(OriginValue::Known(8)),
        OriginValue::Unknown
    );
    assert_eq!(
        OriginValue::Known(7).join(OriginValue::Unknown),
        OriginValue::Unknown
    );

    assert_eq!(OriginValue::from_leaf(5u32, true).into_known(), Some(5));
    assert_eq!(OriginValue::from_leaf(5u32, false).into_known(), None);
}

#[test]
fn collapse_merge_inputs_handles_empty_uniform_and_mixed() {
    let n1 = NodeId::from_raw_for_verification(1);
    let n2 = NodeId::from_raw_for_verification(2);

    assert_eq!(collapse_merge_inputs(&[]), Some(NodeId::default()));
    assert_eq!(collapse_merge_inputs(&[n1, n1, n1]), Some(n1));
    assert_eq!(collapse_merge_inputs(&[n1, n2, n1]), None);
}

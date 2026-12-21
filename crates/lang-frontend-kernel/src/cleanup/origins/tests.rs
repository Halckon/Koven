//! T5 的合流必须保留每个 (owner, site) 的来源。只比较集合大小会漏掉等量替换。

use super::*;

/// 缺键或非空来源子集，每个非空子集都可为全路径持有或条件持有。
fn tables() -> Vec<BTreeMap<LocalId, Origins>> {
    let mut choices = vec![None];
    for mask in 1..8 {
        let sites: BTreeSet<_> = (0..3)
            .filter(|i| mask & (1 << i) != 0)
            .map(|i| ResourceId {
                block: i / 2,
                init_index: i % 2,
            })
            .collect();
        let sites = if sites.len() == 1 {
            Sites::One(*sites.first().unwrap())
        } else {
            Sites::Many(Rc::new(sites))
        };
        for always_owned in [false, true] {
            choices.push(Some(Origins {
                always_owned,
                sites: sites.clone(),
            }));
        }
    }
    let mut tables = Vec::new();
    for a in &choices {
        for b in &choices {
            tables.push(
                [a, b]
                    .into_iter()
                    .enumerate()
                    .filter_map(|(owner, slot)| Some((owner, slot.clone()?)))
                    .collect(),
            );
        }
    }
    tables
}

fn snapshot(table: &BTreeMap<LocalId, Origins>) -> BTreeMap<LocalId, OwnerResources> {
    table
        .iter()
        .map(|(&owner, slot)| (owner, resources(owner, slot.clone())))
        .collect()
}

#[test]
fn t5_origin_merge_preserves_exact_sites_and_reports_every_change() {
    let tables = tables();
    assert_eq!(tables.len(), 15 * 15);
    for left in &tables {
        let before = snapshot(left);
        for right in &tables {
            let other = snapshot(right);
            let mut joined = left.clone();
            let changed = merge(&mut joined, right);
            let result = snapshot(&joined);
            assert_eq!(changed, result != before);
            assert!(result.keys().all(|owner| *owner < 2));
            // 共享来源集合的两个前驱在合流后仍须可用。
            assert_eq!(snapshot(left), before);
            assert_eq!(snapshot(right), other);
            for owner in 0..2 {
                let predecessors = [before.get(&owner), other.get(&owner)];
                let sites: BTreeSet<_> = predecessors
                    .into_iter()
                    .flatten()
                    .flat_map(|p| p.origins.iter().copied())
                    .collect();
                let expected = (!sites.is_empty()).then(|| OwnerResources {
                    owner,
                    always_owned: predecessors
                        .into_iter()
                        .all(|p| p.is_some_and(|s| s.always_owned)),
                    origins: sites,
                });
                assert_eq!(
                    result.get(&owner),
                    expected.as_ref(),
                    "{before:?} + {other:?}"
                );
            }
            assert!(!merge(&mut joined, right), "合流相同前驱必须稳定");
            assert_eq!(snapshot(&joined), result);
        }
    }
}

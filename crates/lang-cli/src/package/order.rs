use std::collections::{BTreeMap, BTreeSet};

/// Emit complete dependency layers for both local projects and locked source packages.
pub fn dependency_order<T, D>(
    nodes: &BTreeMap<String, T>,
    edges: impl Fn(&T) -> &BTreeMap<String, D>,
) -> Result<Vec<String>, String> {
    let mut users: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut remaining = BTreeMap::new();
    let mut ready = BTreeSet::new();
    for (name, node) in nodes {
        let dependencies = edges(node);
        remaining.insert(name.as_str(), dependencies.len());
        if dependencies.is_empty() {
            ready.insert(name.as_str());
        }
        for dependency in dependencies.keys() {
            if !nodes.contains_key(dependency) {
                return Err(format!("missing dependency: {name} -> {dependency}"));
            }
            users.entry(dependency).or_default().push(name);
        }
    }
    let mut order = Vec::with_capacity(nodes.len());
    while !ready.is_empty() {
        for name in std::mem::take(&mut ready) {
            order.push(name.to_owned());
            for &user in users.get(name).into_iter().flatten() {
                let count = remaining.get_mut(user).expect("known dependency consumer");
                *count -= 1;
                if *count == 0 {
                    ready.insert(user);
                }
            }
        }
    }
    if order.len() < nodes.len() {
        // Every blocked project has a blocked dependency. Follow sorted edges until a node repeats.
        let mut current = *remaining
            .iter()
            .find(|(_, n)| **n > 0)
            .expect("blocked graph")
            .0;
        let mut indices = BTreeMap::new();
        let mut path = Vec::new();
        loop {
            if let Some(start) = indices.insert(current, path.len()) {
                path.push(current);
                return Err(format!("dependency cycle: {}", path[start..].join(" -> ")));
            }
            path.push(current);
            current = edges(&nodes[current])
                .keys()
                .find(|name| remaining[name.as_str()] > 0)
                .expect("blocked dependency");
        }
    }
    Ok(order)
}

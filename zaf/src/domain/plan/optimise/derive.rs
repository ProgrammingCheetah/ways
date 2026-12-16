//! The `derive` pass: the order edges, the provider of a name before each node that needs it
//! (D2, D13, D29, M3).
//!
//! It reads a normalised plan (`names::normalise`): a done filed ticket is already out of the
//! nodes and what it provided is `existing`, so a need on it finds no provider and makes no wait.

use std::collections::{BTreeMap, BTreeSet};

use super::Working;
use crate::domain::plan::{MovedWait, Name, Node, NodeId, NodeKind, Order, WaitKind, WaitMove};

/// Adds the order edges to `working.orders`, which sort by the reference's edge key (natural
/// from, natural to, name).
///
/// - For each name a node needs, an [`Order`] from the node that provides it to the node, on the
///   name. A name no node provides (existing code, or another epic's task) makes no wait, and a
///   node never waits on itself.
/// - Each of a filed node's `turns` is a wait on `turn:<area>` when the node it follows is still
///   in the plan; one after a node that is gone (a done ticket) is over and drops.
///
/// Nothing is removed: the waits already in `working.orders` stay.
///
/// Returns each need that makes no wait because the code meets it (a name in `existing`, which
/// holds what the done filed tickets provided too), as a [`MovedWait`] of [`WaitMove::Existing`].
pub fn derive(working: &mut Working) -> Vec<MovedWait> {
    let provider = providers(&working.plan.nodes);
    let ids: BTreeSet<&NodeId> = working.plan.nodes.iter().map(|node| &node.id).collect();
    let existing = working.plan.existing.as_ref();
    let mut orders = Vec::new();
    let mut moved = Vec::new();
    for node in &working.plan.nodes {
        for turn in &node.turns {
            if ids.contains(&turn.0) {
                orders.push(Order::new(
                    turn.0.clone(),
                    node.id.clone(),
                    Name::from(format!("turn:{}", turn.1)),
                    WaitKind::Turn,
                ));
            }
        }
        let needs: BTreeSet<&Name> = node
            .behaviours
            .iter()
            .flat_map(|behaviour| &behaviour.needs)
            .collect();
        let behaviour_needs: BTreeSet<&Name> = node
            .behaviours
            .iter()
            .flat_map(|behaviour| &behaviour.behaviour_needs)
            .collect();
        for name in needs {
            if behaviour_needs.contains(name) {
                // A behaviour wait is an edge the passes carry: on the real work, an implementer
                // or else the body provider, never an interface and never re-derived as a name.
                let givers = implementers(&working.plan.nodes, name, &provider);
                if !givers.is_empty() {
                    for from in givers.into_iter().filter(|from| **from != node.id) {
                        orders.push(Order::new(
                            from.clone(),
                            node.id.clone(),
                            name.clone(),
                            WaitKind::Behaviour,
                        ));
                    }
                    continue;
                }
            }
            if let Some(from) = provider.get(name).filter(|from| **from != &node.id) {
                orders.push(Order::new(
                    (*from).clone(),
                    node.id.clone(),
                    name.clone(),
                    WaitKind::Name,
                ));
            } else if !provider.contains_key(name)
                && existing.is_some_and(|existing| existing.contains(name))
            {
                moved.push(MovedWait {
                    node: node.id.to_string(),
                    name: name.to_string(),
                    why: WaitMove::Existing,
                });
            }
        }
    }
    working.orders.extend(orders);
    moved
}

/// The nodes whose real work gives `name`: the body nodes whose behaviours implement it, else the
/// body node that provides it. An interface node's stand-in is never one.
fn implementers<'a>(
    nodes: &'a [Node],
    name: &Name,
    provider: &BTreeMap<&Name, &'a NodeId>,
) -> Vec<&'a NodeId> {
    let implementing: Vec<&NodeId> = nodes
        .iter()
        .filter(|node| node.kind == NodeKind::Body)
        .filter(|node| node.behaviours.iter().any(|b| b.implements.contains(name)))
        .map(|node| &node.id)
        .collect();
    if !implementing.is_empty() {
        return implementing;
    }
    provider
        .get(name)
        .copied()
        .filter(|id| {
            nodes
                .iter()
                .any(|node| node.id == **id && node.kind == NodeKind::Body)
        })
        .into_iter()
        .collect()
}

/// The node that provides each name. A plan that gives one name two providers is refused before
/// this runs; were it not, the node listed last would win, as in the reference.
fn providers(nodes: &[Node]) -> BTreeMap<&Name, &NodeId> {
    let mut out = BTreeMap::new();
    for node in nodes {
        for name in node.behaviours.iter().flat_map(|b| &b.provides) {
            out.insert(name, &node.id);
        }
    }
    out
}

#[cfg(test)]
mod tests;

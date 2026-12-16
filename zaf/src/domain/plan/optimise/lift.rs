//! The `lift` pass: a wait on a name with a signature becomes an interface (D11, D13, D29, Q6).
//!
//! The users wait on the signature and the provider implements it. A name other epics need
//! (`shared`) is lifted too, though nothing in the plan waits on it, so their waits go through
//! this epic's interface (D13). The interface keeps the waits of the behaviour its name was lifted
//! from (D18 of 0.6.1), so a signature is never written before what it uses.

use std::collections::{BTreeMap, BTreeSet};

use super::Working;
use crate::domain::plan::{
    Area, Behaviour, Filed, Interfaces, Lift, MovedWait, Name, Node, NodeId, NodeKind, Order,
    PlanInput, WaitKind, WaitMove,
};

/// Lifts every name that has a signature into an interface node, unless the options lift none.
///
/// A name is liftable when it has a signature (it is not in `no_signature`) and its provider is a
/// body node that is not an open filed ticket (D29). The lifted names are those on a wait and
/// the plan's `shared` names, in sorted order. Each goes into the interface node of the run
/// ([`interface_id`]) as a behaviour `the signature of <name>` of size 1 that writes `sig:<name>`
/// and provides the name. The provider stops providing the name and needs it instead; every wait
/// on it now comes from the interface node, and the provider waits on the interface too.
///
/// The signature takes every need of the behaviour the name was lifted from, as written before
/// this pass (D18 of 0.6.1); [`interface_waits`] then turns them into the interface's waits.
///
/// Returns each wait it moved to an interface, as a [`MovedWait`] of [`WaitMove::Lifted`] on the
/// node that waits.
pub fn lift(working: &mut Working) -> Vec<MovedWait> {
    if working.options.lift == Lift::None {
        return Vec::new();
    }
    let provider = providers(&working.plan.nodes);
    let skip = working.plan.no_signature.clone().unwrap_or_default();
    let liftable = |name: &Name| {
        let owner = provider
            .get(name)
            .and_then(|id| working.plan.nodes.iter().find(|node| node.id == *id));
        !skip.contains(name)
            && owner
                .is_some_and(|node| node.kind == NodeKind::Body && node.filed != Some(Filed::Open))
    };
    let lifted: BTreeSet<Name> = working
        .orders
        .iter()
        .filter(|order| !behaviour_wait(&working.plan.nodes, order))
        .map(|order| &order.needs)
        .chain(&working.plan.shared)
        .filter(|name| liftable(name))
        .cloned()
        .collect();
    let written = written(&working.plan.nodes);
    let mut grown = BTreeSet::new();
    let mut moved = Vec::new();
    for name in lifted {
        let owner = provider[&name].clone();
        let iface = interface_id_of(&working.plan, working.options.interfaces, &owner, &name);
        moved.extend(lift_name(working, &name, &owner, &iface, &written));
        grown.insert(iface);
    }
    interface_waits(working, &grown);
    working.plan.nodes.sort_by(|a, b| a.id.cmp(&b.id));
    moved
}

/// Whether a wait is a behaviour need of the node that waits: its tests call the provider's
/// behaviour, so lift leaves the wait on its provider, never on a stand-in (D34). This is the
/// one place that decides which waits lift may move.
fn behaviour_wait(nodes: &[Node], order: &Order) -> bool {
    nodes.iter().any(|node| {
        node.id == order.to
            && node
                .behaviours
                .iter()
                .any(|b| b.behaviour_needs.contains(&order.needs))
    })
}

/// The needs of each behaviour as written, before lifting adds the names its node now
/// implements, by the node's id and the behaviour's place in it.
fn written(nodes: &[Node]) -> BTreeMap<(NodeId, usize), BTreeSet<Name>> {
    nodes
        .iter()
        .flat_map(|node| {
            node.behaviours
                .iter()
                .enumerate()
                .map(|(at, behaviour)| ((node.id.clone(), at), behaviour.needs.clone()))
        })
        .collect()
}

/// The waits of each interface node lifting made or grew, in id order, once every name is where
/// lifting put it (D18). A signature drops the needs its own node provides. A need in the plan
/// becomes a wait on its provider, and a need on another epic's name stays, a kept wait (D13).
/// With one interface node per epic a need's provider may itself wait on that node (a task with
/// no signature that uses one of its signatures): that wait would close a cycle, so the signature
/// drops the need and the body keeps it (ruled on #1432).
fn interface_waits(working: &mut Working, grown: &BTreeSet<NodeId>) {
    let provider = providers(&working.plan.nodes);
    for iface in grown {
        let after = downstream(&working.orders, iface);
        let Some(node) = working.plan.nodes.iter_mut().find(|n| n.id == *iface) else {
            continue;
        };
        let own: BTreeSet<Name> = node
            .behaviours
            .iter()
            .flat_map(|b| b.provides.iter().cloned())
            .collect();
        for behaviour in &mut node.behaviours {
            behaviour.needs.retain(|name| {
                !own.contains(name) && provider.get(name).is_none_or(|from| !after.contains(from))
            });
            for name in &behaviour.needs {
                if let Some(from) = provider.get(name) {
                    working.orders.insert(Order::new(
                        from.clone(),
                        iface.clone(),
                        name.clone(),
                        WaitKind::Name,
                    ));
                }
            }
        }
    }
}

/// Every node that waits on `start`, directly or through others.
fn downstream(orders: &BTreeSet<Order>, start: &NodeId) -> BTreeSet<NodeId> {
    let mut found = BTreeSet::new();
    let mut todo = vec![start];
    while let Some(at) = todo.pop() {
        for order in orders.iter().filter(|order| order.from == *at) {
            if found.insert(order.to.clone()) {
                todo.push(&order.to);
            }
        }
    }
    found
}

/// The node that provides each name. A plan that gives one name two providers is refused before
/// this runs.
fn providers(nodes: &[Node]) -> BTreeMap<Name, NodeId> {
    let mut out = BTreeMap::new();
    for node in nodes {
        for name in node.behaviours.iter().flat_map(|b| &b.provides) {
            out.insert(name.clone(), node.id.clone());
        }
    }
    out
}

/// The id of the interface node a name lands in: `I:<name>` with `Each`; with `One`, the node
/// of the owner's epic and the plan's record.
fn interface_id_of(
    plan: &PlanInput,
    interfaces: Interfaces,
    owner: &NodeId,
    name: &Name,
) -> NodeId {
    match interfaces {
        Interfaces::Each => NodeId::from(format!("I:{name}")),
        Interfaces::One => {
            let epic = plan
                .nodes
                .iter()
                .find(|node| node.id == *owner)
                .and_then(|node| node.epic.as_ref());
            interface_id(epic.map(|epic| epic.as_str()), plan.record)
        }
    }
}

/// The interface node of an epic's `record`-th plan, `I@<epic>.<record>`, so a re-plan's
/// signatures never land in a ticket already filed (D11, D29). A plan with no epic has `I`, and
/// `I.<record>` after its first.
pub fn interface_id(epic: Option<&str>, record: u32) -> NodeId {
    match epic {
        Some(epic) => NodeId::from(format!("I@{epic}.{record}")),
        None if record == 1 => NodeId::from("I"),
        None => NodeId::from(format!("I.{record}")),
    }
}

/// Puts one name into the interface node `iface` (made when the plan has none), its signature
/// taking the needs `written` holds for the behaviour that provided it, and moves the waits on
/// it, returning each wait it moved.
fn lift_name(
    working: &mut Working,
    name: &Name,
    owner: &NodeId,
    iface: &NodeId,
    written: &BTreeMap<(NodeId, usize), BTreeSet<Name>>,
) -> Vec<MovedWait> {
    let epic = working
        .plan
        .nodes
        .iter()
        .find(|node| node.id == *owner)
        .and_then(|node| node.epic.clone())
        .filter(|_| working.options.interfaces == Interfaces::One);
    let source = working
        .plan
        .nodes
        .iter()
        .find(|node| node.id == *owner)
        .and_then(|node| {
            node.behaviours
                .iter()
                .position(|b| b.provides.contains(name))
        });
    let needs = source
        .and_then(|at| written.get(&(owner.clone(), at)))
        .cloned()
        .unwrap_or_default();
    let signature = Behaviour {
        text: format!("the signature of {name}"),
        size: Default::default(),
        writes: BTreeSet::from([Area::from(format!("sig:{name}"))]),
        provides: BTreeSet::from([name.clone()]),
        needs,
        behaviour_needs: BTreeSet::new(),
        implements: BTreeSet::new(),
    };
    match working.plan.nodes.iter_mut().find(|node| node.id == *iface) {
        Some(node) => node.behaviours.push(signature),
        None => working.plan.nodes.push(Node {
            id: iface.clone(),
            kind: NodeKind::Interface,
            filed: None,
            turns: Vec::new(),
            blocked_by: Vec::new(),
            epic,
            behaviours: vec![signature],
        }),
    }
    if let Some(behaviour) = working
        .plan
        .nodes
        .iter_mut()
        .find(|node| node.id == *owner)
        .zip(source)
        .and_then(|(node, at)| node.behaviours.get_mut(at))
    {
        behaviour.provides.remove(name);
        behaviour.needs.insert(name.clone());
    }
    let moved: Vec<Order> = working
        .orders
        .iter()
        .filter(|order| order.needs == *name && !behaviour_wait(&working.plan.nodes, order))
        .cloned()
        .collect();
    let lifted = moved
        .iter()
        .map(|order| MovedWait {
            node: order.to.to_string(),
            name: name.to_string(),
            why: WaitMove::Lifted,
        })
        .collect();
    for order in moved {
        working.orders.remove(&order);
        working
            .orders
            .insert(Order::new(iface.clone(), order.to, order.needs, order.kind));
    }
    working.orders.insert(Order::new(
        iface.clone(),
        owner.clone(),
        name.clone(),
        WaitKind::Name,
    ));
    lifted
}

#[cfg(test)]
mod tests;

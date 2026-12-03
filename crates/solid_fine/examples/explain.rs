//! Debugging aid: given a before and an after text, prints the anchors whose firewall hash is
//! unchanged but whose call-graph or constants projection changed (a firewall hole).
//!
//! cargo run --release -p solid_fine --example explain -- before.tsx after.tsx

use std::rc::Rc;

use solid_fine::{Doc, slice_checks};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let before = std::fs::read_to_string(&args[0]).unwrap();
    let after = std::fs::read_to_string(&args[1]).unwrap();
    let checks = Rc::new(slice_checks());
    let path = "case.tsx";
    let one = Doc::new(path, before.clone(), checks.clone(), true);
    let a = one.facts();
    let wall_a = one.firewalls();
    let two = Doc::new(path, after.clone(), checks.clone(), true);
    let b = two.facts();
    let wall_b = two.firewalls();
    for (key, view) in &b.calls {
        let Some((_, old)) = a.calls.iter().find(|(k, _)| k == key) else {
            continue;
        };
        let same_wall = wall_a.get(key) == wall_b.get(key);
        if same_wall && old != view {
            println!("HOLE calls {key:x} (firewall unchanged)\n before: {old}\n after:  {view}");
        }
    }
    for (key, view) in &b.values {
        let Some((_, old)) = a.values.iter().find(|(k, _)| k == key) else {
            continue;
        };
        if wall_a.get(key) == wall_b.get(key) && old != view {
            println!("HOLE values {key:x}\n before: {old}\n after:  {view}");
        }
    }
}

//! Declarative reconciliation. All indices refer to the result of preceding
//! operations. No references to JNI objects or live editor values belong here.
#![cfg_attr(not(target_os = "android"), allow(dead_code))]
use super::{Kind, Node};
use std::collections::{HashMap, HashSet};

/// Imperative writes are acknowledged after JNI succeeds. A later declarative
/// update must compare against what we actually displayed, not a stale value.
pub(crate) fn text_written(tree: &mut Node, id: i32, text: &str) -> bool {
    if id > 0 && tree.id == id && matches!(tree.kind, Kind::Text | Kind::Edit | Kind::Button) {
        tree.spans.clear();
        tree.text.clear();
        tree.text.push_str(text);
        return true;
    }
    tree.children
        .iter_mut()
        .any(|child| text_written(child, id, text))
}

#[derive(Debug)]
pub(crate) enum Op<'a> {
    Set(&'a Node, &'a Node),
    Child(usize, Vec<Op<'a>>),
    Insert(usize, &'a Node),
    Remove(usize, &'a Node),
    Move(usize, usize),
    Duplicate,
}
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
enum Identity<'a> {
    Key(&'a str),
    Id(i32),
}
fn identity(n: &Node) -> Option<Identity<'_>> {
    n.key
        .as_deref()
        .map(Identity::Key)
        .or_else(|| (n.id > 0).then_some(Identity::Id(n.id)))
}
fn compatible(a: &Node, b: &Node) -> bool {
    a.id == b.id
        && a.key == b.key
        && std::mem::discriminant(&a.kind) == std::mem::discriminant(&b.kind)
        && !matches!((&a.kind,&b.kind),(Kind::List{row_dp:x,fast:u,..},Kind::List{row_dp:y,fast:v,..}) if x!=y || u!=v)
}
fn changed(a: &Node, b: &Node) -> bool {
    a.text != b.text
        || a.hint != b.hint
        || a.width != b.width
        || a.height != b.height
        || a.weight != b.weight
        || a.padding != b.padding
        || a.margin != b.margin
        || a.background != b.background
        || a.radius != b.radius
        || a.color != b.color
        || a.size != b.size
        || a.align != b.align
        || a.font_weight != b.font_weight
        || a.spans != b.spans
        || a.line_height != b.line_height
        || a.tabular != b.tabular
        || a.ripple != b.ripple
        || a.shadow != b.shadow
        || a.hide_ime != b.hide_ime
        || a.list_divider != b.list_divider
        || a.mono != b.mono
        || a.multiline != b.multiline
        || a.input_type != b.input_type
        || a.search_action != b.search_action
        || a.lines != b.lines
        || a.enabled != b.enabled
        || a.draggable != b.draggable
        || a.selected != b.selected
        || a.long_click != b.long_click
        || a.pointer != b.pointer
        || a.touch_target != b.touch_target
        || a.on_edit != b.on_edit
        || a.description != b.description
        || match (&a.kind, &b.kind) {
            (Kind::Image(x), Kind::Image(y)) => !std::sync::Arc::ptr_eq(&x.pixels, &y.pixels),
            (Kind::Canvas(x),Kind::Canvas(y))=>x!=y,
            (Kind::Switch(x),Kind::Switch(y))=>x!=y,
            (Kind::AppIcon(x), Kind::AppIcon(y)) => x != y,
            (Kind::List { count: x, .. }, Kind::List { count: y, .. }) => x != y,
            _ => false,
        }
}
// A common screen rebuild retains the same control IDs at every position
// even if content changes. This proves the sets equal without allocating.
// Bound the extra walk on sparse/anonymous trees: at most 32 anonymous
// nodes up front, and at most eight additional per matching positive ID.
// If the proof budget runs out, use the original heuristic, not a guess.
fn same_control_ids(a: &Node, b: &Node) -> bool {
    fn visit(a: &Node, b: &Node, credit: &mut usize) -> bool {
        if a.id.max(0) != b.id.max(0) || a.children.len() != b.children.len() {
            return false;
        }
        if a.id > 0 {
            *credit = (*credit + 8).min(32);
        } else {
            if *credit == 0 { return false; }
            *credit -= 1;
        }
        a.children.iter().zip(&b.children).all(|(a,b)| visit(a,b,credit))
    }
    visit(a,b,&mut 32)
}
// Old clients often wrap every screen in the same anonymous Scroll/Column.
// Treat a substantially different set of controls as navigation. A stable
// root key opts out, e.g. a wizard updating a form in place.
fn navigation(a: &Node, b: &Node) -> bool {
    fn controls(n: &Node, ids: &mut HashSet<i32>) {
        if n.id > 0 {
            ids.insert(n.id);
        }
        for child in &n.children {
            controls(child, ids);
        }
    }
    if a.key.is_some() || same_control_ids(a, b) {
        return false;
    }
    let (mut left, mut right) = (HashSet::new(), HashSet::new());
    controls(a, &mut left);
    controls(b, &mut right);
    let common = left.intersection(&right).count();
    let shorter = left.len().min(right.len());
    if shorter > 0 {
        return common * 2 < shorter || (common <= 1 && left.len().max(right.len()) > 4);
    }
    left.len().max(right.len()) > 2
}
/// None means install a new screen, including new native input and scroll state.
pub(crate) fn plan<'a>(old: &'a Node, new: &'a Node) -> Option<Vec<Op<'a>>> {
    if !compatible(old, new) || navigation(old, new) {
        return None;
    }
    Some(diff(old, new))
}
// Aligned compatible children have identical identities at every position.
// Only the old sequence needs checking for the existing duplicate diagnostic.
fn aligned_duplicates(nodes: &[Node]) -> bool {
    if nodes.len() <= 8 {
        return nodes.iter().enumerate().any(|(i, node)| {
            identity(node).is_some_and(|id| {
                nodes[..i].iter().any(|previous| identity(previous) == Some(id))
            })
        });
    }
    // Sequential IDs and ordered keys are common in unchanged forms.
    // Strict monotonicity proves uniqueness without hashing or allocation.
    // Anonymous nodes do not participate in duplicate diagnostics.
    use std::cmp::Ordering;
    let mut ids = nodes.iter().filter_map(identity);
    let Some(mut previous) = ids.next() else { return false };
    let Some(next) = ids.next() else { return false };
    let direction = previous.cmp(&next);
    if direction == Ordering::Equal { return true; }
    previous = next;
    for id in ids {
        match previous.cmp(&id) {
            Ordering::Equal => return true,
            order if order == direction => previous = id,
            _ => {
                // Unordered lists must still catch duplicates anywhere,
                // including in the already-inspected prefix.
                let mut seen = HashSet::new();
                return nodes.iter().filter_map(identity).any(|id| !seen.insert(id));
            }
        }
    }
    false
}

fn diff<'a>(old: &'a Node, new: &'a Node) -> Vec<Op<'a>> {
    let mut ops = Vec::new();
    if changed(old, new) {
        ops.push(Op::Set(old, new));
    }
    let (a, b) = (&old.children, &new.children);
    if a.is_empty() && b.is_empty() {
        return ops;
    }
    if a.len() == b.len() && a.iter().zip(b).all(|(prev, next)| compatible(prev, next)) {
        if aligned_duplicates(a) {
            ops.push(Op::Duplicate);
        }
        for (i, (prev, next)) in a.iter().zip(b).enumerate() {
            let nested = diff(prev, next);
            if !nested.is_empty() {
                ops.push(Op::Child(i, nested));
            }
        }
        return ops;
    }
    let mut by_key = HashMap::new();
    let mut duplicates = HashSet::new();
    for (i, n) in a.iter().enumerate() {
        if let Some(k) = identity(n) {
            if by_key.insert(k, i).is_some() {
                duplicates.insert(k);
            }
        }
    }
    let mut seen = HashSet::new();
    for k in b.iter().filter_map(identity) {
        if !seen.insert(k) {
            duplicates.insert(k);
        }
    }
    if !duplicates.is_empty() {
        ops.push(Op::Duplicate);
    }
    let mut kept = vec![false; a.len()];
    let mut sources = Vec::with_capacity(b.len());
    for (i, n) in b.iter().enumerate() {
        let src = match identity(n) {
            Some(k) if !duplicates.contains(&k) => by_key.get(&k).copied(),
            _ => Some(i),
        }
        .filter(|&j| a.get(j).is_some_and(|prev| compatible(prev, n)));
        if let Some(j) = src {
            kept[j] = true;
        }
        sources.push(src);
    }
    // Remove first: ScrollView can never transiently hold two children.
    for (i, n) in a.iter().enumerate().rev() {
        if !kept[i] {
            ops.push(Op::Remove(i, n));
        }
    }
    let mut live: Vec<_> = kept
        .into_iter()
        .enumerate()
        .filter_map(|(i, keep)| keep.then_some(i))
        .collect();
    let mut cursor = 0;
    for (i, src) in sources.into_iter().enumerate() {
        let Some(j) = src else {
            ops.push(Op::Insert(i, &b[i]));
            continue;
        };
        if live[cursor] != j {
            let offset = live[cursor..].iter().position(|&v| v == j).unwrap();
            live[cursor..=cursor + offset].rotate_right(1);
            ops.push(Op::Move(i + offset, i));
        }
        cursor += 1;
        let nested = diff(&a[j], &b[i]);
        if !nested.is_empty() {
            ops.push(Op::Child(i, nested));
        }
    }
    ops
}

#[cfg(test)]
mod tests {
    use super::*;
    fn root(children: Vec<Node>) -> Node {
        Node::column(children).key("form")
    }
    #[test]
    fn declarative_refresh_undoes_imperative_status_or_edit_write() {
        let page = root(vec![Node::text("已完成").id(1), Node::edit(2, "", "搜索")]);
        let mut mounted = page.clone();
        assert!(text_written(&mut mounted, 1, "调整中…"));
        assert!(text_written(&mut mounted, 2, "临时"));
        assert!(!text_written(&mut mounted, 3, "错位"));
        assert!(matches!(
            plan(&mounted, &page).unwrap()[..],
            [Op::Child(0, _), Op::Child(1, _)]
        ));
    }
    #[test]
    fn unchanged_draft_is_not_written_when_siblings_change() {
        let a = root(vec![Node::edit(7, "", "search"), Node::list(9, 500000, 60)]);
        let b = root(vec![
            Node::text("new"),
            Node::edit(7, "", "search"),
            Node::list(9, 500001, 60),
        ]);
        let ops = plan(&a, &b).unwrap();
        assert!(
            matches!(&ops[..],[Op::Insert(0,_),Op::Child(2,changes)] if matches!(changes[..],[Op::Set(..)]))
        );
        let c = root(vec![
            Node::text("new"),
            Node::edit(7, "reset", "search"),
            Node::list(9, 500001, 60),
        ]);
        assert!(matches!(plan(&b, &c).unwrap()[..], [Op::Child(1, _)]));
    }
    #[test]
    fn reorder_insert_delete_and_type_change() {
        let item = |k| Node::text("item").key(k);
        let a = root(vec![item(1), item(2), item(3), item(4)]);
        let b = root(vec![item(5), item(3), item(1), Node::space().key(4)]);
        assert!(matches!(
            plan(&a, &b).unwrap()[..],
            [
                Op::Remove(3, _),
                Op::Remove(1, _),
                Op::Insert(0, _),
                Op::Move(2, 1),
                Op::Insert(3, _)
            ]
        ));
    }
    #[test]
    fn duplicate_keys_are_positional_and_scoped_to_siblings() {
        let a = root(vec![Node::text("a").key(1), Node::text("b").key(1)]);
        let b = root(vec![Node::text("b").key(1), Node::text("a").key(1)]);
        assert!(matches!(
            plan(&a, &b).unwrap()[..],
            [Op::Duplicate, Op::Child(0, _), Op::Child(1, _)]
        ));
        let c = root(vec![
            Node::row(vec![Node::text("x").key(1)]),
            Node::row(vec![Node::text("x").key(1)]),
        ]);
        assert!(plan(&c, &c).unwrap().is_empty());
    }
    #[test]
    fn aligned_children_keep_diagnostics_and_recursive_change_order() {
        for count in [2, 8, 9, 64] {
            let rows = (0..count)
                .map(|i| Node::text("same").key(i % (count - 1)))
                .collect();
            let old = root(rows);
            let mut new = old.clone();
            new.children[0].text = "first".into();
            new.children[count - 1].text = "last".into();
            assert!(matches!(
                plan(&old, &new).unwrap().as_slice(),
                [Op::Duplicate, Op::Child(0, first), Op::Child(i, last)]
                    if *i == count - 1
                        && matches!(first.as_slice(), [Op::Set(..)])
                        && matches!(last.as_slice(), [Op::Set(..)])
            ));
        }
        // An explicit key "4" is not the same identity as numeric view ID 4.
        let distinct = root(vec![Node::text("key").key(4), Node::text("id").id(4)]);
        assert!(plan(&distinct, &distinct).unwrap().is_empty());
    }

    #[test]
    fn navigation_does_not_reuse_inputs() {
        let a = Node::column(vec![Node::edit(1, "", "a"), Node::button(2, "go")]);
        let b = Node::column(vec![Node::edit(6, "", "b"), Node::button(7, "back")]);
        assert!(plan(&a, &b).is_none());
        assert!(plan(&a.clone().key("a"), &a.key("b")).is_none());
    }
}

#[cfg(test)]
#[test]
fn positional_control_proof_preserves_original_navigation_heuristic() {
    fn old(a:&Node,b:&Node)->bool {
        fn controls(n:&Node,ids:&mut HashSet<i32>) {
            if n.id>0 {ids.insert(n.id);}
            for child in &n.children {controls(child,ids);}
        }
        if a.key.is_some() {return false;}
        let (mut left,mut right)=(HashSet::new(),HashSet::new());
        controls(a,&mut left);controls(b,&mut right);
        let common=left.intersection(&right).count();
        let shorter=left.len().min(right.len());
        if shorter>0 {
            common*2<shorter || (common<=1 && left.len().max(right.len())>4)
        }else{left.len().max(right.len())>2}
    }

    fn next(seed:&mut u32)->u32 {
        *seed=seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *seed
    }
    fn tree(seed:&mut u32, depth:usize)->Node {
        let id=(next(seed)>>16) as i32%12-3;
        let count=if depth==0 {0}else{(next(seed)>>16) as usize%4};
        Node::column((0..count).map(|_|tree(seed,depth-1)).collect()).id(id)
    }
    let mut seed=0x5432_9876;
    for _ in 0..4096 {
        let a=tree(&mut seed,5);
        let mut b=a.clone();
        fn mutate(n:&mut Node,seed:&mut u32) {
            let kind=(next(seed)>>16)%5;
            if kind==0 {n.id=(next(seed)>>16) as i32%13-3;}
            if kind==1 {n.text.push_str("changed");}
            if kind==2 && n.children.len()>1 {n.children.rotate_left(1);}
            for child in &mut n.children {mutate(child,seed);}
        }
        mutate(&mut b,&mut seed);
        for (x,y) in [(&a,&a),(&a,&b),(&b,&a)] {
            assert_eq!(navigation(x,y),old(x,y));
        }
        let independent=tree(&mut seed,5);
        assert_eq!(navigation(&a,&independent),old(&a,&independent));
        assert!(!navigation(&a.clone().key("same"),&independent));
    }
    let before=Node::column(vec![Node::text("a").id(-1),Node::text("b").id(7)]);
    let after=Node::column(vec![Node::text("c").id(0),Node::text("d").id(7)]);
    assert!(same_control_ids(&before,&after));
    assert!(!navigation(&before,&after));
    let anonymous=Node::column((0..1_000).map(|_|Node::space()).collect());
    assert!(!same_control_ids(&anonymous,&anonymous));
    assert!(!navigation(&anonymous,&anonymous));
    let dense=Node::column((1..=1000).map(|id|Node::space().id(id)).collect());
    assert!(same_control_ids(&dense,&dense));
    let sparse=Node::column((0..1000).map(|i|Node::space().id(if i%100==0 {1} else {0})).collect());
    assert!(!same_control_ids(&sparse,&sparse));
    assert!(!navigation(&sparse,&sparse));
}

#[cfg(test)]
#[test]
fn aligned_ordered_identity_shortcut_keeps_duplicate_diagnostics() {
    let variants = [
        Node::text("anonymous"),
        Node::text("id").id(1),
        Node::text("id").id(2),
        Node::text("key").key("1"),
        Node::text("key").key("2"),
    ];
    let reference = |nodes: &[Node]| {
        let mut seen = HashSet::new();
        nodes.iter().filter_map(identity).any(|id| !seen.insert(id))
    };
    // Length > 8 exercises the monotone and fallback lanes. Anonymous
    // entries are interleaved, and numeric and string identity domains
    // stay distinct even when their written values match.
    for code in 0..5usize.pow(6) {
        let mut code = code;
        let mut nodes = vec![variants[0].clone(); 3];
        for _ in 0..6 {
            nodes.push(variants[code % 5].clone());
            code /= 5;
        }
        assert_eq!(aligned_duplicates(&nodes), reference(&nodes));
    }
    let sorted: Vec<_> = (1..=100).map(|id| Node::text("row").id(id)).collect();
    let mut reverse = sorted.clone();
    reverse.reverse();
    assert!(!aligned_duplicates(&sorted));
    assert!(!aligned_duplicates(&reverse));
    reverse[90] = reverse[7].clone();
    assert!(aligned_duplicates(&reverse));
}


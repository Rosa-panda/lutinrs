//! Declarative reconciliation. All indices refer to the result of preceding
//! operations. No references to JNI objects or live editor values belong here.
#![cfg_attr(not(target_os = "android"), allow(dead_code))]
use super::{Kind, Node, Picture};
use std::collections::{HashMap, HashSet};

/// Use the mounted child path so a recycled row with the same ID cannot
/// intercept the update. Keep the old picture for diffing if upload fails.
pub(crate) fn update_image<E>(
    tree: &mut Node, id: i32, picture: Picture,
    upload: impl FnOnce(&[usize], &Picture) -> Result<(), E>,
) -> Result<(), E> {
    fn find<'a>(n: &'a mut Node, id: i32, path: &mut Vec<usize>) -> Option<&'a mut Kind> {
        if n.id == id {
            return Some(&mut n.kind);
        }
        for (i, child) in n.children.iter_mut().enumerate() {
            path.push(i);
            if let Some(kind) = find(child, id, path) {
                return Some(kind);
            }
            path.pop();
        }
        None
    }

    if id <= 0 { return Ok(()); }
    let mut path = Vec::new();
    let Some(Kind::Image(current)) = find(tree, id, &mut path) else { return Ok(()) };
    if !std::sync::Arc::ptr_eq(&current.pixels, &picture.pixels) {
        upload(&path, &picture)?;
        *current = picture;
    }
    Ok(())
}

/// Imperative writes are acknowledged after JNI succeeds. A later declarative
/// update must compare against what we actually displayed, not a stale value.
fn text_target(n: &Node, id: i32) -> bool {
    id > 0 && n.id == id && matches!(n.kind, Kind::Text | Kind::Edit | Kind::Button)
}

fn write_text(n: &mut Node, text: &str) {
    n.spans.clear();
    n.text.clear();
    n.text.push_str(text);
}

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

// Repeated imperative timer/score/status writes need not rescan a stable
// declaration. Observe a target twice before recording a bounded child
// path. A few frequently updated labels share a tiny per-mount memo; an
// extended run of distinct IDs disables it until the next declaration.
const TEXT_PATH_DEPTH: usize = 16;
const TEXT_MEMO_SLOTS: usize = 4;
const TEXT_MISS_LIMIT: u8 = 16;
const MIN_TEXT_MEMO_NODES: usize = 32;

struct TextPath {
    indices: [u16; TEXT_PATH_DEPTH],
    len: usize,
}

#[derive(Default)]
enum TextWritePath {
    #[default]
    Observe,
    Ready(TextPath),
    Uncached,
}

#[derive(Default)]
struct TextWriteSlot {
    id: i32,
    path: TextWritePath,
}

#[derive(Default)]
pub(crate) struct TextWriteMemo {
    admitted: Option<bool>,
    slots: [TextWriteSlot; TEXT_MEMO_SLOTS],
    next: usize,
    misses: u8,
}

impl TextWriteMemo {
    /// Must be called before replacing the declaration. Imperative text,
    /// count and Canvas updates do not change IDs or child order.
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    pub(crate) fn write(&mut self, tree: &mut Node, id: i32, text: &str) -> bool {
        if id <= 0 { return false; }
        if self.misses >= TEXT_MISS_LIMIT
            || !*self.admitted.get_or_insert_with(|| { let mut remaining = MIN_TEXT_MEMO_NODES; enough_text_nodes(tree, &mut remaining) })
        {
            return text_written(tree, id, text);
        }
        let Some(slot) = self.slots.iter_mut().find(|slot| slot.id == id) else {
            self.slots[self.next] = TextWriteSlot { id, path: TextWritePath::Observe };
            self.next = (self.next + 1) % TEXT_MEMO_SLOTS;
            self.misses += 1;
            return text_written(tree, id, text);
        };
        self.misses = 0;
        match &slot.path {
            TextWritePath::Ready(path) => {
                let target = path.indices[..path.len].iter().try_fold(&mut *tree, |node, &at| node.children.get_mut(at as usize));
                if let Some(target) = target.filter(|n| text_target(n, id)) {
                    write_text(target, text);
                    true
                } else {
                    // Defensive fallback on an unexpected stale path.
                    slot.path = TextWritePath::Uncached;
                    text_written(tree, id, text)
                }
            }
            TextWritePath::Uncached => text_written(tree, id, text),
            TextWritePath::Observe => {
                let mut indices = [0; TEXT_PATH_DEPTH];
                let found = write_text_path(tree, id, text, &mut indices, 0, true);
                slot.path = match found {
                    Some(Some(len)) => TextWritePath::Ready(TextPath { indices, len }),
                    _ => TextWritePath::Uncached,
                };
                found.is_some()
            }
        }
    }
}

// One bounded probe per declaration; a small form is already cheap to
// scan and should not allocate or maintain a path memo.
fn enough_text_nodes(n: &Node, remaining: &mut usize) -> bool {
    *remaining = remaining.saturating_sub(1);
    if n.children.len() >= *remaining { return true; }
    n.children.iter().any(|child| enough_text_nodes(child, remaining))
}

// Some(None) means the first eligible node has an unrepresentable path,
// not that it was absent. Never continue to a later duplicate.
fn write_text_path(
    n: &mut Node, id: i32, text: &str, indices: &mut [u16; TEXT_PATH_DEPTH], depth: usize,
    representable: bool,
) -> Option<Option<usize>> {
    if text_target(n, id) {
        write_text(n, text);
        return Some((depth <= TEXT_PATH_DEPTH && representable).then_some(depth));
    }
    for (at, child) in n.children.iter_mut().enumerate() {
        let at = u16::try_from(at).ok();
        if let (Some(slot), Some(at)) = (indices.get_mut(depth), at) { *slot = at; }
        if let Some(found) = write_text_path(child, id, text, indices, depth + 1, representable && at.is_some()) {
            return Some(found);
        }
    }
    None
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
// Common app-control IDs are small positive integers. A small fixed
// bitmap records these once without hashing/allocating, while uncommon
// large IDs retain the original set semantics. Both halves are disjoint.
#[derive(Default)]
struct ControlIds {
    low: [u64; 16],
    high: HashSet<i32>,
}
impl ControlIds {
    fn insert(&mut self, id: i32) {
        if id > 0 {
            let index = (id - 1) as usize;
            if let Some(word) = self.low.get_mut(index / 64) {
                *word |= 1 << (index % 64);
            } else {
                self.high.insert(id);
            }
        }
    }
    fn len(&self) -> usize {
        self.low.iter().map(|word| word.count_ones() as usize).sum::<usize>() + self.high.len()
    }
    fn common(&self, other: &Self) -> usize {
        self.low.iter().zip(&other.low).map(|(a, b)| (a & b).count_ones() as usize).sum::<usize>()
            + self.high.intersection(&other.high).count()
    }
}

// Old clients often wrap every screen in the same anonymous Scroll/Column.
// Treat a substantially different set of controls as navigation. A stable
// root key opts out, e.g. a wizard updating a form in place.
fn navigation(a: &Node, b: &Node) -> bool {
    fn controls(n: &Node, ids: &mut ControlIds) {
        ids.insert(n.id);
        for child in &n.children {
            controls(child, ids);
        }
    }
    if a.key.is_some() || same_control_ids(a, b) {
        return false;
    }
    let (mut left, mut right) = (ControlIds::default(), ControlIds::default());
    controls(a, &mut left);
    controls(b, &mut right);
    let common = left.common(&right);
    let (left, right) = (left.len(), right.len());
    let shorter = left.min(right);
    if shorter > 0 {
        return common * 2 < shorter || (common <= 1 && left.max(right) > 4);
    }
    left.max(right) > 2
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
                if nodes.len() >= 32 && matches!(previous, Identity::Id(1..=1024))
                    && matches!(id, Identity::Id(1..=1024)) {
                    return unordered_control_duplicates(nodes);
                }
                let mut seen = HashSet::new();
                return nodes.iter().filter_map(identity).any(|id| !seen.insert(id));
            }
        }
    }
    false
}


// Unordered common IDs still need a set, but use the same bounded domain
// as navigation. Keys and outlier IDs retain the original exact identity.
#[cold]
fn unordered_control_duplicates(nodes: &[Node]) -> bool {
    let mut low = [0u64; 16];
    let mut other = HashSet::new();
    nodes.iter().filter_map(identity).any(|id| {
        if let Identity::Id(value @ 1..=1024) = id {
            let index = (value - 1) as usize;
            let word = &mut low[index / 64];
            let bit = 1u64 << (index % 64);
            let duplicate = *word & bit != 0;
            *word |= bit;
            duplicate
        } else {
            !other.insert(id)
        }
    })
}

// Once selected children are moved into the finished prefix, the remaining
// old indices stay in their original sorted order. A Fenwick prefix sum
// over those indices gives exactly the old position/rotation offset.
struct RemainingRanks {
    counts: Vec<usize>,
}
impl RemainingRanks {
    fn new(len: usize) -> Self {
        // Every entry starts present; each Fenwick node holds its low-bit span.
        Self { counts: (1..=len).map(usize::isolate_lowest_one).collect() }
    }

    fn take(&mut self, position: usize) -> usize {
        let mut offset = 0;
        let mut i = position;
        while i != 0 {
            offset += self.counts[i - 1];
            i &= i - 1;
        }
        let mut i = position + 1;
        while i <= self.counts.len() {
            self.counts[i - 1] -= 1;
            i += i.isolate_lowest_one();
        }
        offset
    }
}

// Cold continuation after the direct loop has already done several
// list-lengths of position searches/rotations. The unprocessed suffix is
// sorted, because moving an element to the front never reorders the rest.
#[cold]
#[inline(never)]
fn finish_ranked_reorder<'a>(
    a: &'a [Node],
    b: &'a [Node],
    remaining: &[usize],
    sources: impl Iterator<Item = (usize, Option<usize>)>,
    ops: &mut Vec<Op<'a>>,
) {
    let mut ranks = RemainingRanks::new(remaining.len());
    for (i, src) in sources {
        let Some(j) = src else {
            ops.push(Op::Insert(i, &b[i]));
            continue;
        };
        let position = remaining.binary_search(&j).unwrap();
        let offset = ranks.take(position);
        if offset != 0 {
            ops.push(Op::Move(i + offset, i));
        }
        let nested = diff(&a[j], &b[i]);
        if !nested.is_empty() {
            ops.push(Op::Child(i, nested));
        }
    }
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
    let mut movement = 0usize;
    let budget = live.len().saturating_mul(4);
    let mut pending = sources.into_iter().enumerate();
    for (i, src) in pending.by_ref() {
        let Some(j) = src else {
            ops.push(Op::Insert(i, &b[i]));
            continue;
        };
        let activate = if live[cursor] != j {
            let offset = live[cursor..].iter().position(|&v| v == j).unwrap();
            live[cursor..=cursor + offset].rotate_right(1);
            ops.push(Op::Move(i + offset, i));
            movement = movement.saturating_add(offset);
            movement > budget && live.len() - cursor > 64
        } else {
            false
        };
        cursor += 1;
        let nested = diff(&a[j], &b[i]);
        if !nested.is_empty() {
            ops.push(Op::Child(i, nested));
        }
        if activate {
            break;
        }
    }
    // If the direct loop activated the rank path, its last iteration always
    // leaves at least 64 kept children. Otherwise the iterator is exhausted.
    if cursor < live.len() {
        finish_ranked_reorder(a, b, &live[cursor..], pending, &mut ops);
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
    fn image_update_commits_only_a_successful_upload_to_the_mounted_image() {
        let first = Picture::from_rgba(1, 1, vec![0; 4]).unwrap();
        let next = Picture::from_rgba(2, 1, vec![255; 8]).unwrap();
        let page = |pic| root(vec![
            Node::app_icon("app").id(1),
            Node::row(vec![Node::image(pic).id(2), Node::text("label").id(3)]),
        ]);
        let original = page(first);
        let mut mounted = original.clone();
        for id in [-1, 0, 1, 3, 4] {
            update_image::<()>(&mut mounted, id, next.clone(), |_, _| panic!("wrong target")).unwrap();
        }
        let failed = update_image(&mut mounted, 2, next.clone(), |_, _| Err("upload"));
        assert_eq!(failed, Err("upload"));
        assert!(plan(&mounted, &original).unwrap().is_empty());

        update_image(&mut mounted, 2, next.clone(), |path, picture| {
            assert_eq!(path, [1, 0]);
            assert!(std::sync::Arc::ptr_eq(&picture.pixels, &next.pixels));
            Ok::<_, ()>(())
        }).unwrap();
        update_image::<()>(&mut mounted, 2, next.clone(), |_, _| panic!("duplicate upload")).unwrap();
        assert!(plan(&mounted, &page(next)).unwrap().is_empty());
        assert!(matches!(plan(&mounted, &original).unwrap()[..], [Op::Child(1, _)]));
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
    fn remaining_sibling_ranks_preserve_rotation_offsets() {
        let mut seed = 0x729a_b187_u32;
        for count in [0, 1, 8, 63, 64, 65, 128, 256, 1024] {
            let initial: Vec<_> = (0..count).map(|i| i * 3 + 1).collect();
            for mode in 0..12 {
                let mut target = initial.clone();
                match mode {
                    0 => {}
                    1 => target.reverse(),
                    2 if count > 0 => target.rotate_left(1),
                    3 => {
                        for pair in target.as_chunks_mut::<2>().0 { pair.swap(0, 1); }
                    }
                    _ => {
                        for i in (1..target.len()).rev() {
                            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                            target.swap(i, (seed as usize) % (i + 1));
                        }
                    }
                }
                let mut expected = initial.clone();
                let mut ranks = RemainingRanks::new(initial.len());
                for source in target {
                    let rank = expected.iter().position(|&v| v == source).unwrap();
                    expected.remove(rank);
                    let position = initial.binary_search(&source).unwrap();
                    assert_eq!(ranks.take(position), rank, "count {count}, mode {mode}");
                }
            }
        }
    }

    #[test]
    fn large_mixed_sibling_reorder_preserves_remove_insert_move_and_set_order() {
        let old = root((0..512).map(|i| Node::text("old").key(i)).collect());
        let mut desired: Vec<_> = (0..512).rev().filter(|i| i % 7 != 0).map(Some).collect();
        for i in (0..desired.len()).step_by(11).rev() { desired.insert(i, None); }
        let new = root(desired.iter().enumerate().map(|(i, source)| {
            match source {
                Some(j) => Node::text(if j % 17 == 0 { "changed" } else { "old" }).key(j),
                None => Node::text("new").key(1_000 + i),
            }
        }).collect());
        let mut expected = Vec::new();
        for j in (0..512).rev() {
            if j % 7 == 0 { expected.push((0, j, 0)); }
        }
        let mut live: Vec<_> = (0..512).filter(|j| j % 7 != 0).collect();
        for (i, source) in desired.into_iter().enumerate() {
            if let Some(j) = source {
                let offset = live.iter().position(|&v| v == j).unwrap();
                live.remove(offset);
                if offset != 0 { expected.push((2, i + offset, i)); }
                if j % 17 == 0 { expected.push((3, i, 0)); }
            } else {
                expected.push((1, i, 0));
            }
        }
        let actual: Vec<_> = plan(&old, &new).unwrap().iter().map(|op| match op {
            Op::Remove(i, _) => (0, *i, 0),
            Op::Insert(i, _) => (1, *i, 0),
            Op::Move(from, to) => (2, *from, *to),
            Op::Child(i, nested) if matches!(nested.as_slice(), [Op::Set(..)]) => (3, *i, 0),
            other => panic!("unexpected operation {other:?}"),
        }).collect();
        assert_eq!(actual, expected);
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
fn small_control_bitmap_and_large_ids_keep_exact_set_semantics() {
    let controls = |ids: &[i32]| {
        let mut result = ControlIds::default();
        for &id in ids { result.insert(id); }
        result
    };
    let set = |ids: &[i32]| ids.iter().copied().filter(|&id| id > 0).collect::<HashSet<_>>();
    let mut seed = 0u64;
    for case in 0..2048 {
        let mut next = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            match seed % 8 {
                0 => i32::MAX,
                1 => i32::MIN,
                2 => 0,
                _ => ((seed >> 32) % 2050) as i32 - 2,
            }
        };
        let a: Vec<_> = (0..case % 257).map(|_| next()).collect();
        let b: Vec<_> = (0..case % 113).map(|_| next()).collect();
        let (la, lb) = (controls(&a), controls(&b));
        let (ra, rb) = (set(&a), set(&b));
        assert_eq!((la.len(), lb.len(), la.common(&lb)), (ra.len(), rb.len(), ra.intersection(&rb).count()));
    }
    let a = [1, 63, 64, 65, 1023, 1024, 1025, i32::MAX, 1024, 1, 0, -1];
    let b = [1, 64, 1024, 1025, i32::MAX, 1025, -1];
    assert_eq!(controls(&a).len(), 8);
    assert_eq!(controls(&a).common(&controls(&b)), 5);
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

#[cfg(test)]
#[test]
fn text_write_memo_matches_first_eligible_node_and_invalidates_on_remount() {
    let mut tree = Node::column(vec![
        Node::row(vec![Node::text("unrelated"), Node::rich([crate::ui::Span::new("first")]).id(7)]),
        Node::text("second").id(7),
        Node::button(9, "button"),
    ]);
    let mut memo = TextWriteMemo::default();
    let mut old = tree.clone();
    for (id,text) in [(7,"one"),(7,"two"),(7,"three"),(9,"four"),(7,"five"),(7,"six"),(42,"missing"),(42,"missing"),(42,"missing")] {
        assert_eq!(memo.write(&mut tree,id,text),text_written(&mut old,id,text));
        assert!(diff(&tree,&old).is_empty());
    }
    assert_eq!(tree.children[0].children[1].text, "six");
    assert_eq!(tree.children[1].text, "second");

    // A new declaration has an earlier matching ID and different structure.
    tree = Node::column(vec![Node::text("new first").id(7), tree]);
    old = tree.clone();
    memo.clear();
    for text in ["new one","new two","new three"] {
        assert_eq!(memo.write(&mut tree,7,text),text_written(&mut old,7,text));
        assert!(diff(&tree,&old).is_empty());
    }
    assert_eq!(tree.children[0].text,"new three");

    let mut deep = Node::text("deep first").id(7);
    for _ in 0..40 { deep = Node::column(vec![deep]); }
    tree = Node::column(vec![deep, Node::text("shallow duplicate").id(7)]);
    memo.clear();
    old = tree.clone();
    for text in ["deep one","deep two","deep three"] {
        assert_eq!(memo.write(&mut tree,7,text),text_written(&mut old,7,text));
        assert!(diff(&tree,&old).is_empty());
    }
    assert!(memo.slots.iter().any(|slot|slot.id==7 && matches!(slot.path, TextWritePath::Uncached)));
    assert_eq!(tree.children[1].text,"shallow duplicate");
}

#[cfg(test)]
#[test]
fn text_memo_keeps_four_hot_labels_and_backs_off_after_churn() {
    let mut small=Node::column((1..=8).map(|id|Node::text("-").id(id)).collect());
    let mut small_memo=TextWriteMemo::default();
    for _ in 0..3 { assert!(small_memo.write(&mut small,8,"small")); }
    assert_eq!(small_memo.admitted,Some(false));
    assert!(small_memo.slots.iter().all(|slot|slot.id==0));

    let mut root=Node::column((1..=64).map(|id|Node::text("-").id(id)).collect());
    let mut memo=TextWriteMemo::default();
    for _ in 0..3 {
        for id in [61,62,63,64] { assert!(memo.write(&mut root,id,"hot")); }
    }
    assert!(memo.slots.iter().all(|slot|matches!(slot.path,TextWritePath::Ready(_))));
    for id in 1..=32 { assert!(memo.write(&mut root,id,"moving")); }
    assert_eq!(memo.misses,TEXT_MISS_LIMIT);
    for _ in 0..3 { assert!(memo.write(&mut root,64,"fallback")); }
    assert_eq!(root.children[63].text,"fallback");
    memo.clear();
    for _ in 0..3 { assert!(memo.write(&mut root,64,"cached again")); }
    assert!(memo.slots.iter().any(|slot|slot.id==64 && matches!(slot.path,TextWritePath::Ready(_))));
}


// This is a sibling identity check, not a control-ID assignment. Keys,
// positive IDs and anonymous declarations keep the old disjoint semantics.
#[cfg(test)]
#[test]
fn unordered_common_control_ids_keep_the_exact_duplicate_diagnostic() {
    let expected = |nodes: &[Node]| {
        let mut seen = HashSet::new();
        nodes.iter().filter_map(identity).any(|id| !seen.insert(id))
    };
    let mut seed = 7u32;
    for size in [8usize, 31, 32, 33, 64, 128, 256, 1024, 1300] {
        for scenario in 0..8 {
            let mut nodes: Vec<_> = (0..size).map(|i| {
                let id = i as i32 + 1;
                match scenario {
                    0 | 1 => Node::text("row").id(id),
                    2 => Node::text("row").id(id + 1024),
                    3 => Node::text("row").key(id),
                    4 => if i % 3 == 0 { Node::text("row").key(id) } else { Node::text("row").id(id) },
                    5 => if i % 3 == 0 { Node::space() } else { Node::text("row").id(id) },
                    6 => Node::text("row").id(if i % 4 == 0 { id + 4096 } else { id }),
                    _ => Node::text("row").id(if i % 3 == 0 { 1 } else { id }),
                }
            }).collect();
            for _ in 0..7 {
                for i in (1..nodes.len()).rev() {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    nodes.swap(i, seed as usize % (i + 1));
                }
                assert_eq!(aligned_duplicates(&nodes), expected(&nodes));
                if scenario == 1 {
                    let last = nodes.len() - 1;
                    nodes[last] = nodes[0].clone();
                    assert_eq!(aligned_duplicates(&nodes), expected(&nodes));
                }
            }
        }
    }
}

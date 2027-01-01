//! A screen as text for a debugging client, and which control the client means.
#![cfg_attr(not(target_os = "android"), allow(dead_code))]
use super::{Id, Kind, Node};
use std::fmt::Write;

/// Longer texts are cut in the outline; ask for the field itself to get all of it.
const LONG: usize = 600;

/// `name`, `name:index` or the plain number, the same in every run.
pub(crate) fn name(id: i32) -> String {
    match Id::from_raw(id) {
        Some(Id { name, index: 0 }) => name.into(),
        Some(Id { name, index }) => format!("{name}:{index}"),
        None => id.to_string(),
    }
}
pub(crate) fn clickable(n: &Node) -> bool {
    n.id > 0
        && matches!(
            n.kind,
            Kind::Button | Kind::Row | Kind::Column | Kind::Switch(_) | Kind::Canvas(_) | Kind::AppIcon(_) | Kind::Image(_)
        )
}
fn actionable(n: &Node) -> bool {
    clickable(n) || n.row_action > 0 || matches!(n.kind, Kind::Edit | Kind::List { .. })
}
fn quoted(text: &str) -> String {
    match text.char_indices().nth(LONG) {
        Some((at, _)) => format!("{:?}… ({} bytes)", &text[..at], text.len()),
        None => format!("{text:?}"),
    }
}
/// Its own texts, without those of controls inside it.
fn texts<'a>(n: &'a Node, out: &mut Vec<&'a str>) {
    for text in [&n.description, &n.text] {
        if !text.is_empty() && !out.contains(&text.as_str()) {
            out.push(text);
        }
    }
    if n.children.len() >= 256 && likely_distinct_labels(&n.children) {
        return wide_children(&n.children, out);
    }
    n.children.iter().filter(|c| !actionable(c)).for_each(|c| texts(c, out));
}

// Only opt into the wide path when the first few direct labels are
// distinct. Repeated labels and wrapper-only trees keep the old loop.
fn likely_distinct_labels(children: &[Node]) -> bool {
    let [a, b, c, d, ..] = children else { return false; };
    let (a, b, c, d) = (a.text.as_str(), b.text.as_str(), c.text.as_str(), d.text.as_str());
    !a.is_empty() && !b.is_empty() && !c.is_empty() && !d.is_empty()
        && a != b && a != c && a != d && b != c && b != d && c != d
}

#[cold]
fn wide_children<'a>(children: &'a [Node], out: &mut Vec<&'a str>) {
    fn indexed<'a>(n: &'a Node, out: &mut Vec<&'a str>, seen: &mut std::collections::HashSet<&'a str>) {
        for text in [&n.description, &n.text] {
            if !text.is_empty() && seen.insert(text.as_str()) {
                out.push(text);
            }
        }
        n.children.iter().filter(|c| !actionable(c)).for_each(|c| indexed(c, out, seen));
    }
    // Stay linear until there are enough distinct labels and enough
    // remaining children to amortize building a temporary hash index.
    let mut children = children.iter();
    while children.len() >= 64 && out.len() < 64 {
        let child = children.next().expect("at least 64 children");
        if !actionable(child) { texts(child, out); }
    }
    if children.len() < 64 {
        children.filter(|c| !actionable(c)).for_each(|c| texts(c, out));
    } else {
        let mut seen = out.iter().copied().collect();
        children.filter(|c| !actionable(c)).for_each(|c| indexed(c, out, &mut seen));
    }
}
fn quoted_label(n: &Node) -> String {
    let mut parts = Vec::new();
    texts(n, &mut parts);
    if let [one] = parts.as_slice() {
        return quoted(one);
    }
    let bytes = parts.iter().map(|text| text.len()).sum::<usize>()
        + parts.len().saturating_sub(1) * 3;
    if bytes <= LONG {
        return quoted(&parts.join(" | "));
    }
    // The outline never prints more than LONG Unicode scalars. Keep
    // only that exact joined prefix, but still report its full byte count.
    let mut prefix = String::with_capacity(bytes.min(LONG * 4));
    let mut left = LONG;
    let append = |part: &str, prefix: &mut String, left: &mut usize| {
        if let Some((end, _)) = part.char_indices().nth(*left) {
            prefix.push_str(&part[..end]);
            *left = 0;
        } else {
            prefix.push_str(part);
            *left -= part.chars().count();
        }
    };
    for (i, part) in parts.into_iter().enumerate() {
        if left == 0 { break; }
        if i != 0 { append(" | ", &mut prefix, &mut left); }
        if left != 0 { append(part, &mut prefix, &mut left); }
    }
    if prefix.len() < bytes {
        format!("{prefix:?}… ({bytes} bytes)")
    } else {
        format!("{prefix:?}")
    }
}
fn nested<'a>(n: &'a Node, out: &mut Vec<&'a Node>) {
    for child in &n.children {
        if actionable(child) {
            out.push(child);
        }
        nested(child, out);
    }
}
/// Every control on the page, in reading order. The root itself counts too.
pub(crate) fn controls(root: &Node) -> Vec<&Node> {
    let mut out = Vec::new();
    if actionable(root) {
        out.push(root);
    }
    nested(root, &mut out);
    out
}

/// One list row: `label`, then the actions of its own as `[action "label"]`.
pub(crate) fn row(n: &Node) -> String {
    let mut out = quoted_label(n);
    for action in controls(n).into_iter().filter(|c| c.row_action > 0) {
        let _ = write!(out, " [{} {}]", name(action.row_action), quoted_label(action));
    }
    out
}

/// `value` returns what an editor holds now; `list` appends the rows of a list.
pub(crate) fn screen(root: &Node, value: &dyn Fn(i32) -> Option<String>, list: &dyn Fn(&Node, &mut String)) -> String {
    let mut out = String::new();
    if let Some(key) = &root.key {
        let _ = writeln!(out, "page {key:?}");
    }
    describe(root, false, value, list, &mut out);
    out
}
fn describe(n: &Node, own: bool, value: &dyn Fn(i32) -> Option<String>, list: &dyn Fn(&Node, &mut String), out: &mut String) {
    let children = || n.children.iter().filter(|child| !own || !actionable(child));
    let mut flags = String::new();
    for (on, flag) in [
        (!n.enabled, " disabled"),
        (n.selected, " selected"),
        (n.long_click, " hold"),
        (n.draggable, " drag"),
        (n.pointer, " pointer"),
    ] {
        if on {
            flags.push_str(flag);
        }
    }
    if clickable(n) {
        let kind = match n.kind {
            Kind::Switch(true) => "switch on",
            Kind::Switch(false) => "switch off",
            Kind::Button => "button",
            Kind::Canvas(_) => "canvas",
            _ => "item",
        };
        let _ = writeln!(out, "{kind} {}{flags} {}", name(n.id), quoted_label(n));
        let mut controls = Vec::new();
        inner(n, &mut controls);
        controls.into_iter().for_each(|child| describe_own(child, value, list, out));
        return;
    }
    match &n.kind {
        Kind::Edit => {
            let live = value(n.id);
            let text = live.as_deref().unwrap_or(n.text.as_str());
            let _ = write!(out, "edit {}{flags} {}", name(n.id), quoted(text));
            if !n.hint.is_empty() {
                let _ = write!(out, " hint {}", quoted(&n.hint));
            }
            if n.search_action > 0 {
                let _ = write!(out, " submits {}", name(n.search_action));
            }
            out.push('\n');
        }
        Kind::List { count, .. } => {
            let _ = writeln!(out, "list {} with {count} rows", name(n.id));
            if own && n.children.iter().any(actionable) {
                // The private list callback previously received this
                // filtered Node. Keep that exact data contract.
                let alone = Node { children: children().cloned().collect(), ..n.clone() };
                list(&alone, out);
            } else {
                list(n, out);
            }
        }
        _ => {
            for text in [&n.description, &n.text] {
                if !text.is_empty() {
                    let _ = writeln!(out, "{}", quoted(text));
                }
            }
            children().for_each(|c| describe(c, false, value, list, out));
        }
    }
}
/// The controls inside control `n` that describing `n` itself leaves out, in
/// reading order, each once. A clickable control describes what is inside it
/// itself, so the walk stops there; edits and lists show none of their
/// controls, so it goes on into them. Other controls (a row action on a text)
/// print their plain children in full, so only their own controls are added.
fn inner<'a>(n: &'a Node, out: &mut Vec<&'a Node>) {
    let plain = !clickable(n) && !matches!(n.kind, Kind::Edit | Kind::List { .. });
    walk(n, !plain, out);
}
fn walk<'a>(n: &'a Node, through_plain: bool, out: &mut Vec<&'a Node>) {
    for child in &n.children {
        if actionable(child) {
            out.push(child);
            if !clickable(child) {
                inner(child, out);
            }
        } else if through_plain {
            walk(child, true, out);
        }
    }
}
/// A control inside a clickable row; what is inside it comes on its own.
fn describe_own(n: &Node, value: &dyn Fn(i32) -> Option<String>, list: &dyn Fn(&Node, &mut String), out: &mut String) {
    out.push_str("  ");
    // Restrict only this control's direct children, just as the former
    // cloned Node did. Descendants retain their original structure;
    // describing text must not duplicate whole subtrees or canvas data.
    describe(n, true, value, list, out);
}

/// The control called `wanted`: by name or number first, then by what it says.
/// `accept` narrows it down to controls the operation applies to.
pub(crate) fn find<'a>(root: &'a Node, wanted: &str, accept: &dyn Fn(&Node) -> bool) -> Result<Option<&'a Node>, String> {
    // Nothing named: an empty hint or label must not count as a match.
    if wanted.is_empty() {
        return Ok(None);
    }
    let all: Vec<&Node> = controls(root).into_iter().filter(|n| n.row_action == 0 && accept(n)).collect();
    if let Some(found) = all.iter().find(|n| n.id > 0 && name(n.id) == wanted) {
        return Ok(Some(found));
    }
    let says = |n: &Node, test: &dyn Fn(&str) -> bool| {
        let mut own = Vec::new();
        texts(n, &mut own);
        if !n.hint.is_empty() {
            own.push(&n.hint);
        }
        own.into_iter().any(test)
    };
    let mut found: Vec<&Node> = all.iter().copied().filter(|n| says(n, &|t| t == wanted)).collect();
    if found.is_empty() {
        found = all.iter().copied().filter(|n| says(n, &|t| t.contains(wanted))).collect();
    }
    match found[..] {
        [] => Ok(None),
        [one] => Ok(Some(one)),
        _ => {
            let names: Vec<String> = found.iter().map(|n| format!("{} {}", name(n.id), quoted_label(n))).collect();
            Err(format!("Several controls say {wanted:?}. Use one of these names: {}", names.join(", ")))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexed_label_texts_preserve_first_order_and_nested_control_boundaries() {
        fn old<'a>(n: &'a Node, out: &mut Vec<&'a str>) {
            for text in [&n.description, &n.text] {
                if !text.is_empty() && !out.contains(&text.as_str()) { out.push(text); }
            }
            n.children.iter().filter(|c| !actionable(c)).for_each(|c| old(c, out));
        }
        for size in [0, 1, 15, 16, 17, 32, 63, 64, 65, 128, 255, 256, 257, 1024] {
            for repeat in [1, 8, 17, 64, 65, 1024] {
                let flat = Node::row((0..size).map(|i| Node::text(format!("label 中😀 {}", i % repeat))).collect());
                let n = Node::row((0..size).map(|i| Node::column(vec![
                    Node::text(format!("label 中😀 {}", i % repeat)),
                    Node::text(format!("detail {}", (size-i) % repeat)),
                    Node::button(1, "not included"),
                ])).collect());
                for n in [&n, &flat] {
                    let mut expected = Vec::new();
                    let mut got = Vec::new();
                    old(n, &mut expected);
                    texts(n, &mut got);
                    assert_eq!(got, expected);
                    assert_eq!(quoted_label(n), quoted(&expected.join(" | ")));
                }
            }
        }
    }

    const SAVE: Id = Id::new("outline.save");
    const CELL: Id = Id::new("outline.cell");
    const HOST: Id = Id::new("outline.host");

    #[test]
    fn quoted_labels_preserve_joined_prefix_at_unicode_and_separator_edges() {
        for first in ["a", "中", "😀", "a\n"] {
            for n in [0, 1, 298, 299, 300, 597, 598, 599, 600, 601, 800] {
                let text = first.repeat(n);
                let row = Node::row(vec![Node::text(text.clone()), Node::text(text),
                    Node::text("中😀|\n".repeat(900)), Node::button(123, "excluded")]);
                let mut parts = Vec::new();
                texts(&row, &mut parts);
                assert_eq!(quoted_label(&row), quoted(&parts.join(" | ")));
            }
        }
    }

    #[test]
    fn nested_controls_keep_original_outline_order_and_list_callback_view() {
        let mut list = Node::list(12, 3, 40);
        list.children = vec![Node::button(13, "list button"), Node::text("list note")];
        let node = Node::column(vec![Node::row(vec![
            Node::text("row"), Node::button(11, "go"), list,
            Node::column(vec![Node::button(14, "deeper")]),
        ]).id(10)]).id(9);
        let printed = screen(&node, &|_| None, &|n, out| {
            let _ = writeln!(out, "  children={:?}", n.children.iter().map(|c| c.id).collect::<Vec<_>>());
        });
        // Each control once, in reading order.
        assert_eq!(printed, concat!(
            "item 9 \"\"\n", "  item 10 \"row\"\n", "  button 11 \"go\"\n",
            "  list 12 with 3 rows\n", "  children=[0]\n",
            "  button 13 \"list button\"\n", "  button 14 \"deeper\"\n",
        ));
        let editor = Node::edit(15, "中".repeat(800), "hint");
        let expected = format!("edit 15 \"{}\"… (2400 bytes) hint \"hint\"\n", "中".repeat(600));
        assert_eq!(screen(&editor, &|_| None, &|_, _| {}), expected);
        assert_eq!(screen(&editor, &|_| Some("live".into()), &|_, _| {}), "edit 15 \"live\" hint \"hint\"\n");
    }

    #[test]
    fn deeply_nested_controls_are_listed_once() {
        // Clickable inside clickable, an edit and a plain wrapper in between.
        let mut node = Node::column(vec![Node::button(30, "deepest"), Node::edit(31, "", "note")]).id(29);
        for id in (21..29).rev() {
            node = Node::column(vec![Node::text(format!("level {id}")), Node::row(vec![node])]).id(id);
        }
        let printed = screen(&node, &|_| None, &|_, _| {});
        for id in 21..32 {
            let lines = printed.lines().filter(|l| l.trim_start().split(' ').nth(1) == Some(&id.to_string())).count();
            assert_eq!(lines, 1, "{id} in\n{printed}");
        }
        let order: Vec<&str> = printed.lines().map(|l| l.trim_start().split(' ').nth(1).unwrap_or("")).collect();
        assert_eq!(order, (21..32).map(|i| i.to_string()).collect::<Vec<_>>());
        // A row action on plain text keeps its own controls and plain children once.
        let mut action = Node::column(vec![Node::text("inside"), Node::button(41, "act")]).row_action(SAVE);
        action.text = "label".into();
        let printed = screen(&Node::row(vec![action]).id(40), &|_| None, &|_, _| {});
        assert_eq!(printed.matches("button 41").count(), 1, "{printed}");
        assert_eq!(printed.matches("\"inside\"").count(), 1, "{printed}");
    }

    #[test]
    fn controls_are_named_and_found() {
        let open = Node::row(vec![Node::text("Port"), Node::text("443"), Node::switch(CELL.at(2), true).description("Enabled")]).id(CELL);
        let page = Node::column(vec![
            Node::text("Rules"),
            open,
            Node::edit(HOST, "", "Domain").search_action(SAVE),
            Node::button(SAVE, "Save rule").enabled(false),
        ])
        .key("rules");
        let text = screen(&page, &|id| (id == HOST.raw()).then(|| "a.test".into()), &|_, _| {});
        assert_eq!(
            text,
            "page \"rules\"\n\"Rules\"\nitem outline.cell \"Port | 443\"\n  switch on outline.cell:2 \"Enabled\"\n\
             edit outline.host \"a.test\" hint \"Domain\" submits outline.save\nbutton outline.save disabled \"Save rule\"\n"
        );
        let id = |wanted: &str| find(&page, wanted, &clickable).map(|n| n.map(|n| n.id));
        assert_eq!(id("outline.cell:2"), Ok(Some(CELL.at(2).raw())));
        assert_eq!(id("443"), Ok(Some(CELL.raw())));
        assert_eq!(id("Save"), Ok(Some(SAVE.raw())));
        assert_eq!(id("nothing"), Ok(None));
        // An empty target names nothing, though most controls have an empty hint.
        let lone = Node::column(vec![Node::button(SAVE, "Save rule")]);
        assert_eq!(find(&lone, "", &clickable).map(|n| n.map(|n| n.id)), Ok(None));
        assert_eq!(find(&page, "", &|_| true).map(|n| n.map(|n| n.id)), Ok(None));
        assert!(id("e").unwrap_err().contains("outline.save"));
        let row_node = Node::row(vec![Node::text("GET /"), Node::text("copy").row_action(SAVE)]);
        assert_eq!(row(&row_node), "\"GET /\" [outline.save \"copy\"]");
    }
}

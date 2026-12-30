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
    n.children.iter().filter(|c| !actionable(c)).for_each(|c| texts(c, out));
}
fn label(n: &Node) -> String {
    let mut out = Vec::new();
    texts(n, &mut out);
    out.join(" | ")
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
    let mut out = quoted(&label(n));
    for action in controls(n).into_iter().filter(|c| c.row_action > 0) {
        let _ = write!(out, " [{} {}]", name(action.row_action), quoted(&label(action)));
    }
    out
}

/// `value` returns what an editor holds now; `list` appends the rows of a list.
pub(crate) fn screen(root: &Node, value: &dyn Fn(i32) -> Option<String>, list: &dyn Fn(&Node, &mut String)) -> String {
    let mut out = String::new();
    if let Some(key) = &root.key {
        let _ = writeln!(out, "page {key:?}");
    }
    describe(root, value, list, &mut out);
    out
}
fn describe(n: &Node, value: &dyn Fn(i32) -> Option<String>, list: &dyn Fn(&Node, &mut String), out: &mut String) {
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
        let _ = writeln!(out, "{kind} {}{flags} {}", name(n.id), quoted(&label(n)));
        let mut inner = Vec::new();
        nested(n, &mut inner);
        inner.into_iter().for_each(|child| describe_own(child, value, list, out));
        return;
    }
    match &n.kind {
        Kind::Edit => {
            let text = value(n.id).unwrap_or_else(|| n.text.clone());
            let _ = write!(out, "edit {}{flags} {}", name(n.id), quoted(&text));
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
            list(n, out);
        }
        _ => {
            for text in [&n.description, &n.text] {
                if !text.is_empty() {
                    let _ = writeln!(out, "{}", quoted(text));
                }
            }
            n.children.iter().for_each(|c| describe(c, value, list, out));
        }
    }
}
/// A control inside a clickable row; what is inside it comes on its own.
fn describe_own(n: &Node, value: &dyn Fn(i32) -> Option<String>, list: &dyn Fn(&Node, &mut String), out: &mut String) {
    let alone = Node { children: n.children.iter().filter(|c| !actionable(c)).cloned().collect(), ..n.clone() };
    out.push_str("  ");
    describe(&alone, value, list, out);
}

/// The control called `wanted`: by name or number first, then by what it says.
/// `accept` narrows it down to controls the operation applies to.
pub(crate) fn find<'a>(root: &'a Node, wanted: &str, accept: &dyn Fn(&Node) -> bool) -> Result<Option<&'a Node>, String> {
    let all: Vec<&Node> = controls(root).into_iter().filter(|n| n.row_action == 0 && accept(n)).collect();
    if let Some(found) = all.iter().find(|n| n.id > 0 && name(n.id) == wanted) {
        return Ok(Some(found));
    }
    let says = |n: &Node, test: &dyn Fn(&str) -> bool| {
        let mut own = Vec::new();
        texts(n, &mut own);
        own.push(&n.hint);
        own.into_iter().any(test)
    };
    let mut found: Vec<&Node> = all.iter().copied().filter(|n| says(n, &|t| t == wanted)).collect();
    if found.is_empty() && !wanted.is_empty() {
        found = all.iter().copied().filter(|n| says(n, &|t| t.contains(wanted))).collect();
    }
    match found[..] {
        [] => Ok(None),
        [one] => Ok(Some(one)),
        _ => {
            let names: Vec<String> = found.iter().map(|n| format!("{} {}", name(n.id), quoted(&label(n)))).collect();
            Err(format!("Several controls say {wanted:?}. Use one of these names: {}", names.join(", ")))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAVE: Id = Id::new("outline.save");
    const CELL: Id = Id::new("outline.cell");
    const HOST: Id = Id::new("outline.host");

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
        assert!(id("e").unwrap_err().contains("outline.save"));
        let row_node = Node::row(vec![Node::text("GET /"), Node::text("copy").row_action(SAVE)]);
        assert_eq!(row(&row_node), "\"GET /\" [outline.save \"copy\"]");
    }
}

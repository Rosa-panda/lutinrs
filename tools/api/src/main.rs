//! `cargo api`: find a public LutinRS item by purpose or name. Reads the
//! source on every run, so there is no generated catalogue to go stale.
#![forbid(unsafe_code)]
mod index;
mod search;

use clap::Parser;

use index::{compact, short, Index, Item, Kind, CRATE};
use search::first_sentence;
use std::{fmt::Write, fs, path::{Path, PathBuf}, process::ExitCode};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Find LutinRS items: `cargo api record audio`, `cargo api ui::Ui::open_document`,
/// several at once: `cargo api pick photos, ui::Ui::toast, UiError`
#[derive(Parser)]
#[command(name = "cargo api", version)]
struct Cli {
    /// What you want to do, in English, or an item name; empty for the modules.
    /// Separate several lookups with commas, or list item names
    /// (`ui::Ui::toast UiError "pick a file"`): one run answers them all.
    query: Vec<String>,
    /// Most results to print for a purpose [default: 8, or 4 each when several lookups run together]
    #[arg(short = 'n', long)]
    limit: Option<usize>,
    /// Every public item, for piping into grep
    #[arg(long)]
    all: bool,
    /// LutinRS checkout to read. Defaults to Cargo's selected checkout, or the build checkout when run directly.
    #[arg(long)]
    library: Option<PathBuf>,
}

fn default_library() -> PathBuf {
    // `cargo run` knows this checkout even when a shared build directory
    // supplies another worktree's binary. Ignore unrelated Cargo callers.
    let tool = std::env::var_os("CARGO_MANIFEST_DIR").map(PathBuf::from)
        .filter(|dir| {
            dir.is_absolute() && dir.ends_with("tools/api")
                && std::env::var("CARGO_PKG_NAME").as_deref() == Ok(env!("CARGO_PKG_NAME"))
        })
        .unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into());
    tool.ancestors().nth(2).unwrap_or(&tool).to_owned()
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let library = cli.library.unwrap_or_else(default_library);
    match run(&library, &cli.query, cli.limit.map(|n| n.max(1)), cli.all) {
        Ok(text) => {
            // A closed pipe (`| head`) is not an error.
            let _ = std::io::Write::write_all(&mut std::io::stdout().lock(), text.as_bytes());
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("cargo api: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(library: &Path, query: &[String], limit: Option<usize>, all: bool) -> Result<String> {
    let index = Index::load(library)?;
    if !index.unreadable.is_empty() {
        eprintln!("note: skipped {}: missing or not valid Rust right now", index.unreadable.join(", "));
    }
    if all {
        let mut lines: Vec<String> = index.public().map(|(_, i)| line(i)).collect();
        lines.sort();
        return Ok(lines.join("\n") + "\n");
    }
    match &split(&index, query)[..] {
        [one] => {
            let mut out = String::new();
            match answer(&index, one, limit.unwrap_or(8)) {
                Answer::Page(id, note) => {
                    out += &note;
                    out += &page(&index, id, &mut Batch::default()).whole();
                }
                Answer::Text(text) => out = text,
            }
            Ok(out)
        }
        several => Ok(batch(&index, several, limit.unwrap_or(4))),
    }
}

/// One lookup per comma-separated part; or, with no comma, one per argument
/// when every argument is a lookup of its own (a path, a quoted phrase or a
/// type name). Otherwise the words are one purpose, as before.
fn split(index: &Index, args: &[String]) -> Vec<String> {
    let joined = args.join(" ");
    if joined.contains(',') {
        let parts: Vec<String> = joined.split(',').map(str::trim).filter(|p| !p.is_empty()).map(String::from).collect();
        return if parts.is_empty() { vec![String::new()] } else { parts };
    }
    let alone = |arg: &String| {
        let arg = arg.trim();
        arg.contains("::") || arg.contains(char::is_whitespace)
            || (arg.starts_with(|c: char| c.is_ascii_uppercase()) && (!search::find(index, arg).is_empty() || !search::variant(index, arg).is_empty()))
    };
    if args.len() > 1 && args.iter().all(alone) {
        return args.iter().map(|a| a.trim().to_string()).collect();
    }
    vec![joined]
}

enum Answer {
    /// One item: its page, after a note such as which enum holds a variant.
    Page(usize, String),
    Text(String),
}

/// The answer to one lookup, exactly as a lone `cargo api` prints it.
fn answer(index: &Index, query: &str, limit: usize) -> Answer {
    let mut out = String::new();
    if query.trim().is_empty() {
        overview(index, &mut out);
        return Answer::Text(out);
    }
    let exact = search::find(index, query);
    if let [only] = exact[..] {
        return Answer::Page(only, String::new());
    }
    if exact.len() > 1 {
        let _ = writeln!(out, "{} items share this name; repeat with a full path:", exact.len());
        for &id in exact.iter().take(12) { let _ = writeln!(out, "{}", line(&index.items[id])); }
        if exact.len() > 12 { let _ = writeln!(out, "… {} more; add the type name", exact.len() - 12); }
        return Answer::Text(out);
    }
    let owners = search::variant(index, query);
    let name = query.trim().rsplit("::").next().unwrap_or(query);
    if let [only] = owners[..] {
        return Answer::Page(only, format!("`{name}` is a variant of enum {}:\n\n", index.items[only].paths[0]));
    }
    if owners.len() > 1 {
        let _ = writeln!(out, "{} enums have a variant `{name}`; repeat with the enum, e.g. Enum::{name}:", owners.len());
        for &id in owners.iter().take(12) { let _ = writeln!(out, "{}", line(&index.items[id])); }
        return Answer::Text(out);
    }
    let (found, missing) = search::search(index, query);
    if found.is_empty() {
        let near = search::nearest(index, query, 5);
        if near.is_empty() {
            let _ = writeln!(out, "Nothing for `{query}`. Use other English words, or run `cargo api` alone for the modules.");
        } else {
            let _ = writeln!(out, "No `{query}`. Closest names:");
            for id in near { let _ = writeln!(out, "{}", line(&index.items[id])); }
        }
    }
    if !found.is_empty() && !missing.is_empty() {
        let _ = writeln!(out, "No item is named for `{}`.{}\n", missing.join("`, `"), if found.is_empty() { "" } else { " If none of these fits, use std, another crate or your own code:" });
    }
    for (id, _) in found.iter().take(limit) { let _ = writeln!(out, "{}", line(&index.items[*id])); }
    let guides = search::guides(index, query);
    if !guides.is_empty() {
        let _ = writeln!(out, "\nGuides:");
        for (file, heading) in guides { let _ = writeln!(out, "  {file} -> {heading}"); }
    }
    if let Some((id, _)) = found.first() {
        let _ = writeln!(out, "\nSignature, requirements and example: cargo api {}", index.items[*id].paths[0]);
        if found.len() > limit { let _ = writeln!(out, "{} weaker matches; show them with -n {}", found.len() - limit, found.len()); }
    }
    Answer::Text(out)
}

/// What several lookups in one run share, so each part is printed once.
#[derive(Default)]
struct Batch {
    /// Items with a page in this run; `Related` need not repeat them.
    pages: Vec<usize>,
    /// The `Needs` line every page shares, printed once at the top.
    needs: Option<String>,
}

/// An item page in the parts a long batch can shorten.
struct Page {
    body: String,
    /// The example block, if any, and the code it shows.
    example: Option<(String, String)>,
    /// `Get a X from` with its leading newline, kept apart to merge repeats.
    sources: Option<String>,
    tail: String,
    /// The item's one-line form: signature and first sentence.
    line: String,
}
impl Page {
    fn whole(&self) -> String {
        let (head, rest) = self.body.split_once(SOURCES_MARK).unwrap_or((&self.body, ""));
        let example = self.example.as_ref().map_or("", |(text, _)| text.as_str());
        format!("{head}{}{rest}{example}{}", self.sources.as_deref().unwrap_or(""), self.tail)
    }
}
/// Where `Get a X from` goes inside the body; never printed.
const SOURCES_MARK: &str = "\u{0}sources\u{0}";

/// About one screen of text for an assistant; longer output tends to be
/// saved to a file and read a second time.
const BATCH_BUDGET: usize = 24_000;

/// Several lookups in one run: one index, shared parts printed once, the
/// whole kept under [`BATCH_BUDGET`] by shortening the longest pages first.
fn batch(index: &Index, queries: &[String], limit: usize) -> String {
    let answers: Vec<Answer> = queries.iter().map(|q| answer(index, q, limit)).collect();
    let mut shared = Batch::default();
    for answer in &answers {
        if let Answer::Page(id, _) = answer { if !shared.pages.contains(id) { shared.pages.push(*id); } }
    }
    let needs: Vec<Option<String>> = shared.pages.iter().map(|&id| needs(index, &index.items[id])).collect();
    if needs.len() > 1 && needs[0].is_some() && needs.iter().all(|n| *n == needs[0]) {
        shared.needs = needs[0].clone();
    }
    // A repeated item is printed once; later lookups point back to it.
    let pages: Vec<Option<Page>> = answers.iter().enumerate().map(|(i, a)| match a {
        Answer::Page(id, _) if !answers[..i].iter().any(|b| matches!(b, Answer::Page(other, _) if other == id)) => Some(page(index, *id, &mut shared)),
        _ => None,
    }).collect();
    // 0: whole, 1: a page without its example, 2: a page as one line, or a
    // list cut to its best match.
    let mut level = vec![0u8; answers.len()];
    let render = |pages: &[Option<Page>], level: &[u8]| {
        let mut out = String::new();
        if let Some(needs) = &shared.needs { let _ = writeln!(out, "Every item page below needs: {}", needs.trim_start_matches("Needs: ")); }
        let mut examples: Vec<(&str, &str)> = Vec::new();
        let mut made: Vec<(&str, &str)> = Vec::new();
        let mut shown: Vec<(usize, &str)> = Vec::new();
        for (i, (query, answer)) in queries.iter().zip(&answers).enumerate() {
            let _ = writeln!(out, "{}=== {query} ===", if out.is_empty() { "" } else { "\n" });
            let (id, note) = match answer {
                Answer::Text(text) => {
                    match queries[..i].iter().zip(&answers).find(|(_, b)| matches!(b, Answer::Text(t) if t == text)) {
                        Some((first, _)) => { let _ = writeln!(out, "The same as under `{first}` above."); }
                        None if level[i] == 2 => {
                            // The first line and its first sentence, as a page's one line.
                            for line in text.lines().take(2) { let _ = writeln!(out, "{line}"); }
                        }
                        None => out += text,
                    }
                    continue
                }
                Answer::Page(id, note) => (id, note),
            };
            out += note;
            let Some(page) = &pages[i] else {
                let first = shown.iter().find(|(seen, _)| seen == id).map_or("", |(_, q)| q);
                let _ = writeln!(out, "{}: the page under `{first}` above.", index.items[*id].paths[0]);
                continue;
            };
            shown.push((*id, query));
            if level[i] == 2 { let _ = writeln!(out, "{}", page.line); continue }
            let (head, rest) = page.body.split_once(SOURCES_MARK).unwrap_or((&page.body, ""));
            out += head;
            if let Some(line) = &page.sources {
                match made.iter().find(|(l, _)| l == line) {
                    Some((_, first)) => { let _ = writeln!(out, "\n{}: as under `{first}` above.", line.trim().split_once(':').map_or("", |(h, _)| h)); }
                    None => { out += line; made.push((line, query)); }
                }
            }
            out += rest;
            if let (Some((text, code)), 0) = (&page.example, level[i]) {
                match examples.iter().find(|(c, _)| c == code) {
                    Some((_, first)) => { let _ = writeln!(out, "\nExample: the same as under `{first}` above."); }
                    None => { out += text; examples.push((code, query)); }
                }
            }
            out += &page.tail;
        }
        let named = |at: u8| -> Vec<String> {
            queries.iter().zip(level).filter(|(_, l)| **l == at).map(|(q, _)| format!("`{q}`")).collect()
        };
        let (cut, short) = (named(1), named(2));
        if !cut.is_empty() || !short.is_empty() {
            let mut parts = Vec::new();
            if !cut.is_empty() { parts.push(format!("without their example: {}", cut.join(", "))); }
            if !short.is_empty() { parts.push(format!("to their first line: {}", short.join(", "))); }
            let _ = writeln!(out, "\nShortened to stay under {BATCH_BUDGET} characters ({}). Look one up alone to see all of it.", parts.join("; "));
        }
        out
    };
    // Shorten the longest answers first: examples go before anything else,
    // then whole answers shrink to their first line. Nothing is dropped.
    let size = |i: usize| match (&answers[i], &pages[i]) {
        (_, Some(page)) => page.whole().len(),
        // A repeated list already prints as one line.
        (Answer::Text(text), _) if !answers[..i].iter().any(|b| matches!(b, Answer::Text(t) if t == text)) => text.len(),
        _ => 0,
    };
    let mut out = render(&pages, &level);
    while out.chars().count() > BATCH_BUDGET {
        let longest = |can: &dyn Fn(usize) -> bool| (0..answers.len()).filter(|&i| can(i)).max_by_key(|&i| (size(i), std::cmp::Reverse(i)));
        let next = longest(&|i| level[i] == 0 && pages[i].as_ref().is_some_and(|p| p.example.is_some())).map(|i| (i, 1))
            .or_else(|| longest(&|i| level[i] < 2 && (pages[i].is_some() || (matches!(answers[i], Answer::Text(_)) && size(i) > 0))).map(|i| (i, 2)));
        let Some((i, to)) = next else { break };
        level[i] = to;
        out = render(&pages, &level);
    }
    out
}

/// The signature with the callable path in place of the bare name.
fn heading(item: &Item) -> String {
    let path = &item.paths[0];
    match item.kind {
        Kind::Fn | Kind::Method => {
            let after = item.signature.split_once(&format!("fn {}", item.name)).map_or("", |(_, t)| t);
            format!("{path}{after}")
        }
        Kind::Macro => item.signature.lines().next().unwrap_or(path).to_string(),
        Kind::Module => format!("mod {path}"),
        Kind::Trait => format!("trait {path}"),
        Kind::Struct => format!("struct {path}"),
        Kind::Enum => format!("enum {path}"),
        Kind::Type => format!("type {path}"),
        Kind::Const => format!("const {path}"),
    }
}
fn flags(item: &Item) -> String {
    let mut out = Vec::new();
    if item.is_unsafe { out.push("unsafe".into()); }
    if let Some(api) = item.min_api.filter(|a| *a > 35) { out.push(format!("API {api}+")); }
    out.extend(item.features.iter().map(|f| format!("feature {f}")));
    if !item.permissions.is_empty() { out.push(item.permissions.iter().cloned().collect::<Vec<_>>().join(", ")); }
    if out.is_empty() { String::new() } else { format!("  [{}]", out.join("; ")) }
}
fn line(item: &Item) -> String {
    let doc = first_sentence(if item.doc.is_empty() { &item.module_doc } else { &item.doc });
    let mut out = format!("{}{}", short(&heading(item), 170), flags(item));
    if !doc.is_empty() { out += &format!("\n    {}", short(&doc, 150)); }
    out
}

fn overview(index: &Index, out: &mut String) {
    let _ = writeln!(out, "Usage: cargo api record audio | cargo api ui::Ui::open_document | cargo api pick photos, ui::Ui::toast, UiError\n");
    for (_, item) in index.public().filter(|(_, i)| i.kind == Kind::Module) {
        let path = &item.paths[0];
        let count = index.public().filter(|(_, i)| i.parent.is_none() && i.kind != Kind::Module
            && i.paths.iter().any(|p| p.rsplit_once("::").is_some_and(|(m, _)| m == path))).count();
        let _ = writeln!(out, "{path:<22} {count:>4} items  {}", short(&first_sentence(&item.doc), 100));
    }
    let _ = writeln!(out, "\nCommon tasks and rules: AGENTS.md");
}

fn page(index: &Index, id: usize, shared: &mut Batch) -> Page {
    let item = &index.items[id];
    let owner = item.parent.map(|p| &index.items[p]);
    let mut out = String::new();
    let _ = writeln!(out, "{}", item.paths[0]);
    match item.kind {
        Kind::Macro => { let _ = writeln!(out, "{CRATE}::{}", item.signature.replace('\n', &format!("\n{CRATE}::"))); }
        Kind::Module => { let _ = writeln!(out, "use {CRATE}::{};", item.paths[0]); }
        _ => { let _ = writeln!(out, "use {CRATE}::{};\n\n{}", owner.unwrap_or(item).paths[0], item.signature); }
    }
    if let Some(owner) = owner.filter(|o| o.kind == Kind::Trait) {
        let _ = writeln!(out, "// {} method of `{}`", if item.required { "required" } else { "optional" }, owner.name);
    }
    if !item.doc.is_empty() { let _ = writeln!(out, "\n{}", item.doc); }
    if let Some(line) = needs(index, item).filter(|_| shared.needs.is_none()) { let _ = writeln!(out, "\n{line}"); }
    related(index, item, &shared.pages, &mut out);
    if !item.traits.is_empty() {
        let shown: Vec<_> = item.traits.iter().filter(|t| !["Display", "Error"].contains(&t.as_str())).cloned().collect();
        if !shown.is_empty() { let _ = writeln!(out, "\nImplements: {}", shown.join(", ")); }
    }
    out += SOURCES_MARK;
    if item.kind == Kind::Module { contents(index, item, &mut out); } else { members(index, item, &mut out); }
    let mut tail = String::new();
    if item.paths.len() > 1 { let _ = writeln!(tail, "\nAlso at: {}", item.paths[1..].join(", ")); }
    let _ = writeln!(tail, "\nSource: {}:{}", item.file.display().to_string().replace('\\', "/"), item.line);
    Page {
        body: out,
        example: example(index, item),
        sources: sources(index, id).map(|line| format!("\n{line}\n")),
        tail,
        line: line(item),
    }
}

/// The `Needs: ...` line, if the item needs anything beyond the defaults.
fn needs(index: &Index, item: &Item) -> Option<String> {
    let owner = item.parent.map(|p| &index.items[p]);
    let mut list = Vec::new();
    if item.is_unsafe { list.push("an unsafe block that upholds the conditions above".to_string()); }
    let api = item.min_api.or(owner.and_then(|o| o.min_api)).or_else(|| index::api_in_text(&item.module_doc));
    if let Some(api) = api { list.push(format!("Android API {api}+")); }
    if !item.features.is_empty() {
        let names: Vec<_> = item.features.iter().map(|f| format!("\"{f}\"")).collect();
        list.push(format!("Cargo features = [{}]", names.join(", ")));
    }
    if !item.permissions.is_empty() {
        list.push(format!("permission {}", item.permissions.iter().cloned().collect::<Vec<_>>().join(", ")));
    }
    if item.android_only { list.push("an Android target; absent on the host".into()); }
    (!list.is_empty()).then(|| format!("Needs: {}", list.join("; ")))
}

/// Callbacks and companions named in the documentation, so one lookup is enough.
fn related(index: &Index, item: &Item, skip: &[usize], out: &mut String) {
    let mut shown = Vec::new();
    for name in item.doc.split('`').skip(1).step_by(2).filter(|n| !n.contains(char::is_whitespace)) {
        if let [id] = search::find(index, name)[..] {
            let other = &index.items[id];
            if !shown.contains(&id) && !skip.contains(&id) && !std::ptr::eq(other, item) && item.parent != Some(id) { shown.push(id); }
        }
    }
    // Types a caller has to build or take apart; the ubiquitous ones only add noise.
    for word in item.signature.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|_| matches!(item.kind, Kind::Fn | Kind::Method)) {
        if ["Ui", "Update", "Self", "Error", "Option", "Result"].contains(&word) || !word.starts_with(char::is_uppercase) { continue }
        let types: Vec<usize> = search::find(index, word).into_iter()
            .filter(|&id| matches!(index.items[id].kind, Kind::Struct | Kind::Enum | Kind::Trait) && index.items[id].name == word).collect();
        if let [id] = types[..] {
            if !shown.contains(&id) && !skip.contains(&id) && item.parent != Some(id) { shown.push(id); }
        }
    }
    if shown.is_empty() { return }
    let _ = writeln!(out, "\nRelated:");
    for &id in shown.iter().take(5) { let _ = writeln!(out, "  {}", short(&heading(&index.items[id]), 170)); }
}

fn mentions(text: &str, name: &str) -> bool {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_')).any(|w| w == name)
}

/// How a caller obtains the type, which signatures alone rarely make obvious.
/// `Get a X from: ...`, the calls that give the item's type.
fn sources(index: &Index, id: usize) -> Option<String> {
    let target = index.items[id].parent.unwrap_or(id);
    let ty = &index.items[target];
    if !matches!(ty.kind, Kind::Struct | Kind::Enum) || (ty.kind == Kind::Enum && index.items[id].parent.is_none() && ty.signature.len() < 400) { return None }
    let made: Vec<String> = index.public().filter(|(i, f)| {
        *i != id && matches!(f.kind, Kind::Fn | Kind::Method) && {
            let own = f.parent == Some(target);
            let takes_self = f.signature.split_once('(').is_some_and(|(_, a)| compact(a).split([',', ')']).next().is_some_and(|s| s.contains("self")));
            mentions(&f.returns, &ty.name) || (own && !takes_self && mentions(&f.returns, "Self"))
        }
    }).map(|(_, f)| f.paths[0].clone()).collect();
    let passed: Vec<String> = index.public().filter(|(_, f)| f.kind == Kind::Method && f.parent != Some(target)
        && f.parent.is_some_and(|p| index.items[p].kind == Kind::Trait) && mentions(&f.signature, &ty.name))
        .map(|(_, f)| f.paths[0].clone()).collect();
    if !made.is_empty() {
        let more = if made.len() > 6 { format!(", … ({} in all)", made.len()) } else { String::new() };
        Some(format!("Get a {} from: {}{more}", ty.name, made[..made.len().min(6)].join(", ")))
    } else if !passed.is_empty() {
        let more = if passed.len() > 3 { ", …" } else { "" };
        Some(format!("Get a {} as a callback argument: {}{more}", ty.name, passed[..passed.len().min(3)].join(", ")))
    } else { None }
}

fn members(index: &Index, item: &Item, out: &mut String) {
    if item.children.is_empty() { return }
    // The whole of `Ui` is worth reading; three screens of `Env` are not.
    const LIMIT: usize = 60;
    let limit = if item.children.len() > 2 * LIMIT { LIMIT / 3 } else { LIMIT };
    let _ = writeln!(out, "\nMethods:");
    for &id in item.children.iter().take(limit) {
        let m = &index.items[id];
        let sig = m.signature.replacen("pub fn ", "", 1).replacen("pub const fn ", "", 1).replacen("pub unsafe fn ", "unsafe ", 1);
        let sig = sig.strip_prefix("fn ").unwrap_or(&sig);
        let doc = first_sentence(&m.doc);
        let doc = if doc.is_empty() { String::new() } else { format!("  — {}", short(&doc, 80)) };
        let _ = writeln!(out, "  {}{}{doc}", if m.required { "(required) " } else { "" }, short(sig, 130));
    }
    if item.children.len() > limit {
        let _ = writeln!(out, "  … {} more; add a purpose, e.g. cargo api {} clipboard", item.children.len() - limit, item.name);
    }
}

fn contents(index: &Index, module: &Item, out: &mut String) {
    const LIMIT: usize = 80;
    let inside: Vec<&Item> = index.public().map(|(_, i)| i)
        .filter(|i| i.parent.is_none() && i.paths.iter().any(|p| p.rsplit_once("::").is_some_and(|(m, _)| module.paths.iter().any(|p| p == m)))).collect();
    let _ = writeln!(out, "\nContents:");
    for item in inside.iter().take(LIMIT) {
        let doc = first_sentence(&item.doc);
        let doc = if doc.is_empty() { String::new() } else { format!("  — {}", short(&doc, 70)) };
        let _ = writeln!(out, "  {}{doc}", short(&heading(item), 110));
    }
    if inside.len() > LIMIT { let _ = writeln!(out, "  … {} more; searching by purpose is quicker", inside.len() - LIMIT); }
}

/// Fenced Rust blocks of a Markdown text.
fn blocks(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current: Option<(bool, Vec<&str>)> = None;
    for line in text.lines() {
        if let Some(info) = line.trim_start().strip_prefix("```") {
            match current.take() {
                Some((true, lines)) => out.push(lines.join("\n")),
                Some(_) => {}
                None => {
                    let rust = info.is_empty() || info.split(',').any(|w| ["rust", "no_run", "ignore", "should_panic"].contains(&w.trim()));
                    current = Some((rust, Vec::new()));
                }
            }
        } else if let Some((_, lines)) = &mut current {
            // rustdoc hides these setup lines too.
            if line.trim() != "#" && !line.trim_start().starts_with("# ") { lines.push(line); }
        }
    }
    out
}

/// Require evidence for the receiver, not just a method name elsewhere in the file.
fn method_line(code: &str, owner: &Item, item: &Item) -> Option<usize> {
    use proc_macro2::{Delimiter, TokenStream, TokenTree};
    let ty = owner.name.as_str();
    if !code.contains(&item.name) || !mentions(code, ty) { return None }
    let sig = item.signature.strip_prefix("pub ").unwrap_or(&item.signature);
    let instance = syn::parse_str::<syn::Signature>(sig).is_ok_and(|s| s.receiver().is_some());
    // Treat each argument list as a single token: Type::build(other()).step().method().
    let mut groups = vec![(code.parse::<TokenStream>().ok()?, 0, false, None)];
    while let Some((tokens, mut scope, implementation, collection)) = groups.pop() {
        let mut words = Vec::new();
        for token in tokens {
            let TokenTree::Group(g) = token else {
                let span = token.span().byte_range();
                let word = code.get(span.clone())?;
                if word == "fn" { scope = span.start; }
                words.push(word);
                continue
            };
            let prefix = words.as_slice();
            if g.delimiter() == Delimiter::Parenthesis && prefix.last() == Some(&item.name.as_str()) {
                // Look backwards within this function only; another function can reuse the name.
                let local = &code[scope..g.span_open().byte_range().start];
                let bound = |var: &str| local.rsplit(['(', ')', ',', ';', '{', '}']).find_map(|part| {
                    let (left, right) = part.split_once([':', '='])?;
                    if left.split_whitespace().last() != Some(var) || right.starts_with(':') { return None }
                    Some(mentions(right, ty))
                }).unwrap_or_else(|| var.eq_ignore_ascii_case(ty) && mentions(local, ty));
                let matched = match prefix {
                    [.., t, ":", ":", _] => *t == ty,
                    [.., "fn", _] => implementation,
                    [receiver @ .., ".", _] if instance => {
                        let mut root = receiver;
                        while let [rest @ .., ".", _, "()"] = root { root = rest; }
                        match root {
                            [.., t, ":", ":", _, "()"] => *t == ty,
                            ["|", arg, "|", var] if arg == var => collection.is_some_and(bound),
                            [.., var] if root.len() == receiver.len() => bound(var),
                            _ => false,
                        }
                    }
                    _ => false,
                };
                if matched { return Some(g.span_open().start().line - 1) }
            }
            let implementation = owner.kind == Kind::Trait && matches!(prefix, [.., "impl", t, "for", _] if *t == ty);
            // A typed collection can supply the argument of an iterator closure.
            let collection = match prefix { [.., var, ".", _, "()", ".", _] => Some(*var), _ => None };
            groups.push((g.stream(), scope, implementation, collection));
            words.push("()");
        }
    }
    None
}

#[test]
fn examples_follow_the_queried_owner() {
    let index = Index::load(&default_library()).unwrap();
    let lookup = |path| {
        let [id] = search::find(&index, path)[..] else { panic!("{path}") };
        &index.items[id]
    };
    let sample = |path| {
        example(&index, lookup(path)).map(|(text, _)| text).unwrap_or_default()
    };
    let open = sample("ui::PickedMedia::open");
    assert!(open.contains("Vec<PickedMedia>") && open.contains("item.open()"));
    assert!(sample("task::Task::take").contains("Task::take("));
    assert!(sample("ui::Ui::set_text").contains("ui.set_text("));
    let mixed = "fn load(ui: &Ui, input: File) { DocumentImport::new(1024).read(input, stop, report); }";
    assert_eq!(method_line(mixed, lookup("ui::Ui"), lookup("ui::Ui::read")), None);
    assert_eq!(method_line(mixed, lookup("native::DocumentImport"), lookup("native::DocumentImport::read")), Some(0));
    let take = "fn clear(job: Option<Task<()>>) { job.take(); }";
    assert_eq!(method_line(take, lookup("task::Task"), lookup("task::Task::take")), None);
}

/// The example block and the code it shows, for an item whose own
/// documentation has none.
fn example(index: &Index, item: &Item) -> Option<(String, String)> {
    let owner = item.parent.map(|p| &index.items[p]);
    let uses = |code: &str| match owner {
        Some(o) => method_line(code, o, item).is_some(),
        None => mentions(code, &item.name),
    };
    let print = |place: &str, code: &str| {
        let lines: Vec<&str> = code.lines().collect();
        let shown = lines[..lines.len().min(60)].join("\n");
        Some((format!("\nExample ({place}):\n```rust\n{shown}\n```\n"), shown))
    };
    // The item page already shows its own documentation.
    if !blocks(&item.doc).is_empty() || item.kind == Kind::Module { return None }
    for (place, doc) in owner.map(|o| ("type documentation", o.doc.as_str())).into_iter().chain([("module documentation", item.module_doc.as_str())]) {
        if let Some(code) = blocks(doc).into_iter().find(|c| uses(c)) { return print(place, &code) }
    }
    if let Some(owner) = owner {
        // A companion API often shows how to receive and use the type together.
        let best = index.public().map(|(_, i)| i)
            .filter(|i| i.doc.contains(&owner.name) && i.doc.contains(&item.name))
            .flat_map(|i| blocks(&i.doc).into_iter().map(move |code| (i, code)))
            .filter(|(_, code)| code.lines().count() <= 60 && uses(code))
            .min_by_key(|(_, code)| code.len());
        if let Some((source, code)) = best { return print(&source.paths[0], &code) }
    }
    let mut files: Vec<_> = fs::read_dir(index.root.join("docs")).into_iter().flatten().flatten().map(|e| e.path()).collect();
    files.sort();
    for file in files.iter().filter(|f| f.extension().is_some_and(|e| e == "md")) {
        let text = fs::read_to_string(file).unwrap_or_default();
        if let Some(code) = blocks(&text).into_iter().filter(|c| uses(c)).min_by_key(String::len) {
            return print(&format!("docs/{}", file.file_name().unwrap_or_default().to_string_lossy()), &code);
        }
    }
    // Otherwise a real call site is better than nothing.
    let mut code_files = Vec::new();
    walk(&index.root.join("examples"), &mut code_files);
    walk(&index.root.join("tools/lutinrs/starter"), &mut code_files);
    for file in code_files {
        let text = fs::read_to_string(&file).unwrap_or_default();
        let lines: Vec<&str> = text.lines().collect();
        let at = match owner {
            Some(o) => method_line(&text, o, item),
            None => lines.iter().position(|l| !l.trim_start().starts_with("use ") && !l.trim_start().starts_with("//") && uses(l)),
        };
        let Some(at) = at else { continue };
        let place = file.strip_prefix(&index.root).unwrap_or(&file).display().to_string().replace('\\', "/");
        return print(&format!("{place}:{}", at + 1), &lines[at.saturating_sub(5)..lines.len().min(at + 10)].join("\n"));
    }
    None
}
fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    walk_once(dir, out, &mut std::collections::HashSet::new());
}
/// Linked folders are still searched, but each real folder only once, so a
/// link that points back up cannot recurse forever.
fn walk_once(dir: &Path, out: &mut Vec<PathBuf>, seen: &mut std::collections::HashSet<PathBuf>) {
    if !fs::canonicalize(dir).is_ok_and(|real| seen.insert(real)) { return }
    let mut entries: Vec<_> = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            if !path.ends_with("target") { walk_once(&path, out, seen); }
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[cfg(all(test, unix))]
mod walk_tests {
    #[test]
    fn a_link_back_up_does_not_loop() {
        let root = std::env::temp_dir().join(format!("lutinrs-api-walk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("a/b")).unwrap();
        std::fs::write(root.join("a/b/one.rs"), "").unwrap();
        std::os::unix::fs::symlink(&root, root.join("a/b/up")).unwrap();
        std::os::unix::fs::symlink(root.join("a/b"), root.join("same")).unwrap();
        let mut found = Vec::new();
        super::walk(&root, &mut found);
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
    }
}

#[cfg(test)]
mod batch_tests {
    use super::*;

    fn args(words: &[&str]) -> Vec<String> { words.iter().map(|w| w.to_string()).collect() }

    #[test]
    fn lookups_split_on_commas_or_standalone_names() {
        let index = Index::load(&default_library()).unwrap();
        let split = |words: &[&str]| split(&index, &args(words));
        assert_eq!(split(&["pick", "photos,", "show", "notification,", "ui::Ui::toast"]),
            ["pick photos", "show notification", "ui::Ui::toast"]);
        assert_eq!(split(&["pick photos, ui::Ui::toast"]), ["pick photos", "ui::Ui::toast"]);
        assert_eq!(split(&["ui::Ui::toast", "UiError", "pick a file"]), ["ui::Ui::toast", "UiError", "pick a file"]);
        assert_eq!(split(&["InvalidMediaLimit", "ui::Ui"]), ["InvalidMediaLimit", "ui::Ui"]);
        // One purpose, as before: a lowercase word or an unknown capital joins the rest.
        assert_eq!(split(&["record", "audio"]), ["record audio"]);
        assert_eq!(split(&["Env", "clipboard"]), ["Env clipboard"]);
        assert_eq!(split(&["Nosuchthing", "UiError"]), ["Nosuchthing UiError"]);
        assert_eq!(split(&["ui::Ui::toast"]), ["ui::Ui::toast"]);
        assert_eq!(split(&[]), [""]);
        assert_eq!(split(&[",", " , "]), [""]);
        assert_eq!(split(&["a,", "", ",b"]), ["a", "b"]);
    }

    #[test]
    fn a_variant_name_finds_its_enum() {
        let index = Index::load(&default_library()).unwrap();
        for name in ["InvalidMediaLimit", "UiError::InvalidMediaLimit", "ui::UiError::InvalidMediaLimit"] {
            let owners = search::variant(&index, name);
            assert_eq!(owners.len(), 1, "{name}");
            assert_eq!(index.items[owners[0]].paths[0], "ui::UiError");
        }
        // A lowercase word stays a purpose even if a variant is spelled like it.
        assert!(search::variant(&index, "invalidmedialimit").is_empty());
    }

    #[test]
    fn batches_share_parts_and_stay_under_budget() {
        let library = default_library();
        let text = run(&library, &args(&["ui::Ui::toast, ui::Ui::view_file, UiError, InvalidMediaLimit, nosuchthing, pick a file, pick a file"]), None, false).unwrap();
        assert_eq!(text.matches("=== ").count(), 7);
        assert_eq!(text.matches("Get a Ui as a callback argument: ui::").count(), 1, "{text}");
        assert!(text.contains("Get a Ui as a callback argument: as under `ui::Ui::toast` above."));
        assert!(text.contains("ui::UiError: the page under `UiError` above."));
        assert!(text.contains("No `nosuchthing`."));
        assert!(text.contains("The same as under `pick a file` above."));
        // ui::Ui::toast is not listed as related to the view_file page, or the other way round.
        let view = &text[text.find("=== ui::Ui::view_file").unwrap()..text.find("=== UiError").unwrap()];
        assert!(!view.contains("  ui::Ui::toast("), "{view}");
        // Purpose lookups list fewer items when several run together.
        let purpose = &text[text.find("=== pick a file").unwrap()..];
        assert!(purpose.lines().filter(|l| l.starts_with("ui::") || l.starts_with("struct ") || l.starts_with("enum ")).count() <= 4, "{purpose}");

        let many = "ui::Ui, ui::Ui::open_document, native::DocumentImport, record audio, Env clipboard, ui::Ui::toast, UiError, \
            pick a file, InvalidMediaLimit, ui::Ui::pick_multiple_images, pick photos, show notification, task::Task, \
            background work with progress, notify, ui::PickedMedia, ui::NotificationManager, ACTION_OPEN_DOCUMENT, \
            nosuchthing, http, network::HttpRequest, save as, ui::Ui::view_file, ui::App";
        let text = run(&library, &args(&[many]), None, false).unwrap();
        assert!(text.chars().count() <= BATCH_BUDGET, "{}", text.chars().count());
        assert_eq!(text.matches("\n=== ").count() + 1, 24);
        assert!(text.contains("Shortened to stay under"), "a page this long must be named as shortened");
    }

    #[test]
    fn one_lookup_prints_as_before() {
        let library = default_library();
        let index = Index::load(&library).unwrap();
        for query in ["ui::Ui::toast", "record audio", "InvalidMediaLimit"] {
            let batch = run(&library, &args(&[query]), None, false).unwrap();
            assert!(!batch.contains("=== "), "{query}");
            let alone = match answer(&index, query, 8) {
                Answer::Page(id, note) => note + &page(&index, id, &mut Batch::default()).whole(),
                Answer::Text(text) => text,
            };
            assert_eq!(batch, alone);
        }
    }
}

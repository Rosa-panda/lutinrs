//! Rank public items by purpose, using names, documentation, `#[doc(alias)]`,
//! the task table in AGENTS.md and a few everyday synonyms.
use super::index::{Index, Item, Kind};
use std::{collections::{HashMap, HashSet}, fs};

const SYNONYMS: &str = include_str!("synonyms.txt");
/// Carry no meaning in "how do I ..." questions.
const NOISE: &[&str] = &[
    "a", "an", "the", "to", "of", "in", "on", "for", "and", "or", "with", "how", "do", "i", "my", "from", "is", "it", "when", "app", "android",
];

pub struct Concept {
    typed: String,
    terms: Vec<(String, f32)>,
}

fn stem(word: &str) -> String {
    let mut w = word.to_ascii_lowercase();
    for (suffix, minimum) in [("ies", 5), ("ing", 6), ("ed", 5), ("s", 4)] {
        if w.len() >= minimum && w.ends_with(suffix) && !w.ends_with("ss") {
            w.truncate(w.len() - suffix.len());
            break;
        }
    }
    if w.len() > 4 && w.ends_with('e') { w.pop(); }
    w
}
/// Split snake_case, CamelCase and prose alike.
fn tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut start = None;
    // Tokens are ASCII runs; scan scalars only once with one lookahead.
    // Their byte offsets let us stem the original slice directly, without
    // a whole-text char array or a temporary String for every token.
    let mut chars = text.char_indices().peekable();
    let mut previous_upper = false;
    while let Some((i, c)) = chars.next() {
        let upper = c.is_ascii_uppercase();
        let boundary = upper && (i > 0 && !previous_upper
            || chars.peek().is_some_and(|(_, next)| next.is_ascii_lowercase()));
        previous_upper = upper;
        let alnum = c.is_ascii_alphanumeric();
        if !alnum || boundary {
            if let Some(from) = start.take() {
                out.push(stem(&text[from..i]));
            }
        }
        if alnum && start.is_none() { start = Some(i); }
    }
    if let Some(from) = start { out.push(stem(&text[from..])); }
    out
}

pub fn concepts(query: &str) -> Vec<Concept> {
    let mut known: HashMap<String, Vec<&str>> = HashMap::new();
    for line in SYNONYMS.lines().filter(|l| !l.starts_with('#')) {
        let Some((names, terms)) = line.split_once(" = ") else { continue };
        for name in names.split_whitespace() {
            known.entry(stem(name)).or_default().extend(terms.split_whitespace());
        }
    }
    let mut out: Vec<Concept> = Vec::new();
    for word in query.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
        if word.is_empty() || NOISE.contains(&word.to_ascii_lowercase().as_str()) || out.iter().any(|o| o.typed == word) { continue }
        let mut terms: Vec<(String, f32)> = tokens(word).into_iter().map(|t| (t, 1.)).collect();
        for (i, t) in known.get(&stem(word)).into_iter().flatten().enumerate() {
            let t = stem(t);
            if !terms.iter().any(|(old, _)| *old == t) { terms.push((t, if i == 0 { 1. } else { 0.65 })); }
        }
        if !terms.is_empty() { out.push(Concept { typed: word.into(), terms }); }
    }
    out
}

/// A row of the task table: the purpose, then the paths that solve it.
pub fn tasks(index: &Index) -> Vec<(String, Vec<String>)> {
    let text = fs::read_to_string(index.root.join("AGENTS.md")).unwrap_or_default();
    text.lines().filter_map(|line| {
        let mut cells = line.strip_prefix('|')?.split('|');
        let purpose = cells.next()?.trim().to_string();
        let paths: Vec<String> = cells.next()?.split('`').skip(1).step_by(2).map(String::from).collect();
        (!paths.is_empty()).then_some((purpose, paths))
    }).collect()
}

// The scorer, its single-concept follow-up ranks, and the missing-term
// report can only read terms belonging to this query. Keep their weights
// exactly as before without retaining unrelated documentation vocabulary.
fn query_terms(concepts: &[Concept]) -> HashSet<&str> {
    concepts.iter().flat_map(|c| &c.terms).map(|(term, _)| term.as_str()).collect()
}

struct Entry {
    terms: HashMap<String, f32>,
}
impl Entry {
    fn add(&mut self, text: &str, weight: f32, wanted: &HashSet<&str>) {
        for t in tokens(text) {
            if !wanted.contains(t.as_str()) { continue }
            let slot = self.terms.entry(t).or_default();
            // A second mention helps a little; the strongest field dominates.
            *slot = slot.max(weight) + slot.min(weight) * 0.15;
        }
    }
}

fn score(entries: &[Entry], concepts: &[Concept]) -> Vec<f32> {
    let count = entries.len() as f32;
    let mut rarity = HashMap::new();
    for (term, _) in concepts.iter().flat_map(|c| &c.terms) {
        rarity.entry(term.as_str()).or_insert_with(|| {
            let seen = entries.iter().filter(|e| e.terms.contains_key(term)).count() as f32;
            (1. + count / (1. + seen)).ln()
        });
    }
    // Sorting order determines floating-point sums; reuse storage without
    // changing the ordering or where matched concepts contribute.
    let mut hits = Vec::new();
    entries.iter().map(|e| {
        let mut total = 0.;
        let mut matched = 0.;
        for c in concepts {
            hits.clear();
            hits.extend(c.terms.iter()
                .filter_map(|(t, w)| e.terms.get(t).map(|f| f * w * rarity[t.as_str()])));
            hits.sort_by(|a, b| b.total_cmp(a));
            // Synonyms agreeing with each other is weak extra evidence.
            total += hits.first().unwrap_or(&0.) + hits.iter().skip(1).sum::<f32>() * 0.25;
            matched += f32::from(!hits.is_empty());
        }
        total * f32::powf(matched / concepts.len().max(1) as f32, 1.5)
    }).collect()
}

fn sentence_end(paragraph: &str) -> Option<usize> {
    paragraph.match_indices('.').map(|(i, m)| i + m.len())
        .find(|&i| i > 12 && !paragraph[..i].ends_with("i.e.") && !paragraph[..i].ends_with("e.g.") && paragraph[i..].chars().next().is_none_or(char::is_whitespace))
}

pub fn first_sentence(doc: &str) -> std::borrow::Cow<'_, str> {
    use std::borrow::Cow;
    let mut lines = doc.lines().take_while(|l| !l.trim().is_empty());
    let Some(first) = lines.next() else { return Cow::Borrowed("") };
    // A period at the end of the first line is followed by either the
    // join's space or EOF. Both are valid boundaries in the old rule.
    if let Some(end) = sentence_end(first) {
        return Cow::Borrowed(&first[..end]);
    }
    let Some(second) = lines.next() else { return Cow::Borrowed(first) };
    // Preserve the original joined paragraph for sentences crossing lines;
    // truncate the owned buffer rather than allocate its prefix again.
    let mut paragraph = std::iter::once(first).chain(std::iter::once(second)).chain(lines).collect::<Vec<_>>().join(" ");
    if let Some(end) = sentence_end(&paragraph) { paragraph.truncate(end); }
    Cow::Owned(paragraph)
}

#[cfg(test)]
#[test]
fn first_sentence_borrows_single_line_and_keeps_joined_boundary_rules() {
    use std::borrow::Cow;
    fn reference(doc: &str) -> String {
        let paragraph = doc.lines().take_while(|l| !l.trim().is_empty()).collect::<Vec<_>>().join(" ");
        let end = paragraph.match_indices('.').map(|(i, m)| i + m.len())
            .find(|&i| i > 12 && !paragraph[..i].ends_with("i.e.") && !paragraph[..i].ends_with("e.g.") && paragraph[i..].chars().next().is_none_or(char::is_whitespace));
        paragraph[..end.unwrap_or(paragraph.len())].to_string()
    }
    let fragments = ["", " ", "abc.", "a long sentence.", "e.g.", "i.e.", "hello", ". more", "中文😀.", "x.y", "123456789012.", "end.\u{3000}next", "\t"];
    for a in fragments {
        for b in fragments {
            for c in fragments {
                for separator in ["\n", "\r\n"] {
                    let doc = [a,b,c].join(separator);
                    assert_eq!(first_sentence(&doc), reference(&doc), "{doc:?}");
                }
            }
        }
    }
    for doc in ["No period", "A long first sentence. Not shown.", "A long first sentence.\nSecond line", "A long first sentence.\r\nSecond line", ""] {
        assert!(matches!(first_sentence(doc), Cow::Borrowed(_)));
        assert_eq!(first_sentence(doc), reference(doc));
    }
    let across = "A longer sentence\ncontinues here. More";
    assert!(matches!(first_sentence(across), Cow::Owned(_)));
    assert_eq!(first_sentence(across), reference(across));
}


/// Ranked items, and the needs no item is named or described as serving.
pub fn search(index: &Index, query: &str) -> (Vec<(usize, f32)>, Vec<String>) {
    // A compound Android symbol may include its declaring class. Drop a
    // qualifier only for a known alias, not for prose or a codec like H.265.
    let query = query.trim();
    let symbol = query.rsplit('.').next().unwrap_or(query);
    let public: Vec<(usize, &Item)> = index.public().collect();
    let mut literal = HashSet::new();
    if query.split('.').all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
        && tokens(symbol).len() > 1
    {
        for &(id, item) in &public {
            if item.aliases.iter().any(|a| a.eq_ignore_ascii_case(symbol)) { literal.insert(id); }
        }
    }
    let concepts = concepts(if literal.is_empty() { query } else { symbol });
    if concepts.is_empty() { return Default::default() }
    let query_tokens = query_terms(&concepts);
    let mut entries: Vec<Entry> = public.iter().map(|(_, item)| {
        let mut e = Entry { terms: HashMap::new() };
        e.add(&item.name, 10., &query_tokens);
        for a in &item.aliases { e.add(a, 14., &query_tokens); }
        if let Some(p) = item.parent {
            let parent = &index.items[p];
            // `Env` and `Ui` are gateways: their own purpose says little about a method.
            e.add(&parent.name, 4., &query_tokens);
            for a in &parent.aliases { e.add(a, 5., &query_tokens); }
        }
        for part in item.paths[0].split("::") { e.add(part, 3., &query_tokens); }
        let first = first_sentence(&item.doc);
        e.add(&first, 5., &query_tokens);
        e.add(&item.doc, 1.8, &query_tokens);
        e.add(&item.module_doc, 0.6, &query_tokens);
        e
    }).collect();
    let table = tasks(index);
    let exact = exact_task_positions(&table, public.iter().enumerate().flat_map(|(at, (_, item))| {
        item.paths.iter().map(move |path| (at, path.as_str()))
    }));
    for (purpose, paths) in &table {
        for (rank, path) in paths.iter().enumerate() {
            let Some(wanted) = normalize_path(path) else { continue };
            let at = exact.get(wanted).copied().flatten().or_else(|| {
                let found = find(index, path).into_iter().next()?;
                public.iter().position(|(id, _)| *id == found)
            });
            if let Some(at) = at {
                entries[at].add(purpose, if rank == 0 { 16. } else { 11. }, &query_tokens);
            }
        }
    }
    let rank = |concepts: &[Concept]| {
        let mut ranked: Vec<(usize, f32)> = score(&entries, concepts).into_iter().zip(&public).map(|(s, (id, item))| {
            let path = &item.paths[0];
            let level = if path.starts_with("ui::") || path.starts_with("task::") { 1.3 }
                else if path.starts_with("raw::") { 0.85 } else { 1. };
            let kind = match item.kind { Kind::Const => 0.6, Kind::Module => 1.15, Kind::Trait | Kind::Struct | Kind::Fn => 1.1, _ => 1. };
            (*id, s * level * kind * if item.is_unsafe { 0.75 } else { 1. })
        }).filter(|(_, s)| *s > 0.).collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| index.items[a.0].paths[0].cmp(&index.items[b.0].paths[0])));
        let best = ranked.first().map_or(0., |r| r.1);
        // For a compound symbol the terms in one Concept are alternatives.
        // A literal doc alias beats a partial token match (ACTION_OPEN_DOCUMENT
        // vs ACTION_CREATE_DOCUMENT). Preserve normal ranking among its owners.
        if !literal.is_empty() {
            ranked.sort_by_key(|(id, _)| !literal.contains(id));
        }
        let mut per_parent: HashMap<usize, usize> = HashMap::new();
        ranked.retain(|(id, s)| {
            let seen = per_parent.entry(index.items[*id].parent.unwrap_or(*id)).or_default();
            *seen += 1;
            *seen <= 4 && (*s > best * 0.12 || literal.contains(id))
        });
        let strong = ranked.iter().filter(|(_, s)| *s > best * 0.38).count();
        ranked.truncate(strong.max(4));
        ranked
    };
    let mut ranked = rank(&concepts);
    if concepts.len() > 1 {
        // "record and show progress" is several needs; keep the best answers to each.
        ranked.truncate(4);
        let mut each: Vec<_> = concepts.chunks(1).map(|c| rank(c).into_iter()).collect();
        for _ in 0..3 {
            for one in &mut each {
                let Some(next) = one.find(|(id, _)| !ranked.iter().any(|(r, _)| r == id)) else { continue };
                ranked.push(next);
            }
        }
    }
    let missing = concepts.iter()
        .filter(|c| !entries.iter().any(|e| c.terms.iter().any(|(t, _)| e.terms.get(t).is_some_and(|w| *w >= 9.))))
        .map(|c| c.typed.clone()).collect();
    (ranked, missing)
}

fn matches_path_suffix(candidate: &str, wanted: &str, fold: bool) -> bool {
    let candidate = candidate.as_bytes();
    let wanted = wanted.as_bytes();
    let Some(at) = candidate.len().checked_sub(wanted.len()) else { return false };
    let (prefix, suffix) = candidate.split_at(at);
    (prefix.is_empty() || prefix.ends_with(b"::"))
        && if fold { suffix.eq_ignore_ascii_case(wanted) } else { suffix == wanted }
}

fn normalize_path(path: &str) -> Option<&str> {
    let wanted = path.trim().trim_end_matches("()").trim_end_matches('!');
    let wanted = wanted.strip_prefix(super::index::CRATE).unwrap_or(wanted).trim_start_matches("::");
    (!wanted.is_empty() && !wanted.contains(char::is_whitespace)).then_some(wanted)
}

// The task table normally uses exact public paths. Scan candidate aliases
// once in display order and keep the same first match as find(...).first().
fn exact_task_positions<'a, 'p>(
    table: &'a [(String, Vec<String>)], aliases: impl Iterator<Item = (usize, &'p str)>,
) -> HashMap<&'a str, Option<usize>> {
    let mut exact: HashMap<_, _> = table.iter().flat_map(|(_, paths)| paths)
        .filter_map(|path| normalize_path(path)).map(|path| (path, None)).collect();
    let mut missing = exact.len();
    if missing != 0 {
        for (at, path) in aliases {
            if let Some(slot) = exact.get_mut(path).filter(|slot| slot.is_none()) {
                *slot = Some(at);
                missing -= 1;
                if missing == 0 { break; }
            }
        }
    }
    exact
}

/// Items whose path ends with `path`; exact case first.
pub fn find(index: &Index, path: &str) -> Vec<usize> {
    let Some(wanted) = normalize_path(path) else { return Vec::new() };
    let matches = |fold: bool| -> Vec<usize> {
        index.public().filter(|(_, i)| i.paths.iter()
            .any(|p| matches_path_suffix(p, wanted, fold))).map(|(id, _)| id).collect()
    };
    let full: Vec<usize> = index.public().filter(|(_, i)| i.paths.iter().any(|p| p == wanted)).map(|(id, _)| id).collect();
    if !full.is_empty() { return full }
    let exact = matches(false);
    if exact.is_empty() { matches(true) } else { exact }
}

/// Enums with a variant called `path`, or `Enum::Variant` with the enum's
/// path in front: a variant has no page of its own, its enum's page shows it.
pub fn variant(index: &Index, path: &str) -> Vec<usize> {
    let Some(wanted) = normalize_path(path) else { return Vec::new() };
    let (owner, name) = wanted.rsplit_once("::").map_or(("", wanted), |(o, n)| (o, n));
    let matches = |fold: bool| -> Vec<usize> {
        index.public().filter(|(_, i)| i.kind == Kind::Enum
            && i.variants.iter().any(|v| if fold { v.eq_ignore_ascii_case(name) } else { v == name })
            && (owner.is_empty() || i.paths.iter().any(|p| matches_path_suffix(p, owner, fold))))
            .map(|(id, _)| id).collect()
    };
    let exact = matches(false);
    // A lowercase word is a purpose (`camera`), not a variant name.
    if exact.is_empty() && name.chars().any(|c| c.is_ascii_uppercase()) { matches(true) } else { exact }
}

fn bigrams(text: &str) -> Vec<(char, char)> {
    let padded = std::iter::once(' ')
        .chain(text.chars().map(|c| c.to_ascii_lowercase()))
        .chain(std::iter::once(' '));
    padded.clone().zip(padded.skip(1)).collect()
}

pub fn nearest(index: &Index, query: &str, count: usize) -> Vec<usize> {
    let wanted = query.rsplit("::").next().unwrap_or(query);
    let mine = bigrams(wanted);
    let mut all: Vec<(usize, f32)> = index.public().map(|(id, i)| {
        let theirs = bigrams(&i.name);
        let shared = mine.iter().filter(|g| theirs.contains(g)).count() as f32;
        (id, 2. * shared / (mine.len() + theirs.len()) as f32)
    }).filter(|(_, s)| *s > 0.35).collect();
    all.sort_by(|a, b| b.1.total_cmp(&a.1));
    all.into_iter().take(count).map(|(id, _)| id).collect()
}

/// Matching headings in the guides, as `docs/file.md` and the heading text.
pub fn guides(index: &Index, query: &str) -> Vec<(String, String)> {
    let concepts = concepts(query);
    let query_tokens = query_terms(&concepts);
    let mut files = vec![index.root.join("README.md")];
    files.extend(fs::read_dir(index.root.join("docs")).into_iter().flatten().flatten().map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "md")));
    let (mut places, mut entries) = (Vec::new(), Vec::new());
    for file in files {
        let name = file.strip_prefix(&index.root).unwrap_or(&file).to_string_lossy().replace('\\', "/");
        for line in fs::read_to_string(&file).unwrap_or_default().lines() {
            if let Some(heading) = line.strip_prefix('#').map(|l| l.trim_start_matches('#')).filter(|l| l.starts_with(' ')) {
                places.push((name.clone(), heading.trim().to_string()));
                let mut e = Entry { terms: HashMap::new() };
                e.add(heading, 6., &query_tokens);
                entries.push(e);
            } else if let Some(e) = entries.last_mut().filter(|_| places.last().is_some_and(|p| p.0 == name)) {
                e.add(line, 0.8, &query_tokens);
            }
        }
    }
    let mut ranked: Vec<_> = score(&entries, &concepts).into_iter().zip(places).collect();
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
    ranked.into_iter().filter(|(s, _)| *s > 12.).take(2).map(|(_, p)| p).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index() -> Index {
        Index::load(&crate::default_library()).unwrap()
    }

    /// The exact public path, as `cargo api <path>` lists it first; no suffix
    /// or case-folded fallback, so a misspelled table entry cannot pass.
    fn exists_exactly(index: &Index, path: &str) -> bool {
        normalize_path(path).is_some_and(|wanted| {
            index.public().any(|(_, i)| i.paths.iter().any(|p| p == wanted))
        })
    }

    /// The task table is written by hand; renaming an item must not leave it behind.
    #[test]
    fn every_path_in_the_task_table_exists() {
        let index = index();
        let rows = tasks(&index);
        assert!(rows.len() > 15);
        for (purpose, paths) in rows {
            for path in paths {
                let near = find(&index, &path).iter().map(|&id| index.items[id].paths[0].clone()).collect::<Vec<_>>();
                assert!(exists_exactly(&index, &path), "AGENTS.md, {purpose}: {path} is not an exact public path; close matches: {near:?}");
            }
        }
    }

    /// llms.txt is the short index for AI assistants; its Items column must
    /// name real public paths, exactly as in the AGENTS.md table.
    #[test]
    fn every_path_in_llms_txt_exists() {
        let index = index();
        let text = fs::read_to_string(index.root.join("llms.txt")).unwrap();
        let mut checked = 0;
        for line in text.lines() {
            let Some(mut cells) = line.strip_prefix('|').map(|l| l.split('|')) else { continue };
            let purpose = cells.next().unwrap_or_default().trim();
            for path in cells.next().unwrap_or_default().split('`').skip(1).step_by(2) {
                assert!(exists_exactly(&index, path), "llms.txt, {purpose}: {path} is not an exact public path");
                checked += 1;
            }
        }
        assert!(checked > 20, "llms.txt lists only {checked} paths");
    }

    /// docs/capabilities.md names entry points inline; every Rust path in it
    /// (`a::B::c` or `macro!`) must be an exact public path.
    #[test]
    fn every_path_in_the_capability_list_exists() {
        let index = index();
        let text = fs::read_to_string(index.root.join("docs/capabilities.md")).unwrap();
        let rust_path = |t: &str| {
            let t = t.trim_end_matches('!');
            !t.is_empty() && t.split("::").all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
        };
        let paths: Vec<&str> = text.split('`').skip(1).step_by(2)
            .filter(|t| (t.contains("::") || t.ends_with('!')) && rust_path(t)).collect();
        assert!(paths.len() > 40, "docs/capabilities.md lists only {} paths", paths.len());
        for path in paths {
            assert!(exists_exactly(&index, path), "docs/capabilities.md: {path} is not an exact public path");
        }
    }

    #[test]
    fn old_names_lead_to_the_renamed_item() {
        let index = index();
        for (old, path, new) in [
            ("share_text", "ui::Ui::share_text", "ui::Ui::send_text"),
            ("installed_apps", "ui::Ui::installed_apps", "ui::Ui::installed_applications"),
            ("try_copy", "ui::Ui::try_copy", "ui::Ui::set_primary_clip"),
            ("VoiceInput", "audio::VoiceInput", "audio::AudioInputStream"),
            ("Picture", "ui::Picture", "ui::Bitmap"),
            ("open_settings", "ui::Ui::open_settings", "ui::Ui::start_activity"),
        ] {
            assert!(!exists_exactly(&index, path), "{path} is deprecated and must not be listed");
            let found = search(&index, old).0;
            let top = found.first().map(|(id, _)| index.items[*id].paths[0].as_str());
            assert_eq!(top, Some(new), "{old}");
        }
    }

    #[test]
    fn purposes_lead_to_the_right_item() {
        let index = index();
        // The CLI recommends exactly the first result. A related callback, a
        // different action, or a picker with a different arity is not enough.
        for (query, expected) in [
            ("file picker", "ui::Ui::open_document"),
            ("pick a file and read it", "ui::Ui::open_document"),
            ("open a file in another app", "ui::Ui::view_file"),
            ("ACTION_OPEN_DOCUMENT", "ui::Ui::open_document"),
            ("ACTION_CREATE_DOCUMENT", "ui::Ui::create_document_from_file"),
            ("save as", "ui::Ui::create_document_from_file"),
            ("export document", "ui::Ui::create_document_from_file"),
            ("android.content.Intent.ACTION_CREATE_DOCUMENT", "ui::Ui::create_document_from_file"),
            ("MediaStore.ACTION_PICK_IMAGES", "ui::Ui::pick_images"),
            ("PickVisualMedia", "ui::Ui::pick_images"),
            ("EXTRA_PICK_IMAGES_IN_ORDER", "ui::Ui::pick_multiple_images"),
            ("request notification permission", "ui::Ui::request_permissions"),
            ("post a notification", "ui::Ui::notify"),
        ] {
            let found = search(&index, query).0;
            assert_eq!(found.first().map(|(id, _)| index.items[*id].paths[0].as_str()), Some(expected), "{query}");
        }
        for (query, expected) in [
            ("record audio", "audio::AudioInputStream"),
            ("audio mixing", "audio::mix_stereo_pcm16"),
            ("join H.264 clips", "native::AvcSequence"),
            ("H.265 metadata", "native::video_clip_window"),
            ("HEVC preview", "native::VideoPreview"),
            ("join AVC and HEVC", "native::VideoSequence"),
            ("render RGBA frames", "native::encode_rgba_avc"),
            ("pick a file", "ui::Ui::open_document"),
            ("save a file where the user wants", "ui::Ui::create_document_from_file"),
            ("intercept traffic", "native::tun_relay"),
            ("ping a host", "native::net_probe::Probe::ping"),
            ("background work with progress", "task::Task"),
        ] {
            let found = search(&index, query).0;
            let top: Vec<_> = found.iter().take(4).map(|(id, _)| index.items[*id].paths[0].as_str()).collect();
            assert!(top.contains(&expected), "{query}: {top:?}");
        }
    }
}

#[cfg(test)]
mod scoring_storage_tests {
    use super::*;

    #[test]
    fn scratch_score_preserves_sorted_floating_point_ranking() {
        let groups = [
            vec![("read", 1.), ("input", 0.4), ("reader", 0.9)],
            vec![("read", 0.5), ("buffer", 1.), ("input", 0.2)],
            vec![("missing", 1.)],
        ];
        let concepts: Vec<Concept> = groups.into_iter().map(|terms| Concept {
            typed: String::new(),
            terms: terms.into_iter().map(|(term, weight)| (term.into(), weight)).collect(),
        }).collect();
        let mut entries = Vec::new();
        for i in 0..31 {
            let terms = ["read", "input", "reader", "buffer"].into_iter().enumerate()
                .filter(|(bit, _)| i & (1 << *bit) != 0)
                .map(|(bit, t)| (t.to_owned(), (7*i + bit) as f32 / 19.))
                .collect();
            entries.push(Entry { terms });
        }
        let actual = score(&entries, &concepts);
        let reference: Vec<_> = entries.iter().map(|entry| {
            let (mut total, mut matched) = (0., 0.);
            for concept in &concepts {
                let mut hits: Vec<f32> = concept.terms.iter().filter_map(|(term, weight)| {
                    let seen = entries.iter().filter(|e| e.terms.contains_key(term)).count() as f32;
                    let rarity = (1. + entries.len() as f32 / (1. + seen)).ln();
                    entry.terms.get(term).map(|f| f * weight * rarity)
                }).collect();
                hits.sort_by(|a, b| b.total_cmp(a));
                total += hits.first().unwrap_or(&0.) + hits.iter().skip(1).sum::<f32>() * 0.25;
                matched += f32::from(!hits.is_empty());
            }
            total * f32::powf(matched / concepts.len().max(1) as f32, 1.5)
        }).collect();
        assert!(actual.iter().zip(&reference).all(|(a, b)| a.to_bits() == b.to_bits()));
    }

    #[test]
    fn task_path_projection_keeps_first_exact_and_does_not_pick_suffix_candidates() {
        let table = vec![
            (
                "first".into(),
                ["lutin_android_bridge::native::foo()", "native::foo", "Foo", " ", "some thing"]
                    .into_iter().map(String::from).collect(),
            ),
            (
                "second".into(),
                ["ui::text!", "native::missing"].into_iter().map(String::from).collect(),
            ),
        ];
        let aliases = [(2, "other::native::foo"), (3, "native::foo"),
            (3, "short::foo"), (4, "native::foo"), (6, "ui::Text"), (7, "ui::text")];
        let exact = exact_task_positions(&table, aliases.into_iter());
        assert_eq!(exact.len(), 4);
        assert_eq!(exact["native::foo"], Some(3));
        assert_eq!(exact["ui::text"], Some(7));
        assert_eq!(exact["Foo"], None);
        assert_eq!(exact["native::missing"], None);
        for paths in table.iter().map(|(_, paths)| paths) {
            for wanted in paths.iter().filter_map(|p| normalize_path(p)) {
                assert_eq!(exact[wanted], aliases.iter().find(|(_, p)| *p == wanted).map(|(at, _)| *at));
            }
        }
    }

    #[test]
    fn borrowed_path_suffix_preserves_literal_and_ascii_fold_matches() {
        let names = ["", "X", "x", "::X", "AX", "a:X", "ns::X", "ns::x",
            "ns::AX", "ns::ÄX", "ns::äx", "中::功能", "😀::X", "ns::", "::::"];
        for candidate in names {
            for wanted in names {
                for fold in [false, true] {
                    let (p, w) = if fold {
                        (candidate.to_ascii_lowercase(), wanted.to_ascii_lowercase())
                    } else {
                        (candidate.to_owned(), wanted.to_owned())
                    };
                    assert_eq!(
                        matches_path_suffix(candidate, wanted, fold),
                        p == w || p.ends_with(&format!("::{w}")),
                        "{candidate:?}, {wanted:?}, fold={fold}",
                    );
                }
            }
        }
    }

    #[test]
    fn char_bigrams_match_previous_padded_strings_in_order() {
        for text in ["", "A", "ABAB", "Date_UTF", "İUnicode", "Σ中😀", "contains spaces"] {
            let padded: Vec<char> = format!(" {} ", text.to_ascii_lowercase()).chars().collect();
            let expected: Vec<String> = padded.windows(2).map(|w| w.iter().collect()).collect();
            let actual: Vec<String> = bigrams(text).into_iter().map(|(a,b)| [a,b].into_iter().collect()).collect();
            assert_eq!(actual, expected);
        }
    }
}

#[cfg(test)]
#[test]
fn ascii_token_runs_keep_scalar_case_and_unicode_separator_semantics() {
    fn reference(text: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut word = String::new();
        let chars: Vec<char> = text.chars().collect();
        for (i, &c) in chars.iter().enumerate() {
            let boundary = c.is_ascii_uppercase()
                && (i > 0 && !chars[i - 1].is_ascii_uppercase()
                    || chars.get(i + 1).is_some_and(char::is_ascii_lowercase));
            if (!c.is_ascii_alphanumeric() || boundary) && !word.is_empty() {
                out.push(stem(&std::mem::take(&mut word)));
            }
            if c.is_ascii_alphanumeric() { word.push(c); }
        }
        if !word.is_empty() { out.push(stem(&word)); }
        out
    }
    for first in 0..=127u8 {
        for second in 0..=127u8 {
            let text = format!("X{}{}a", char::from(first), char::from(second));
            assert_eq!(tokens(&text), reference(&text), "{text:?}");
        }
    }
    let alphabet = ['a','A','Z','z','7','_','-','é','中','😀','İ','Σ','\u{10ffff}','\n',' '];
    let mut state = 0x7b4d39a1u32;
    for len in 0..256 {
        let text: String = (0..len).map(|_| {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            alphabet[state as usize % alphabet.len()]
        }).collect();
        assert_eq!(tokens(&text), reference(&text), "{text:?}");
    }
    for text in ["URLReader", "readHTTPResponse", "foo_bar42", "API中Rust", "queries running processed classes", &"ReadHTTPResponse 中 case_words.".repeat(2048)] {
        assert_eq!(tokens(text), reference(text));
    }
}

#[cfg(test)]
#[test]
fn query_term_projection_preserves_weights_and_concept_scores() {
    for query in ["image widget", "read", "save document", "RGB rgba RGB",
        "unmatched", "how do I", "", "中文😀", "Unicode UTF_8 read"] {
        let concepts = concepts(query);
        let wanted = query_terms(&concepts);
        let mut expected = Vec::new();
        let mut actual = Vec::new();
        for i in 0..64 {
            let mut old = Entry { terms: HashMap::new() };
            let mut new = Entry { terms: HashMap::new() };
            for (j, (text, weight)) in [
                ("a Widget displays an RGB image image 图片😀", 10.),
                ("RGB visible image read", 14.),
                ("read UTF_8 documents and save documents", 5.),
                ("widget panel unicode document", 1.8),
                ("unrelated integration geometry", 0.6),
            ].into_iter().enumerate() {
                if i & (1 << j) == 0 { continue }
                for token in tokens(text) {
                    let slot = old.terms.entry(token).or_default();
                    *slot = slot.max(weight) + slot.min(weight) * 0.15;
                }
                new.add(text, weight, &wanted);
            }
            assert!(new.terms.keys().all(|t| wanted.contains(t.as_str())));
            for term in &wanted {
                assert_eq!(new.terms.get(*term).map(|v| v.to_bits()),
                    old.terms.get(*term).map(|v| v.to_bits()));
            }
            expected.push(old);
            actual.push(new);
        }
        let compare = |c: &[Concept]| {
            assert!(score(&actual, c).iter().zip(score(&expected, c))
                .all(|(a, b)| a.to_bits() == b.to_bits()));
        };
        compare(&concepts);
        for c in concepts.chunks(1) { compare(c); }
    }
}

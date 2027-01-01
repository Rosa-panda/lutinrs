//! Build an index of the library's public API straight from its source, so
//! that answers always match the checkout the caller compiles against.
use proc_macro2::{Delimiter, TokenTree};
use quote::ToTokens;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque},
    fs,
    path::{Path, PathBuf},
};
use syn::{punctuated::Punctuated, spanned::Spanned, Meta, Token};

pub const CRATE: &str = "lutin_android_bridge";
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Module,
    Macro,
    Trait,
    Struct,
    Enum,
    Type,
    Fn,
    Method,
    Const,
}

pub struct Item {
    pub kind: Kind,
    pub name: String,
    /// Paths a caller can write, without the crate name, shortest first.
    pub paths: Vec<String>,
    /// For methods, the type or trait that owns them.
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub signature: String,
    pub doc: String,
    /// The defining module's own `//!` documentation.
    pub module_doc: String,
    pub aliases: Vec<String>,
    pub traits: BTreeSet<String>,
    pub returns: String,
    pub is_unsafe: bool,
    pub required: bool,
    pub features: BTreeSet<String>,
    pub android_only: bool,
    pub permissions: BTreeSet<String>,
    pub min_api: Option<u32>,
    /// For enums, the variant names, so `cargo api Variant` finds its enum.
    pub variants: Vec<String>,
    pub file: PathBuf,
    pub line: usize,
    cfgs: Vec<Meta>,
}

#[derive(Clone)]
enum Target {
    Module(usize),
    Item(usize),
}
struct Use {
    segments: Vec<String>,
    name: String,
    glob: bool,
    public: bool,
    cfgs: Vec<Meta>,
}
struct Module {
    parent: usize,
    item: usize,
    names: Vec<(String, Target, bool)>,
    uses: Vec<Use>,
}
struct PendingImpl {
    module: usize,
    target: Vec<String>,
    trait_name: Option<String>,
    methods: Vec<Item>,
}

pub struct Index {
    pub root: PathBuf,
    pub items: Vec<Item>,
    /// Modules whose file is missing or does not parse, e.g. mid-edit.
    pub unreadable: Vec<String>,
}

pub struct Source {
    text: String,
    file: PathBuf,
}
impl Source {
    fn slice(&self, range: std::ops::Range<usize>) -> &str {
        self.text.get(range).unwrap_or_default()
    }
}

#[derive(Default)]
struct Builder {
    modules: Vec<Module>,
    items: Vec<Item>,
    impls: Vec<PendingImpl>,
    unreadable: Vec<String>,
}

impl Index {
    pub fn load(root: &Path) -> Result<Self> {
        let entry = root.join("src/lib.rs");
        if !entry.is_file() {
            return Err(format!(
                "{} is not a LutinRS checkout; pass its directory with --library",
                root.display()
            )
            .into());
        }
        let mut b = Builder::default();
        b.file(root, &entry, &entry.with_file_name(""), None, String::new(), &[], Vec::new())?;
        b.attach_impls();
        b.publish();
        let mut items = b.items;
        for item in &mut items {
            item.features = features(&item.cfgs);
            item.android_only = !item.cfgs.iter().all(|c| holds(c, "windows", None));
        }
        inherit(&mut items);
        Ok(Self { root: root.into(), items, unreadable: b.unreadable })
    }

    pub fn public(&self) -> impl Iterator<Item = (usize, &Item)> {
        self.items.iter().enumerate().filter(|(_, i)| !i.paths.is_empty())
    }
}

/// Methods get their paths and requirements from the owning type.
fn inherit(items: &mut [Item]) {
    for id in 0..items.len() {
        let Some(parent) = items[id].parent else { continue };
        // Builder creates each owner before its trait/impl methods.
        // Borrow the two disjoint items directly: no intermediate copies
        // of the owner's paths or complete feature-set allocation.
        let (earlier, rest) = items.split_at_mut(id);
        let owner = &mut earlier[parent];
        let item = &mut rest[0];
        item.paths = owner.paths.iter().map(|p| format!("{p}::{}", item.name)).collect();
        item.features.extend(owner.features.iter().cloned());
        item.android_only |= owner.android_only;
        if !item.paths.is_empty() {
            owner.children.push(id);
        }
    }
}

impl Builder {
    /// `dir` is where this file's own child modules live.
    #[allow(clippy::too_many_arguments)]
    fn file(
        &mut self, root: &Path, path: &Path, dir: &Path, parent: Option<usize>,
        name: String, attrs: &[syn::Attribute], cfgs: Vec<Meta>,
    ) -> Result<usize> {
        let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let parsed = syn::parse_file(&text).map_err(|e| {
            format!("{}:{}: {e}", path.display(), e.span().start().line)
        })?;
        let source = Source { text, file: path.strip_prefix(root).unwrap_or(path).into() };
        let doc = [documentation(attrs), documentation(&parsed.attrs)]
            .iter().filter(|d| !d.is_empty()).cloned().collect::<Vec<_>>().join("\n\n");
        let id = self.module(&source, parent, name, doc, 1, cfgs.clone());
        let here = path.parent().unwrap_or(root);
        self.contents(root, &source, id, here, dir, parsed.items, &cfgs)?;
        Ok(id)
    }

    fn module(
        &mut self, source: &Source, parent: Option<usize>, name: String,
        doc: String, line: usize, cfgs: Vec<Meta>,
    ) -> usize {
        let id = self.modules.len();
        let mut item = blank(Kind::Module, name.clone(), source, line, cfgs);
        item.signature = format!("mod {name}");
        item.module_doc = doc.clone();
        item.doc = doc;
        self.items.push(item);
        self.modules.push(Module {
            parent: parent.unwrap_or(id),
            item: self.items.len() - 1,
            names: Vec::new(),
            uses: Vec::new(),
        });
        id
    }

    /// `here` resolves `#[path]`, `dir` resolves plain `mod name;`.
    #[allow(clippy::too_many_arguments)]
    fn contents(
        &mut self, root: &Path, source: &Source, module: usize, here: &Path,
        dir: &Path, contents: Vec<syn::Item>, outer: &[Meta],
    ) -> Result<()> {
        let mut local_macros = HashMap::new();
        for item in contents {
            let attrs = attributes(&item);
            let mut cfgs = outer.to_vec();
            cfgs.extend(conditions(attrs));
            if !cfgs.iter().all(|c| holds(c, "android", None)) || hidden(attrs) {
                continue;
            }
            let line = item.span().start().line;
            match item {
                syn::Item::Mod(m) => {
                    let name = m.ident.to_string();
                    let child = if let Some((_, items)) = m.content {
                        let id = self.module(source, Some(module), name.clone(), documentation(&m.attrs), line, cfgs.clone());
                        self.contents(root, source, id, here, &dir.join(&name), items, &cfgs)?;
                        id
                    } else {
                        let (path, inner) = if let Some(custom) = path_attribute(&m.attrs) {
                            let path = lexical(&here.join(custom));
                            let inner = path.parent().unwrap_or(here).to_path_buf();
                            (path, inner)
                        } else {
                            let nested = dir.join(&name);
                            let flat = dir.join(format!("{name}.rs"));
                            (if flat.is_file() { flat } else { nested.join("mod.rs") }, nested)
                        };
                        // Someone may be halfway through editing this file; the rest still helps.
                        match self.file(root, &path, &inner, Some(module), name.clone(), &m.attrs, cfgs) {
                            Ok(id) => id,
                            Err(_) => {
                                self.unreadable.push(name);
                                continue;
                            }
                        }
                    };
                    let public = is_public(&m.vis);
                    self.modules[module].names.push((name, Target::Module(child), public));
                }
                syn::Item::Use(u) => {
                    let public = is_public(&u.vis);
                    flatten(&u.tree, Vec::new(), &mut |segments, name, glob| {
                        self.modules[module].uses.push(Use { segments, name, glob, public, cfgs: cfgs.clone() });
                    });
                }
                syn::Item::Impl(i) => self.implementation(source, module, &i, &cfgs, &local_macros),
                syn::Item::Macro(m) => {
                    let Some(name) = m.ident.as_ref().map(ToString::to_string) else {
                        self.generated_enum(source, module, &m, line, cfgs, &local_macros);
                        continue;
                    };
                    if m.attrs.iter().any(|a| a.path().is_ident("macro_export")) {
                        let mut item = described(Kind::Macro, name.clone(), &m.attrs, source, line, cfgs);
                        item.signature = macro_arms(&name, m.mac.tokens.clone());
                        self.items.push(item);
                        // Exported macros live at the crate root wherever they are written.
                        let id = self.items.len() - 1;
                        self.modules[0].names.push((name, Target::Item(id), true));
                    } else {
                        local_macros.insert(name, m.mac.tokens);
                    }
                }
                other => self.definition(source, module, other, line, cfgs),
            }
        }
        Ok(())
    }

    fn definition(&mut self, source: &Source, module: usize, item: syn::Item, line: usize, cfgs: Vec<Meta>) {
        let make = |kind, ident: &syn::Ident, attrs: &[syn::Attribute], signature: String| {
            let mut item = described(kind, ident.to_string(), attrs, source, line, cfgs.clone());
            item.signature = signature;
            item
        };
        let mut members = Vec::new();
        let (public, built) = match &item {
            syn::Item::Fn(f) => {
                let mut built = make(Kind::Fn, &f.sig.ident, &f.attrs, signature(source, &f.vis, &f.sig));
                finish_fn(&mut built, &f.sig, source.slice(f.block.span().byte_range()));
                (is_public(&f.vis), built)
            }
            syn::Item::Struct(s) => {
                let head = &source.slice(s.span().byte_range());
                (is_public(&s.vis), make(Kind::Struct, &s.ident, &s.attrs, structure(source, s, head)))
            }
            syn::Item::Enum(e) => {
                let start = e.vis.span().byte_range().start;
                let end = e.span().byte_range().end;
                let mut built = make(Kind::Enum, &e.ident, &e.attrs, dedent(source.slice(start..end)));
                built.variants = e.variants.iter().filter(|v| !hidden(&v.attrs) && conditions(&v.attrs).iter().all(|c| holds(c, "android", None)))
                    .map(|v| v.ident.to_string()).collect();
                (is_public(&e.vis), built)
            }
            syn::Item::Type(t) => {
                let start = t.vis.span().byte_range().start;
                (is_public(&t.vis), make(Kind::Type, &t.ident, &t.attrs, compact(source.slice(start..t.span().byte_range().end))))
            }
            syn::Item::Const(c) => {
                let start = c.vis.span().byte_range().start;
                let text = compact(source.slice(start..c.span().byte_range().end));
                (is_public(&c.vis), make(Kind::Const, &c.ident, &c.attrs, short(&text, 160)))
            }
            syn::Item::Static(c) => {
                let start = c.vis.span().byte_range().start;
                let text = compact(source.slice(start..c.ty.span().byte_range().end));
                (is_public(&c.vis), make(Kind::Const, &c.ident, &c.attrs, text))
            }
            syn::Item::Trait(t) => {
                let start = t.vis.span().byte_range().start;
                let end = t.brace_token.span.open().byte_range().start;
                for member in &t.items {
                    let syn::TraitItem::Fn(f) = member else { continue };
                    if hidden(&f.attrs) { continue }
                    let range = f.sig.span().byte_range();
                    let mut m = described(Kind::Method, f.sig.ident.to_string(), &f.attrs, source, f.span().start().line, cfgs.clone());
                    m.cfgs.extend(conditions(&f.attrs));
                    m.signature = compact(source.slice(range));
                    m.required = f.default.is_none();
                    finish_fn(&mut m, &f.sig, "");
                    members.push(m);
                }
                (is_public(&t.vis), make(Kind::Trait, &t.ident, &t.attrs, compact(source.slice(start..end))))
            }
            _ => return,
        };
        let name = built.name.clone();
        self.items.push(built);
        let id = self.items.len() - 1;
        self.modules[module].names.push((name, Target::Item(id), public));
        for mut m in members {
            m.parent = Some(id);
            self.items.push(m);
        }
    }

    fn implementation(
        &mut self, source: &Source, module: usize, i: &syn::ItemImpl, cfgs: &[Meta],
        macros: &HashMap<String, proc_macro2::TokenStream>,
    ) {
        let mut ty = &*i.self_ty;
        while let syn::Type::Reference(r) = ty { ty = &r.elem; }
        let syn::Type::Path(path) = ty else { return };
        let target = path.path.segments.iter().map(|s| s.ident.to_string()).collect();
        let trait_name = i.trait_.as_ref().map(|(not, path, _)| {
            let name = path.segments.last().map(|s| s.ident.to_string()).unwrap_or_default();
            if not.is_some() { format!("!{name}") } else { name }
        });
        let mut pending = PendingImpl { module, target, trait_name, methods: Vec::new() };
        if pending.trait_name.is_none() {
            for member in &i.items {
                self.member(source, member, cfgs, &mut pending.methods);
                // `name!();` inside an impl, defined in this file without parameters.
                let syn::ImplItem::Macro(call) = member else { continue };
                let expansion = call.mac.path.get_ident()
                    .and_then(|n| macros.get(&n.to_string())).cloned().and_then(only_body);
                let Some(body) = expansion else { continue };
                if let Ok(parsed) = syn::parse2::<syn::ItemImpl>(quote_impl(body)) {
                    for member in &parsed.items {
                        self.member(source, member, cfgs, &mut pending.methods);
                    }
                }
            }
        }
        self.impls.push(pending);
    }

    fn member(&self, source: &Source, member: &syn::ImplItem, cfgs: &[Meta], out: &mut Vec<Item>) {
        let (attrs, vis) = match member {
            syn::ImplItem::Fn(f) => (&f.attrs, &f.vis),
            syn::ImplItem::Const(c) => (&c.attrs, &c.vis),
            _ => return,
        };
        let mut all = cfgs.to_vec();
        all.extend(conditions(attrs));
        if !is_public(vis) || hidden(attrs) || !all.iter().all(|c| holds(c, "android", None)) {
            return;
        }
        let line = member.span().start().line;
        match member {
            syn::ImplItem::Fn(f) => {
                let mut m = described(Kind::Method, f.sig.ident.to_string(), attrs, source, line, all);
                m.signature = signature(source, vis, &f.sig);
                finish_fn(&mut m, &f.sig, source.slice(f.block.span().byte_range()));
                out.push(m);
            }
            syn::ImplItem::Const(c) => {
                let mut m = described(Kind::Const, c.ident.to_string(), attrs, source, line, all);
                let start = vis.span().byte_range().start;
                m.signature = short(&compact(source.slice(start..c.span().byte_range().end)), 160);
                out.push(m);
            }
            _ => {}
        }
    }

    /// `code_enum!(Name { 1 => A, 2 => B })`, a pattern used for platform constants.
    fn generated_enum(
        &mut self, source: &Source, module: usize, call: &syn::ItemMacro, line: usize,
        cfgs: Vec<Meta>, macros: &HashMap<String, proc_macro2::TokenStream>,
    ) {
        let known = call.mac.path.get_ident().and_then(|n| macros.get(&n.to_string()));
        if !known.is_some_and(|body| compact(&body.to_string()).contains("pub enum $")) { return }
        let mut tokens = call.mac.tokens.clone().into_iter();
        let (Some(TokenTree::Ident(name)), Some(TokenTree::Group(body))) = (tokens.next(), tokens.next()) else { return };
        let variants: Vec<_> = body.stream().into_iter()
            .filter_map(|t| match t { TokenTree::Ident(i) => Some(i.to_string()), _ => None }).collect();
        let mut item = described(Kind::Enum, name.to_string(), &call.attrs, source, line, cfgs);
        item.signature = format!("pub enum {name} {{ {}, Other(..) }}", variants.join(", "));
        item.variants = variants;
        self.items.push(item);
        let id = self.items.len() - 1;
        self.modules[module].names.push((name.to_string(), Target::Item(id), true));
    }

    fn resolve(&self, module: usize, path: &[String], seen: &mut HashSet<(usize, String)>) -> Vec<Target> {
        let Some((first, rest)) = path.split_first() else { return vec![Target::Module(module)] };
        match first.as_str() {
            "crate" | CRATE => return self.resolve(0, rest, seen),
            "self" => return self.resolve(module, rest, seen),
            "super" => return self.resolve(self.modules[module].parent, rest, seen),
            _ => {}
        }
        if !seen.insert((module, path.join("::"))) { return Vec::new() }
        let mut found: Vec<Target> = self.modules[module].names.iter()
            .filter(|(name, ..)| name == first).map(|(_, t, _)| t.clone()).collect();
        for u in &self.modules[module].uses {
            if !u.glob && u.name == *first {
                found.extend(self.resolve(module, &u.segments, seen));
            }
        }
        if found.is_empty() {
            for u in self.modules[module].uses.iter().filter(|u| u.glob) {
                for t in self.resolve(module, &u.segments, seen) {
                    if let Target::Module(m) = t { found.extend(self.resolve(m, &path[..1], seen)); }
                }
            }
        }
        if rest.is_empty() { return found }
        found.into_iter().flat_map(|t| match t {
            Target::Module(m) => self.resolve(m, rest, seen),
            Target::Item(_) => Vec::new(),
        }).collect()
    }

    fn attach_impls(&mut self) {
        for pending in std::mem::take(&mut self.impls) {
            let owners: BTreeSet<usize> = self.resolve(pending.module, &pending.target, &mut HashSet::new())
                .into_iter().filter_map(|t| match t { Target::Item(i) => Some(i), _ => None }).collect();
            let Some(&owner) = owners.iter().next() else { continue };
            if let Some(name) = pending.trait_name { self.items[owner].traits.insert(name); }
            for mut m in pending.methods {
                m.parent = Some(owner);
                self.items.push(m);
            }
        }
    }

    /// Walk only what a caller can reach and record every path that works.
    fn publish(&mut self) {
        let mut queue = VecDeque::from([(0usize, String::new())]);
        let mut visited = HashSet::new();
        let mut paths: BTreeMap<usize, Vec<String>> = BTreeMap::new();
        while let Some((module, prefix)) = queue.pop_front() {
            if !visited.insert(module) { continue }
            let mut reachable = Vec::new();
            for (name, target, public) in &self.modules[module].names {
                if *public { reachable.push((name.clone(), target.clone(), Vec::new())); }
            }
            for u in self.modules[module].uses.iter().filter(|u| u.public) {
                for target in self.resolve(module, &u.segments, &mut HashSet::new()) {
                    if !u.glob {
                        reachable.push((u.name.clone(), target, u.cfgs.clone()));
                    } else if let Target::Module(m) = target {
                        for (name, target, public) in &self.modules[m].names {
                            if *public { reachable.push((name.clone(), target.clone(), u.cfgs.clone())); }
                        }
                    }
                }
            }
            for (name, target, cfgs) in reachable {
                let path = if prefix.is_empty() { name } else { format!("{prefix}::{name}") };
                match target {
                    Target::Module(m) => {
                        paths.entry(self.modules[m].item).or_default().push(path.clone());
                        queue.push_back((m, path));
                    }
                    Target::Item(i) => {
                        let list = paths.entry(i).or_default();
                        if list.is_empty() { self.items[i].cfgs.extend(cfgs); }
                        if !list.contains(&path) { list.push(path); }
                    }
                }
            }
        }
        for (item, mut list) in paths {
            list.sort_by_key(|p| p.matches("::").count());
            self.items[item].paths = list;
        }
    }
}

fn blank(kind: Kind, name: String, source: &Source, line: usize, cfgs: Vec<Meta>) -> Item {
    Item {
        kind, name, line, cfgs,
        paths: Vec::new(), parent: None, children: Vec::new(), signature: String::new(),
        doc: String::new(), module_doc: String::new(), aliases: Vec::new(), traits: BTreeSet::new(),
        returns: String::new(), is_unsafe: false, required: false, features: BTreeSet::new(),
        android_only: false, permissions: BTreeSet::new(), min_api: None, variants: Vec::new(), file: source.file.clone(),
    }
}
fn described(
    kind: Kind, name: String, attrs: &[syn::Attribute], source: &Source, line: usize, cfgs: Vec<Meta>,
) -> Item {
    let mut item = blank(kind, name, source, line, cfgs);
    item.doc = documentation(attrs);
    item.aliases = aliases(attrs);
    item.min_api = api_in_text(&item.doc);
    item.permissions = permissions(&item.doc);
    item
}
fn finish_fn(item: &mut Item, sig: &syn::Signature, body: &str) {
    item.is_unsafe = sig.unsafety.is_some();
    if let syn::ReturnType::Type(_, ty) = &sig.output {
        item.returns = compact(&quote_type(ty));
    }
    // An early `if android_api_level() < N` guard is authoritative.
    if let Some((_, tail)) = body.split_once("android_api_level()") {
        let mut end = tail.len().min(48);
        while !tail.is_char_boundary(end) { end -= 1; }
        if let Some((_, number)) = tail[..end].split_once('<') {
            item.min_api = leading_number(number.trim_start()).or(item.min_api);
        }
    }
    for part in body.split("android.permission.").skip(1) {
        item.permissions.insert(part.chars().take_while(|c| c.is_ascii_uppercase() || *c == '_').collect());
    }
}
fn quote_type(ty: &syn::Type) -> String {
    ty.to_token_stream().to_string()
}
fn quote_impl(body: proc_macro2::TokenStream) -> proc_macro2::TokenStream {
    let mut out: proc_macro2::TokenStream = "impl Generated".parse().unwrap_or_default();
    out.extend([TokenTree::Group(proc_macro2::Group::new(Delimiter::Brace, body))]);
    out
}
fn only_body(tokens: proc_macro2::TokenStream) -> Option<proc_macro2::TokenStream> {
    let groups: Vec<_> = tokens.into_iter().filter_map(|t| match t { TokenTree::Group(g) => Some(g), _ => None }).collect();
    match &groups[..] {
        [matcher, body] if matcher.stream().is_empty() => Some(body.stream()),
        _ => None,
    }
}
fn macro_arms(name: &str, tokens: proc_macro2::TokenStream) -> String {
    let mut arms = Vec::new();
    let mut matcher = true;
    for token in tokens {
        if let TokenTree::Group(g) = token {
            if matcher { arms.push(format!("{name}!({})", compact(&g.stream().to_string()).replace("$ ", "$").replace(" : ", ": "))); }
            matcher = !matcher;
        }
    }
    arms.join("\n")
}
fn signature(source: &Source, vis: &syn::Visibility, sig: &syn::Signature) -> String {
    let start = vis.span().byte_range().start;
    compact(source.slice(start..sig.span().byte_range().end))
}
fn structure(source: &Source, s: &syn::ItemStruct, whole: &str) -> String {
    let start = s.vis.span().byte_range().start;
    match &s.fields {
        syn::Fields::Named(fields) => {
            let open = fields.brace_token.span.open().byte_range().start;
            let mut out = format!("{} {{", compact(source.slice(start..open)));
            let mut private = 0;
            for f in &fields.named {
                if !is_public(&f.vis) { private += 1; continue }
                for line in documentation(&f.attrs).lines() { out += &format!("\n    /// {line}"); }
                let from = f.vis.span().byte_range().start;
                out += &format!("\n    {},", compact(source.slice(from..f.span().byte_range().end)));
            }
            if private > 0 { out += "\n    // private fields; see `Get` below"; }
            out + "\n}"
        }
        syn::Fields::Unnamed(fields) if !fields.unnamed.iter().all(|f| is_public(&f.vis)) => {
            let open = fields.paren_token.span.open().byte_range().start;
            format!("{}(/* private */);", compact(source.slice(start..open)))
        }
        _ => compact(start.checked_sub(s.span().byte_range().start).and_then(|at| whole.get(at..)).unwrap_or(whole)),
    }
}

pub fn compact(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for word in text.split_whitespace() {
        let glue = out.ends_with('(') || word.starts_with(')') || word.starts_with(',') || out.is_empty();
        if word.starts_with(')') && out.ends_with(',') { out.pop(); }
        if !glue { out.push(' '); }
        out.push_str(word);
    }
    out
}
pub fn short(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit { return text.into() }
    text.chars().take(limit).chain(['…']).collect()
}
fn dedent(text: &str) -> String {
    text.lines().map(str::trim_end).collect::<Vec<_>>().join("\n")
}

fn is_public(vis: &syn::Visibility) -> bool { matches!(vis, syn::Visibility::Public(_)) }
fn attributes(item: &syn::Item) -> &[syn::Attribute] {
    use syn::Item::*;
    match item {
        Const(i) => &i.attrs, Enum(i) => &i.attrs, Fn(i) => &i.attrs, Impl(i) => &i.attrs,
        Macro(i) => &i.attrs, Mod(i) => &i.attrs, Static(i) => &i.attrs, Struct(i) => &i.attrs,
        Trait(i) => &i.attrs, Type(i) => &i.attrs, Use(i) => &i.attrs, _ => &[],
    }
}
fn documentation(attrs: &[syn::Attribute]) -> String {
    let mut lines = Vec::new();
    for a in attrs {
        if let Meta::NameValue(syn::MetaNameValue { path, value: syn::Expr::Lit(lit), .. }) = &a.meta {
            if let (true, syn::Lit::Str(s)) = (path.is_ident("doc"), &lit.lit) {
                for line in s.value().split('\n') {
                    lines.push(line.strip_prefix(' ').unwrap_or(line).trim_end().to_string());
                }
            }
        }
    }
    lines.join("\n").trim_matches('\n').to_string()
}
/// `#[doc(alias = "x")]` and `#[doc(alias("x", "y"))]`.
fn aliases(attrs: &[syn::Attribute]) -> Vec<String> {
    let mut out = Vec::new();
    for a in attrs.iter().filter(|a| a.path().is_ident("doc")) {
        let Meta::List(list) = &a.meta else { continue };
        let text = list.tokens.to_string();
        if !text.trim_start().starts_with("alias") { continue }
        out.extend(text.split('"').skip(1).step_by(2).map(String::from));
    }
    out
}
/// `#[doc(hidden)]` and `#[deprecated]` items stay out of the index, so only
/// current names are suggested. A renamed item carries its old name as
/// `#[doc(alias)]`, which still finds it.
fn hidden(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().is_ident("deprecated")
            || matches!(&a.meta, Meta::List(l) if a.path().is_ident("doc") && l.tokens.to_string() == "hidden")
    })
}
fn path_attribute(attrs: &[syn::Attribute]) -> Option<String> {
    attrs.iter().find_map(|a| match &a.meta {
        Meta::NameValue(syn::MetaNameValue { path, value: syn::Expr::Lit(lit), .. }) if path.is_ident("path") => {
            if let syn::Lit::Str(s) = &lit.lit { Some(s.value()) } else { None }
        }
        _ => None,
    })
}
fn flatten(tree: &syn::UseTree, mut prefix: Vec<String>, out: &mut dyn FnMut(Vec<String>, String, bool)) {
    match tree {
        syn::UseTree::Path(p) => {
            prefix.push(p.ident.to_string());
            flatten(&p.tree, prefix, out);
        }
        syn::UseTree::Name(n) => {
            let name = n.ident.to_string();
            if name == "self" {
                let name = prefix.last().cloned().unwrap_or_default();
                out(prefix, name, false);
            } else {
                prefix.push(name.clone());
                out(prefix, name, false);
            }
        }
        syn::UseTree::Rename(r) => {
            if r.ident != "self" { prefix.push(r.ident.to_string()); }
            out(prefix, r.rename.to_string(), false);
        }
        syn::UseTree::Glob(_) => out(prefix, String::new(), true),
        syn::UseTree::Group(g) => g.items.iter().for_each(|t| flatten(t, prefix.clone(), out)),
    }
}

fn conditions(attrs: &[syn::Attribute]) -> Vec<Meta> {
    attrs.iter().filter(|a| a.path().is_ident("cfg")).filter_map(|a| a.parse_args().ok()).collect()
}
/// Evaluate a cfg for a release build with every feature except `without`.
fn holds(cfg: &Meta, os: &str, without: Option<&str>) -> bool {
    match cfg {
        Meta::Path(p) => p.is_ident("unix") && os != "windows",
        Meta::NameValue(v) => {
            let syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(value), .. }) = &v.value else { return true };
            let value = value.value();
            match v.path.get_ident().map(ToString::to_string).as_deref() {
                Some("target_os") => value == os,
                Some("feature") => without != Some(value.as_str()),
                Some("target_arch") => value == "aarch64",
                Some("target_pointer_width") => value == "64",
                Some("target_env") => false,
                _ => true,
            }
        }
        Meta::List(l) => {
            let inner = l.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated).unwrap_or_default();
            match l.path.get_ident().map(ToString::to_string).as_deref() {
                Some("all") => inner.iter().all(|m| holds(m, os, without)),
                Some("any") => inner.iter().any(|m| holds(m, os, without)),
                Some("not") => !inner.iter().any(|m| holds(m, os, without)),
                _ => true,
            }
        }
    }
}
fn features(cfgs: &[Meta]) -> BTreeSet<String> {
    let mut named = BTreeSet::new();
    for cfg in cfgs {
        let text = cfg.to_token_stream().to_string();
        for part in text.split("feature = \"").skip(1) {
            named.extend(part.split('"').next().map(String::from));
        }
    }
    named.retain(|f| !cfgs.iter().all(|c| holds(c, "android", Some(f))));
    named
}

fn leading_number(text: &str) -> Option<u32> {
    let digits: String = text.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok().filter(|n| (21..=60).contains(n))
}
/// The first "API 29+", "before API 30" or "Android 13+" in a doc comment.
pub fn api_in_text(text: &str) -> Option<u32> {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    for (at, word, release) in flat.match_indices("API").map(|(i, _)| (i, 3, false))
        .chain(flat.match_indices("Android").map(|(i, _)| (i, 7, true)))
    {
        let after = flat[at + word..].trim_start_matches([' ', '-']);
        let digits = after.len() - after.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let Ok(number) = after[..digits].parse::<u32>() else { continue };
        let tail = &after[digits..];
        let before = flat[..at].trim_end().rsplit(' ').next().unwrap_or("").trim_start_matches('(').to_ascii_lowercase();
        let floor = tail.starts_with('+') || tail.starts_with(" or newer") || tail.starts_with(" or later")
            || ["below", "before", "requires", "from", "since", "until"].contains(&before.as_str());
        let api = match (release, number) {
            (false, n) => n,
            (true, 10..=12) => number + 19,
            (true, 13..=20) => number + 20,
            _ => continue,
        };
        if floor && (21..=60).contains(&api) { return Some(api) }
    }
    None
}
fn permissions(text: &str) -> BTreeSet<String> {
    const VERBS: [&str; 13] = ["RECORD_", "READ_", "WRITE_", "ACCESS_", "CHANGE_", "MANAGE_", "POST_", "BIND_", "FOREGROUND_SERVICE", "MODIFY_", "BLUETOOTH_", "QUERY_ALL", "NEARBY_"];
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|w| ["CAMERA", "INTERNET", "VIBRATE", "WAKE_LOCK"].contains(w)
            || (w.len() > 8 && VERBS.iter().any(|v| w.starts_with(v)) && w.bytes().all(|b| b.is_ascii_uppercase() || b == b'_')))
        .map(String::from).collect()
}

#[cfg(test)]
#[test]
fn inherited_method_metadata_preserves_owner_order_and_hidden_methods() {
    let source = Source { text: String::new(), file: PathBuf::from("synthetic.rs") };
    let mut owner = blank(Kind::Trait, "Widget".into(), &source, 1, Vec::new());
    owner.paths = ["Widget".into(), "outer::Widget".into(), "中文::Widget".into()].into();
    owner.features = ["alpha".into(), "beta".into()].into();
    owner.android_only = true;
    let mut first = blank(Kind::Method, "first".into(), &source, 2, Vec::new());
    first.parent = Some(0);
    first.features = ["beta".into(), "gamma".into()].into();
    let mut hidden = blank(Kind::Struct, "Hidden".into(), &source, 3, Vec::new());
    hidden.features.insert("hidden".into());
    let mut unlisted = blank(Kind::Method, "unlisted".into(), &source, 4, Vec::new());
    unlisted.parent = Some(2);
    let mut second = blank(Kind::Method, "第二".into(), &source, 5, Vec::new());
    second.parent = Some(0);
    let mut items = [owner, first, hidden, unlisted, second];
    inherit(&mut items);
    assert_eq!(items[0].children, [1, 4]);
    assert_eq!(items[1].paths, ["Widget::first", "outer::Widget::first", "中文::Widget::first"]);
    assert_eq!(items[1].features.iter().map(String::as_str).collect::<Vec<_>>(), ["alpha", "beta", "gamma"]);
    assert!(items[1].android_only);
    assert!(items[2].children.is_empty());
    assert!(items[3].paths.is_empty());
    assert_eq!(items[3].features.iter().map(String::as_str).collect::<Vec<_>>(), ["hidden"]);
    assert!(!items[3].android_only);
    assert_eq!(items[4].paths, ["Widget::第二", "outer::Widget::第二", "中文::Widget::第二"]);
    assert!(items[4].android_only);
}

/// Drop `.` and fold `..` so `#[path = "../ui/android/widgets.rs"]` reports
/// `src/ui/android/widgets.rs`, not `src/raw/../ui/android/widgets.rs`.
fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir if matches!(out.components().next_back(), Some(std::path::Component::Normal(_))) => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

#[test]
fn path_attribute_files_report_their_real_directory() {
    assert_eq!(lexical(Path::new("/r/src/raw/../ui/android/widgets.rs")), Path::new("/r/src/ui/android/widgets.rs"));
    assert_eq!(lexical(Path::new("src/./a/../../b.rs")), Path::new("b.rs"));
    assert_eq!(lexical(Path::new("../x.rs")), Path::new("../x.rs"));
}

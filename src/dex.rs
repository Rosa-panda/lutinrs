//! Dex files made in Rust: one class whose methods run in Rust, so what only Java code could
//! give Android (an object the system calls back, a class the manifest names) needs no Java
//! source and no Java compiler. The bytes are laid out here by the dex format
//! (source.android.com/docs/core/runtime/dex-format).
//!
//! - [`native_class`], at run time: an interface's methods, all `native`. The class is loaded
//!   with `InMemoryDexClassLoader`, its methods are bound with `RegisterNatives`, and the object
//!   is made with `AllocObject` (no constructor, so no code at all: nothing for Android's
//!   verifier to check but the file's structure).
//! - [`loading_class`], when the APK is built (build.rs): a class the system makes itself
//!   while the app does not run, the home screen widget's receiver. Its `static {}` loads this
//!   library and its `native` methods are found by their `Java_…` names.
//!
//! Only what such a class needs is written: strings, types, prototypes, methods, one class
//! definition, the type lists, the code of the two constructors, the class data and the map.
//! No fields, no annotations, no debug information.

use std::{borrow::Cow, collections::{BTreeMap, BTreeSet}};

/// A `public native` method of the class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Method<'a> {
    pub name: &'a str,
    /// Type descriptors of the parameters, as in `Landroid/window/BackEvent;` or `I`.
    pub params: &'a [&'a str],
    /// Type descriptor of the return value (`V` for none).
    pub ret: &'a str,
}

const OBJECT: &str = "Ljava/lang/Object;";
const ACC_PUBLIC: u32 = 0x1;
const ACC_FINAL: u32 = 0x10;
const ACC_NATIVE: u32 = 0x100;
const NO_INDEX: u32 = 0xffff_ffff;
const HEADER_SIZE: u32 = 0x70;

/// The dex file of `public final class <class> implements <interface>` with `methods`, all
/// `public native`, its superclass `java.lang.Object`. Names are type descriptors
/// (`Llutin/Back;`). ASCII only: then the dex order of strings (by UTF-16 code units) is the
/// order of their bytes.
pub fn native_class(class: &str, interface: &str, methods: &[Method]) -> Vec<u8> {
    let shorty = |m: &Method| -> String {
        std::iter::once(m.ret)
            .chain(m.params.iter().copied())
            .map(|d| if d.starts_with(['L', '[']) { 'L' } else { d.as_bytes()[0] as char })
            .collect()
    };
    // Strings, sorted: their positions are the string ids.
    let mut strings = BTreeSet::new();
    let mut types = BTreeSet::new();
    for descriptor in [class, OBJECT, interface] {
        strings.insert(Cow::Borrowed(descriptor));
        types.insert(descriptor);
    }
    for method in methods {
        strings.insert(Cow::Borrowed(method.name));
        strings.insert(Cow::Owned(shorty(method)));
        for descriptor in std::iter::once(method.ret).chain(method.params.iter().copied()) {
            strings.insert(Cow::Borrowed(descriptor));
            types.insert(descriptor);
        }
    }
    assert!(strings.iter().all(|s| s.is_ascii() && !s.contains('\0')), "ASCII only");
    let strings: Vec<Cow<'_, str>> = strings.into_iter().collect();
    let string_id = |s: &str| strings.binary_search_by(|x| x.as_ref().cmp(s)).expect("listed") as u32;
    // Types sorted by their string id: the same order, the strings being sorted.
    let types: Vec<&str> = types.into_iter().collect();
    let type_id = |d: &str| types.binary_search(&d).expect("listed") as u32;

    // Prototypes, sorted by return type, then by the parameter lists.
    let protos: Vec<(u32, Vec<u32>, String)> = {
        let mut set = BTreeSet::new();
        for method in methods {
            set.insert((type_id(method.ret), method.params.iter().map(|p| type_id(p)).collect::<Vec<_>>(), shorty(method)));
        }
        set.into_iter().collect()
    };
    let proto_id = |m: &Method| prototype_id(&protos, type_id(m.ret), m.params, type_id);
    // Methods, all of the one class: sorted by name, then prototype.
    let mut method_ids: Vec<(u32, u32)> = methods.iter().map(|m| (string_id(m.name), proto_id(m))).collect();
    method_ids.sort_unstable();
    assert!(method_ids.windows(2).all(|w| w[0] != w[1]), "a method twice");

    // Where each section goes: the id sections right after the header, then the data.
    let string_ids_off = HEADER_SIZE;
    let type_ids_off = string_ids_off + 4 * strings.len() as u32;
    let proto_ids_off = type_ids_off + 4 * types.len() as u32;
    let method_ids_off = proto_ids_off + 12 * protos.len() as u32;
    let class_defs_off = method_ids_off + 8 * method_ids.len() as u32;
    let data_off = class_defs_off + 32;

    let mut out = vec![0u8; data_off as usize];
    // Type lists (the interfaces, and each prototype's parameters), each once, 4-aligned.
    let interface_list = [type_id(interface)];
    let mut lists: BTreeMap<&[u32], u32> = BTreeMap::new();
    lists.insert(&interface_list, 0);
    for (_, params, _) in &protos {
        if !params.is_empty() {
            lists.insert(params.as_slice(), 0);
        }
    }
    for (list, offset) in lists.iter_mut() {
        align(&mut out);
        *offset = out.len() as u32;
        put_u32(&mut out, list.len() as u32);
        for t in *list {
            out.extend_from_slice(&(*t as u16).to_le_bytes());
        }
    }
    // String data: the length in UTF-16 units, the (here ASCII) bytes, a zero.
    let mut string_offs = Vec::with_capacity(strings.len());
    let string_data_off = out.len() as u32;
    for s in &strings {
        string_offs.push(out.len() as u32);
        uleb(&mut out, s.len() as u32);
        out.extend_from_slice(s.as_bytes());
        out.push(0);
    }
    // A marker interface can have no native methods. An empty class
    // has no class_data_item, just as its method/prototype sections are
    // absent. Otherwise retain the exact existing delta-encoded layout.
    let class_data_off = if method_ids.is_empty() {
        0
    } else {
        let offset = out.len() as u32;
        uleb(&mut out, 0);
        uleb(&mut out, 0);
        uleb(&mut out, 0);
        uleb(&mut out, method_ids.len() as u32);
        // The class's methods are all the methods in the file.
        for index in 0..method_ids.len() as u32 {
            uleb(&mut out, if index == 0 { 0 } else { 1 });
            uleb(&mut out, ACC_PUBLIC | ACC_NATIVE);
            uleb(&mut out, 0);
        }
        offset
    };
    // The map: every section, in the order of their offsets.
    align(&mut out);
    let map_off = out.len() as u32;
    let map: [(u16, u32, u32); 10] = [
        (0x0000, 1, 0),
        (0x0001, strings.len() as u32, string_ids_off),
        (0x0002, types.len() as u32, type_ids_off),
        (0x0003, protos.len() as u32, proto_ids_off),
        (0x0005, method_ids.len() as u32, method_ids_off),
        (0x0006, 1, class_defs_off),
        (0x1001, lists.len() as u32, data_off),
        (0x2002, strings.len() as u32, string_data_off),
        (0x2000, u32::from(class_data_off != 0), class_data_off),
        (0x1000, 1, map_off),
    ];
    put_u32(&mut out, map.iter().filter(|(_, size, _)| *size != 0).count() as u32);
    for (kind, size, offset) in map.into_iter().filter(|(_, size, _)| *size != 0) {
        out.extend_from_slice(&kind.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        put_u32(&mut out, size);
        put_u32(&mut out, offset);
    }
    let file_size = out.len() as u32;

    // The id sections.
    for (index, offset) in string_offs.iter().enumerate() {
        set_u32(&mut out, string_ids_off + 4 * index as u32, *offset);
    }
    for (index, descriptor) in types.iter().enumerate() {
        set_u32(&mut out, type_ids_off + 4 * index as u32, string_id(descriptor));
    }
    for (index, (ret, params, shorty)) in protos.iter().enumerate() {
        let at = proto_ids_off + 12 * index as u32;
        set_u32(&mut out, at, string_id(shorty));
        set_u32(&mut out, at + 4, *ret);
        set_u32(&mut out, at + 8, if params.is_empty() { 0 } else { lists[params.as_slice()] });
    }
    let class_type = type_id(class) as u16;
    for (index, (name, proto)) in method_ids.iter().enumerate() {
        let at = (method_ids_off + 8 * index as u32) as usize;
        out[at..at + 2].copy_from_slice(&class_type.to_le_bytes());
        out[at + 2..at + 4].copy_from_slice(&(*proto as u16).to_le_bytes());
        set_u32(&mut out, at as u32 + 4, *name);
    }
    let def = class_defs_off;
    set_u32(&mut out, def, type_id(class));
    set_u32(&mut out, def + 4, ACC_PUBLIC | ACC_FINAL);
    set_u32(&mut out, def + 8, type_id(OBJECT));
    set_u32(&mut out, def + 12, lists[interface_list.as_slice()]);
    set_u32(&mut out, def + 16, NO_INDEX);
    set_u32(&mut out, def + 20, 0);
    set_u32(&mut out, def + 24, class_data_off);
    set_u32(&mut out, def + 28, 0);

    finish(
        &mut out,
        [
            (32, file_size),
            (36, HEADER_SIZE),
            (40, 0x1234_5678),
            (44, 0),
            (48, 0),
            (52, map_off),
            (56, strings.len() as u32),
            (60, string_ids_off),
            (64, types.len() as u32),
            (68, type_ids_off),
            (72, protos.len() as u32),
            (76, if protos.is_empty() { 0 } else { proto_ids_off }),
            (80, 0),
            (84, 0),
            (88, method_ids.len() as u32),
            (92, if method_ids.is_empty() { 0 } else { method_ids_off }),
            (96, 1),
            (100, class_defs_off),
            (104, file_size - data_off),
            (108, data_off),
        ],
    );
    out
}

/// The dex file of `public final class <class> extends <superclass>` for the manifest to name
/// (a receiver the system makes itself, while no activity of the app runs): its `static {}`
/// loads `lib<library>.so` (`System.loadLibrary`), its constructor only calls the superclass's,
/// and `methods` are `public native`, bound by their exported `Java_…` symbols in that library.
///
/// The only code in it is those two methods, five instructions written out here, so that
/// Android's verifier has nothing to check but what is spelled out below. Put in the APK as its
/// `classes.dex` (build.rs and pack-dex.sh); no Java source, compiler or d8.
#[cfg_attr(not(test), allow(dead_code))] // Used by build.rs, which includes this file.
pub fn loading_class(class: &str, superclass: &str, library: &str, methods: &[Method]) -> Vec<u8> {
    component_class(class, superclass, Some(library), methods)
}

/// A manifest component whose only method calls its superclass constructor.
/// No class initializer, native methods, loader or other bytecode are emitted.
pub fn constructor_only_class(class: &str, superclass: &str) -> Vec<u8> {
    component_class(class, superclass, None, &[])
}

/// App-owned subclass whose native methods are explicitly registered by Rust.
pub(crate) fn registered_subclass(class: &str, superclass: &str, methods: &[Method]) -> Vec<u8> {
    component_class(class, superclass, None, methods)
}

fn component_class(class: &str, superclass: &str, library: Option<&str>, methods: &[Method]) -> Vec<u8> {
    const SYSTEM: &str = "Ljava/lang/System;";
    const STRING: &str = "Ljava/lang/String;";
    const ACC_STATIC: u32 = 0x8;
    const ACC_CONSTRUCTOR: u32 = 0x1_0000;
    let shorty = |ret: &str, params: &[&str]| -> String {
        std::iter::once(ret)
            .chain(params.iter().copied())
            .map(|d| if d.starts_with(['L', '[']) { 'L' } else { d.as_bytes()[0] as char })
            .collect()
    };
    // Every method the file names: (class, name, return, parameters).
    let mut refs: Vec<(&str, &str, &str, &[&str])> = vec![
        (superclass, "<init>", "V", &[]),
        (class, "<init>", "V", &[]),
    ];
    if library.is_some() {
        refs.push((class, "<clinit>", "V", &[]));
        refs.push((SYSTEM, "loadLibrary", "V", &[STRING]));
    }
    for method in methods {
        refs.push((class, method.name, method.ret, method.params));
    }

    let mut strings = BTreeSet::new();
    let mut types = BTreeSet::new();
    if let Some(library) = library {
        strings.insert(Cow::Borrowed(library));
    }
    for (owner, name, ret, params) in &refs {
        strings.insert(Cow::Borrowed(*name));
        strings.insert(Cow::Owned(shorty(ret, params)));
        for descriptor in std::iter::once(*owner).chain(std::iter::once(*ret)).chain(params.iter().copied()) {
            strings.insert(Cow::Borrowed(descriptor));
            types.insert(descriptor);
        }
    }
    assert!(strings.iter().all(|s| s.is_ascii() && !s.contains('\0')), "ASCII only");
    let strings: Vec<Cow<'_, str>> = strings.into_iter().collect();
    let string_id = |s: &str| strings.binary_search_by(|x| x.as_ref().cmp(s)).expect("listed") as u32;
    let types: Vec<&str> = types.into_iter().collect();
    let type_id = |d: &str| types.binary_search(&d).expect("listed") as u32;

    // Prototypes: by return type, then by the parameter lists.
    let protos: Vec<(u32, Vec<u32>, String)> = refs
        .iter()
        .map(|(_, _, ret, params)| (type_id(ret), params.iter().map(|p| type_id(p)).collect(), shorty(ret, params)))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let proto_id = |ret: &str, params: &[&str]| prototype_id(&protos, type_id(ret), params, type_id);
    // Method ids: by class, then name, then prototype.
    let mut method_ids: Vec<(u32, u32, u32)> =
        refs.iter().map(|(owner, name, ret, params)| (type_id(owner), string_id(name), proto_id(ret, params))).collect();
    method_ids.sort_unstable();
    assert!(method_ids.windows(2).all(|w| w[0] != w[1]), "a method twice");
    let method_id = |owner: &str, name: &str, ret: &str, params: &[&str]| {
        let key = (type_id(owner), string_id(name), proto_id(ret, params));
        method_ids.binary_search(&key).expect("listed") as u32
    };

    let string_ids_off = HEADER_SIZE;
    let type_ids_off = string_ids_off + 4 * strings.len() as u32;
    let proto_ids_off = type_ids_off + 4 * types.len() as u32;
    let method_ids_off = proto_ids_off + 12 * protos.len() as u32;
    let class_defs_off = method_ids_off + 8 * method_ids.len() as u32;
    let data_off = class_defs_off + 32;
    let mut out = vec![0u8; data_off as usize];

    // The two methods with code. Instructions are 16-bit units (the dex bytecode formats 21c,
    // 35c and 10x): const-string v0, "<library>"; invoke-static {v0}, System.loadLibrary;
    // return-void. And: invoke-direct {v0 = this}, <superclass>.<init>; return-void.
    let code = |out: &mut Vec<u8>, registers: u16, ins: u16, insns: &[u16]| -> u32 {
        align(out);
        let at = out.len() as u32;
        for half in [registers, ins, 1, 0] {
            out.extend_from_slice(&half.to_le_bytes());
        }
        put_u32(out, 0); // No debug information.
        put_u32(out, insns.len() as u32);
        for unit in insns {
            out.extend_from_slice(&unit.to_le_bytes());
        }
        at
    };
    let super_init = method_id(superclass, "<init>", "V", &[]) as u16;
    let code_items_off = out.len() as u32;
    let clinit_code = library.map(|library| {
        let library_string = string_id(library);
        assert!(library_string <= 0xffff, "a 16-bit string index");
        let load = method_id(SYSTEM, "loadLibrary", "V", &[STRING]) as u16;
        code(&mut out, 1, 0, &[0x001a, library_string as u16, 0x1071, load, 0x0000, 0x000e])
    });
    let init_code = code(&mut out, 1, 1, &[0x1070, super_init, 0x0000, 0x000e]);

    // Type lists: each prototype's parameters, each once, 4-aligned.
    let mut lists: BTreeMap<&[u32], u32> = BTreeMap::new();
    for (_, params, _) in &protos {
        if !params.is_empty() {
            lists.insert(params.as_slice(), 0);
        }
    }
    align(&mut out);
    let type_lists_off = out.len() as u32;
    for (list, offset) in lists.iter_mut() {
        align(&mut out);
        *offset = out.len() as u32;
        put_u32(&mut out, list.len() as u32);
        for t in *list {
            out.extend_from_slice(&(*t as u16).to_le_bytes());
        }
    }
    let mut string_offs = Vec::with_capacity(strings.len());
    let string_data_off = out.len() as u32;
    for s in &strings {
        string_offs.push(out.len() as u32);
        uleb(&mut out, s.len() as u32);
        out.extend_from_slice(s.as_bytes());
        out.push(0);
    }
    // Class data: no fields; the two direct methods, then the native ones, each list by
    // method id, each id as the difference from the one before it in its list.
    let class_data_off = out.len() as u32;
    let mut direct = vec![(method_id(class, "<init>", "V", &[]), ACC_PUBLIC | ACC_CONSTRUCTOR, init_code)];
    if let Some(clinit_code) = clinit_code {
        direct.push((method_id(class, "<clinit>", "V", &[]), ACC_STATIC | ACC_CONSTRUCTOR, clinit_code));
    }
    direct.sort_unstable();
    let mut virtual_methods: Vec<(u32, u32, u32)> =
        methods.iter().map(|m| (method_id(class, m.name, m.ret, m.params), ACC_PUBLIC | ACC_NATIVE, 0)).collect();
    virtual_methods.sort_unstable();
    uleb(&mut out, 0);
    uleb(&mut out, 0);
    uleb(&mut out, direct.len() as u32);
    uleb(&mut out, virtual_methods.len() as u32);
    for list in [&direct[..], &virtual_methods[..]] {
        let mut last = None;
        for (id, flags, code_off) in list {
            uleb(&mut out, last.map_or(*id, |last| id - last));
            uleb(&mut out, *flags);
            uleb(&mut out, *code_off);
            last = Some(*id);
        }
    }
    align(&mut out);
    let map_off = out.len() as u32;
    let mut map: Vec<(u16, u32, u32)> = vec![
        (0x0000, 1, 0),
        (0x0001, strings.len() as u32, string_ids_off),
        (0x0002, types.len() as u32, type_ids_off),
        (0x0003, protos.len() as u32, proto_ids_off),
        (0x0005, method_ids.len() as u32, method_ids_off),
        (0x0006, 1, class_defs_off),
        (0x2001, direct.len() as u32, code_items_off),
    ];
    if !lists.is_empty() {
        map.push((0x1001, lists.len() as u32, type_lists_off));
    }
    map.extend([(0x2002, strings.len() as u32, string_data_off), (0x2000, 1, class_data_off), (0x1000, 1, map_off)]);
    put_u32(&mut out, map.len() as u32);
    for (kind, size, offset) in map {
        out.extend_from_slice(&kind.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        put_u32(&mut out, size);
        put_u32(&mut out, offset);
    }
    let file_size = out.len() as u32;

    for (index, offset) in string_offs.iter().enumerate() {
        set_u32(&mut out, string_ids_off + 4 * index as u32, *offset);
    }
    for (index, descriptor) in types.iter().enumerate() {
        set_u32(&mut out, type_ids_off + 4 * index as u32, string_id(descriptor));
    }
    for (index, (ret, params, shorty)) in protos.iter().enumerate() {
        let at = proto_ids_off + 12 * index as u32;
        set_u32(&mut out, at, string_id(shorty));
        set_u32(&mut out, at + 4, *ret);
        set_u32(&mut out, at + 8, if params.is_empty() { 0 } else { lists[params.as_slice()] });
    }
    for (index, (owner, name, proto)) in method_ids.iter().enumerate() {
        let at = (method_ids_off + 8 * index as u32) as usize;
        out[at..at + 2].copy_from_slice(&(*owner as u16).to_le_bytes());
        out[at + 2..at + 4].copy_from_slice(&(*proto as u16).to_le_bytes());
        set_u32(&mut out, at as u32 + 4, *name);
    }
    let def = class_defs_off;
    set_u32(&mut out, def, type_id(class));
    set_u32(&mut out, def + 4, ACC_PUBLIC | ACC_FINAL);
    set_u32(&mut out, def + 8, type_id(superclass));
    set_u32(&mut out, def + 12, 0);
    set_u32(&mut out, def + 16, NO_INDEX);
    set_u32(&mut out, def + 20, 0);
    set_u32(&mut out, def + 24, class_data_off);
    set_u32(&mut out, def + 28, 0);
    finish(
        &mut out,
        [
            (32, file_size),
            (36, HEADER_SIZE),
            (40, 0x1234_5678),
            (44, 0),
            (48, 0),
            (52, map_off),
            (56, strings.len() as u32),
            (60, string_ids_off),
            (64, types.len() as u32),
            (68, type_ids_off),
            (72, protos.len() as u32),
            (76, proto_ids_off),
            (80, 0),
            (84, 0),
            (88, method_ids.len() as u32),
            (92, method_ids_off),
            (96, 1),
            (100, class_defs_off),
            (104, file_size - data_off),
            (108, data_off),
        ],
    );
    out
}

// Parameter IDs are already sorted lexicographically in the prototype table.
// Common callbacks have only a handful of parameters; don't heap-allocate
// a temporary lookup key for each method reference.
fn prototype_id(protos: &[(u32, Vec<u32>, String)], ret: u32, params: &[&str], type_id: impl Fn(&str) -> u32) -> u32 {
    let mut stack = [0u32; 16];
    let large;
    let ids = if params.len() <= stack.len() {
        for (slot, param) in stack.iter_mut().zip(params) { *slot = type_id(param); }
        &stack[..params.len()]
    } else {
        large = params.iter().map(|p| type_id(p)).collect::<Vec<_>>();
        large.as_slice()
    };
    let key = (ret, ids);
    // Keep the cheap direct scan for a tiny callback interface.
    if protos.len() < 16 {
        protos.iter().position(|(r, p, _)| (*r, p.as_slice()) == key)
    } else {
        protos.binary_search_by(|(r, p, _)| (*r, p.as_slice()).cmp(&key)).ok()
    }.expect("listed") as u32
}

/// The header's magic and fields, then the signature and the checksum, last: over what follows each.
fn finish(out: &mut [u8], fields: [(u32, u32); 20]) {
    out[..8].copy_from_slice(b"dex\n035\0");
    for (at, value) in fields {
        set_u32(out, at, value);
    }
    let signature = sha1(&out[32..]);
    out[12..32].copy_from_slice(&signature);
    let checksum = adler32(&out[12..]);
    set_u32(out, 8, checksum);
}

fn put_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn set_u32(out: &mut [u8], at: u32, value: u32) {
    out[at as usize..at as usize + 4].copy_from_slice(&value.to_le_bytes());
}

fn align(out: &mut Vec<u8>) {
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}

fn uleb(out: &mut Vec<u8>, mut value: u32) {
    loop {
        let byte = (value & 0x7f) as u8;
        value >>= 7;
        if value == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(5552) {
        for &byte in chunk {
            a += byte as u32;
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}

/// SHA-1 (FIPS 180-4), for the dex signature: Android does not check it, but the format asks
/// for it.
fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476, 0xc3d2_e1f0];
    // Complete blocks already live in the DEX output. Borrow them in
    // place and construct only the one or two padded final blocks.
    let (blocks, tail) = data.as_chunks::<64>();
    for block in blocks {
        sha1_block(&mut h, block);
    }
    let mut padded = [0u8; 128];
    padded[..tail.len()].copy_from_slice(tail);
    padded[tail.len()] = 0x80;
    let end = if tail.len() < 56 { 64 } else { 128 };
    padded[end - 8..end].copy_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for block in padded[..end].as_chunks::<64>().0 {
        sha1_block(&mut h, block);
    }
    let mut out = [0u8; 20];
    for (i, word) in h.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn sha1_block(h: &mut [u32; 5], block: &[u8; 64]) {
    let mut w = [0u32; 80];
    for (word, bytes) in w[..16].iter_mut().zip(block.as_chunks::<4>().0) {
        *word = u32::from_be_bytes(*bytes);
    }
    for i in 16..80 {
        w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
    }
    let [mut a, mut b, mut c, mut d, mut e] = *h;
    for (i, word) in w.iter().enumerate() {
        let (f, k) = match i {
            0..20 => ((b & c) | (!b & d), 0x5a82_7999),
            20..40 => (b ^ c ^ d, 0x6ed9_eba1),
            40..60 => ((b & c) | (b & d) | (c & d), 0x8f1b_bcdc),
            _ => (b ^ c ^ d, 0xca62_c1d6),
        };
        let t = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*word);
        e = d;
        d = c;
        c = b.rotate_left(30);
        b = a;
        a = t;
    }
    for (x, y) in h.iter_mut().zip([a, b, c, d, e]) {
        *x = x.wrapping_add(y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prototype_lookup_matches_sorted_ids_across_small_and_large_keys() {
        let type_id = |name: &str| name.parse::<u32>().unwrap();
        let names: Vec<_> = (0..254).map(|i| i.to_string()).collect();
        for count in [1usize, 15, 16, 128] {
            let mut keys: Vec<_> = (0..count).map(|i| {
                let size = [0, 1, 15, 16, 17, 254][i % 6];
                let params = (0..size).map(|p| ((p + i) % names.len()) as u32).collect::<Vec<_>>();
                ((i % 7) as u32, params, String::new())
            }).collect();
            keys.sort();
            keys.dedup();
            for (i, (ret, params, _)) in keys.iter().enumerate() {
                let args: Vec<_> = params.iter().map(|&p| names[p as usize].as_str()).collect();
                assert_eq!(prototype_id(&keys, *ret, &args, type_id), i as u32);
            }
        }
    }

    #[test]
    fn sha1_borrowed_blocks_preserve_padding_boundaries() {
        // Independent SHA-1 reference vectors, including the threshold
        // that requires an additional final block.
        let vectors = [
            (0, "da39a3ee5e6b4b0d3255bfef95601890afd80709"),
            (1, "067d5096f219c64b53bb1c7d5e3754285b565a47"),
            (54, "e5d956aa039fb09be02efb91ee8646e55fccaf14"),
            (55, "c4622048cfef59b72875839ee7ae1cbcf55e7658"),
            (56, "ddc12942656468475970fa4fa49161f52ed138e4"),
            (57, "c3299df7d6a56509d38a55d09ccf403d4a56d044"),
            (63, "7f8c3fa49f1297bd8b9feb964b6b419987f9f0d1"),
            (64, "a334b47180c61fd522f99905ec02c36f9e848211"),
            (65, "dd27d9eb923d39687e10872c3e8133ba2f0a68a1"),
            (119, "bea949473b1ec34747ce121c3293624b5d9d8f84"),
            (120, "bf05266acd3ec21592b4d42aaea97fa6f3e51926"),
            (127, "b2b4bfd7b2112a167b77a600cca227593523c406"),
            (128, "3b1953091899492377f686c266b81d84b5d40f70"),
            (129, "4fd6558b2a93925fb7129447e1d1fac8cff56287"),
            (1024, "3d43695d5e945cea897d489cff9ff45bb019498b"),
            (65536, "cbb517f1eca9d4a41c9bd716837fd41c0307e865"),
        ];
        for (len, expected) in vectors {
            let data: Vec<u8> = (0..len).map(|i| ((i * 37 + 11) & 255) as u8).collect();
            let actual: String = sha1(&data).iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(actual, expected, "length {len}");
        }
    }

    fn u32_at(dex: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(dex[at..at + 4].try_into().unwrap())
    }

    fn back() -> Vec<u8> {
        const EVENT: &[&str] = &["Landroid/window/BackEvent;"];
        crate::interface(
            "Llutin/BackCallback;",
            "Landroid/window/OnBackAnimationCallback;",
            &[
                Method { name: "onBackStarted", params: EVENT, ret: "V" },
                Method { name: "onBackProgressed", params: EVENT, ret: "V" },
                Method { name: "onBackCancelled", params: &[], ret: "V" },
                Method { name: "onBackInvoked", params: &[], ret: "V" },
            ],
        )
        .expect("public interface emitter must accept this Android callback contract")
    }

    #[test]
    fn hashes_match_known_values() {
        assert_eq!(adler32(b"Wikipedia"), 0x11e6_0398);
        let hex = |b: [u8; 20]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        assert_eq!(hex(sha1(b"abc")), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(hex(sha1(b"")), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        let long = b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
        assert_eq!(hex(sha1(long)), "84983e441c3bd26ebaae4aa1f95129e5e54670f1");
    }

    /// A host build's manifest-instantiated widget receiver.
    fn receiver() -> Vec<u8> {
        crate::manifest_class(
            "Ldev/lutin/phone/Widget;",
            "Landroid/content/BroadcastReceiver;",
            "lutin_phone",
            &[Method { name: "onReceive", params: &["Landroid/content/Context;", "Landroid/content/Intent;"], ret: "V" }],
        )
        .expect("public manifest emitter must accept this receiver contract")
    }

    #[test]
    fn the_header_describes_the_file() {
        for dex in [back(), receiver()] {
            header_describes(&dex);
        }
    }

    fn header_describes(dex: &[u8]) {
        assert_eq!(&dex[..8], b"dex\n035\0");
        assert_eq!(u32_at(dex, 32) as usize, dex.len());
        assert_eq!(u32_at(dex, 8), adler32(&dex[12..]));
        assert_eq!(dex[12..32], sha1(&dex[32..]));
        assert_eq!(dex.len() % 4, 0);
        let data_off = u32_at(dex, 108) as usize;
        assert_eq!(data_off + u32_at(dex, 104) as usize, dex.len());
        // The map: offsets rising, each section where the header says.
        let map = u32_at(dex, 52) as usize;
        let count = u32_at(dex, map) as usize;
        let mut last = 0;
        for i in 0..count {
            let at = map + 4 + 12 * i;
            let offset = u32_at(dex, at + 8);
            assert!(i == 0 || offset > last);
            last = offset;
        }
        assert_eq!(u32_at(dex, map + 4 + 12 * (count - 1) + 8) as usize, map);
    }

    #[test]
    fn marker_interface_has_no_empty_dex_sections() {
        // The public interface emitter accepts an empty method list.
        let dex = crate::interface("Ldev/lutinrs/Marker;", "Ljava/io/Serializable;", &[]).unwrap();
        header_describes(&dex);
        for at in [72, 76, 88, 92] {
            assert_eq!(u32_at(&dex, at), 0, "header field {at}");
        }
        let class_def = u32_at(&dex, 100) as usize;
        assert_eq!(u32_at(&dex, class_def + 24), 0);
        let map = u32_at(&dex, 52) as usize;
        let count = u32_at(&dex, map) as usize;
        let kinds: Vec<_> = (0..count).map(|i| {
            let at = map + 4 + 12 * i;
            assert_ne!(u32_at(&dex, at + 4), 0);
            u16::from_le_bytes(dex[at..at + 2].try_into().unwrap())
        }).collect();
        assert_eq!(kinds, [0, 1, 2, 6, 0x1001, 0x2002, 0x1000]);
        // The implemented interface type list remains present.
        let interfaces = u32_at(&dex, class_def + 12) as usize;
        assert_eq!(u32_at(&dex, interfaces), 1);
    }

    /// Reads the file back the way Android does and finds the class and its methods.
    #[test]
    fn reads_back_as_the_class_asked_for() {
        let dex = back();
        let string = |id: u32| {
            let at = u32_at(&dex, u32_at(&dex, 60) as usize + 4 * id as usize) as usize;
            let len = dex[at] as usize;
            assert!(len < 0x80);
            assert_eq!(dex[at + 1 + len], 0);
            String::from_utf8(dex[at + 1..at + 1 + len].to_vec()).unwrap()
        };
        let strings: Vec<String> = (0..u32_at(&dex, 56)).map(string).collect();
        assert!(strings.windows(2).all(|w| w[0] < w[1]), "sorted, each once");
        let type_name = |id: u32| strings[u32_at(&dex, u32_at(&dex, 68) as usize + 4 * id as usize) as usize].clone();
        let def = u32_at(&dex, 100) as usize;
        assert_eq!(type_name(u32_at(&dex, def)), "Llutin/BackCallback;");
        assert_eq!(type_name(u32_at(&dex, def + 8)), "Ljava/lang/Object;");
        let interfaces = u32_at(&dex, def + 12) as usize;
        assert_eq!(interfaces % 4, 0);
        assert_eq!(u32_at(&dex, interfaces), 1);
        let interface = u16::from_le_bytes([dex[interfaces + 4], dex[interfaces + 5]]) as u32;
        assert_eq!(type_name(interface), "Landroid/window/OnBackAnimationCallback;");
        // The methods, with their prototypes, as the class data lists them.
        let methods = u32_at(&dex, 92) as usize;
        let protos = u32_at(&dex, 76) as usize;
        let mut data = u32_at(&dex, def + 24) as usize;
        assert_eq!(&dex[data..data + 3], &[0, 0, 0]);
        let count = dex[data + 3] as usize;
        data += 4;
        let mut found = Vec::new();
        let mut index = 0;
        for _ in 0..count {
            index += dex[data] as usize;
            assert_eq!(&dex[data + 1..data + 4], &[0x81, 0x02, 0]);
            data += 4;
            let at = methods + 8 * index;
            assert_eq!(type_name(u16::from_le_bytes([dex[at], dex[at + 1]]) as u32), "Llutin/BackCallback;");
            let proto = protos + 12 * u16::from_le_bytes([dex[at + 2], dex[at + 3]]) as usize;
            let params = u32_at(&dex, proto + 8) as usize;
            let params: Vec<String> = if params == 0 {
                Vec::new()
            } else {
                (0..u32_at(&dex, params) as usize)
                    .map(|i| type_name(u16::from_le_bytes([dex[params + 4 + 2 * i], dex[params + 5 + 2 * i]]) as u32))
                    .collect()
            };
            found.push(format!(
                "{} {}({}){}",
                strings[u32_at(&dex, proto) as usize],
                strings[u32_at(&dex, at + 4) as usize],
                params.join(","),
                type_name(u32_at(&dex, proto + 4))
            ));
        }
        assert_eq!(
            found,
            [
                "V onBackCancelled()V",
                "V onBackInvoked()V",
                "VL onBackProgressed(Landroid/window/BackEvent;)V",
                "VL onBackStarted(Landroid/window/BackEvent;)V",
            ]
        );
    }

    fn uleb_at(dex: &[u8], at: &mut usize) -> u32 {
        let mut value = 0;
        for shift in (0..35).step_by(7) {
            let byte = dex[*at];
            *at += 1;
            value |= u32::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                break;
            }
        }
        value
    }

    #[test]
    fn constructor_only_component_has_no_library_load_or_initializer() {
        let class = "Ldev/test/Binding;";
        let parent = "Landroid/telecom/ConnectionService;";
        let dex = constructor_only_class(class, parent);
        header_describes(&dex);
        let string = |id: u32| {
            let at = u32_at(&dex, u32_at(&dex, 60) as usize + 4 * id as usize) as usize;
            let len = dex[at] as usize;
            &dex[at + 1..at + 1 + len]
        };
        let type_name = |index: u32| string(u32_at(&dex, u32_at(&dex, 68) as usize + 4 * index as usize));
        let def = u32_at(&dex, 100) as usize;
        assert_eq!(type_name(u32_at(&dex, def)), class.as_bytes());
        assert_eq!(type_name(u32_at(&dex, def + 8)), parent.as_bytes());
        assert_eq!(u32_at(&dex, 88), 2); // superclass constructor + own constructor only.
        let mut data = u32_at(&dex, def + 24) as usize;
        let counts: Vec<u32> = (0..4).map(|_| uleb_at(&dex, &mut data)).collect();
        assert_eq!(counts, [0, 0, 1, 0]);
        let index = uleb_at(&dex, &mut data);
        assert_eq!(uleb_at(&dex, &mut data), ACC_PUBLIC | 0x1_0000);
        let offset = uleb_at(&dex, &mut data) as usize;
        assert_eq!(offset % 4, 0);
        assert_eq!(u32_at(&dex, offset + 12), 4);
        let u16_at = |at| u16::from_le_bytes([dex[at], dex[at + 1]]);
        assert_eq!(u16_at(offset + 16), 0x1070); // invoke-direct { v0 }
        let invoked = u32::from(u16_at(offset + 18));
        assert_ne!(invoked, index);
        let methods = u32_at(&dex, 92) as usize;
        let invoked = methods + 8 * invoked as usize;
        assert_eq!(type_name(u32::from(u16_at(invoked))), parent.as_bytes());
        assert_eq!(string(u32_at(&dex, invoked + 4)), b"<init>");
        assert_eq!(u16_at(offset + 20), 0);
        assert_eq!(u16_at(offset + 22), 0x000e); // return-void
        let all_strings: Vec<_> = (0..u32_at(&dex, 56)).map(string).collect();
        for forbidden in [b"<clinit>".as_slice(), b"loadLibrary", b"Ljava/lang/System;"] {
            assert!(!all_strings.contains(&forbidden));
        }
    }

    /// The receiver read back: the class, what it extends, its two methods with code and the
    /// native one, and the code itself (load the library; call the superclass's constructor).
    #[test]
    fn the_receiver_loads_the_library_and_has_its_native_method() {
        let dex = receiver();
        let u16_at = |at: usize| u16::from_le_bytes([dex[at], dex[at + 1]]);
        let string = |id: u32| {
            let at = u32_at(&dex, u32_at(&dex, 60) as usize + 4 * id as usize) as usize;
            let len = dex[at] as usize;
            String::from_utf8(dex[at + 1..at + 1 + len].to_vec()).unwrap()
        };
        let strings: Vec<String> = (0..u32_at(&dex, 56)).map(string).collect();
        assert!(strings.windows(2).all(|w| w[0] < w[1]), "sorted, each once");
        let type_name = |id: u32| strings[u32_at(&dex, u32_at(&dex, 68) as usize + 4 * id as usize) as usize].clone();
        let methods = u32_at(&dex, 92) as usize;
        let method = |index: u32| {
            let at = methods + 8 * index as usize;
            format!("{}.{}", type_name(u32::from(u16_at(at))), strings[u32_at(&dex, at + 4) as usize])
        };
        let ids: Vec<String> = (0..u32_at(&dex, 88)).map(method).collect();
        let mut sorted = ids.clone();
        sorted.sort();
        assert_eq!((ids.len(), &ids), (5, &sorted), "each once, in order");
        let def = u32_at(&dex, 100) as usize;
        assert_eq!(type_name(u32_at(&dex, def)), "Ldev/lutin/phone/Widget;");
        assert_eq!(u32_at(&dex, def + 4), ACC_PUBLIC | ACC_FINAL);
        assert_eq!(type_name(u32_at(&dex, def + 8)), "Landroid/content/BroadcastReceiver;");
        assert_eq!(u32_at(&dex, def + 12), 0, "no interfaces");

        let mut at = u32_at(&dex, def + 24) as usize;
        let counts: Vec<u32> = (0..4).map(|_| uleb_at(&dex, &mut at)).collect();
        assert_eq!(counts, [0, 0, 2, 1]);
        let mut read = |count: u32| {
            let mut index = 0;
            (0..count)
                .map(|_| {
                    index += uleb_at(&dex, &mut at);
                    (index, uleb_at(&dex, &mut at), uleb_at(&dex, &mut at) as usize)
                })
                .collect::<Vec<_>>()
        };
        let direct = read(2);
        let virtual_methods = read(1);
        assert_eq!(method(virtual_methods[0].0), "Ldev/lutin/phone/Widget;.onReceive");
        assert_eq!((virtual_methods[0].1, virtual_methods[0].2), (ACC_PUBLIC | ACC_NATIVE, 0));
        // A name/flag check alone can miss a receiver that Android cannot
        // dispatch. Read the exact ordered parameters and void return
        // through method_id_item -> proto_id_item -> type_list.
        let receiver_method = methods + 8 * virtual_methods[0].0 as usize;
        let proto = u32_at(&dex, 76) as usize + 12 * usize::from(u16_at(receiver_method + 2));
        assert_eq!(strings[u32_at(&dex, proto) as usize], "VLL");
        assert_eq!(type_name(u32_at(&dex, proto + 4)), "V");
        let params = u32_at(&dex, proto + 8) as usize;
        assert_eq!(u32_at(&dex, params), 2);
        assert_eq!(type_name(u32::from(u16_at(params + 4))), "Landroid/content/Context;");
        assert_eq!(type_name(u32::from(u16_at(params + 6))), "Landroid/content/Intent;");
        // Each code item: registers, ins, outs, tries, debug info, then the instructions.
        let code = |offset: usize| {
            assert_eq!(offset % 4, 0);
            let units = u32_at(&dex, offset + 12) as usize;
            let insns: Vec<u16> = (0..units).map(|i| u16_at(offset + 16 + 2 * i)).collect();
            ((u16_at(offset), u16_at(offset + 2), u16_at(offset + 4), u16_at(offset + 6)), insns)
        };
        for (index, flags, offset) in direct {
            let (sizes, insns) = code(offset);
            match method(index).as_str() {
                "Ldev/lutin/phone/Widget;.<clinit>" => {
                    assert_eq!(flags, 0x8 | 0x1_0000);
                    assert_eq!(sizes, (1, 0, 1, 0));
                    // const-string v0, "lutin_phone"; invoke-static {v0}, System.loadLibrary; return-void
                    assert_eq!((insns[0], strings[usize::from(insns[1])].as_str()), (0x001a, "lutin_phone"));
                    assert_eq!((insns[2], method(u32::from(insns[3])).as_str(), insns[4]), (0x1071, "Ljava/lang/System;.loadLibrary", 0));
                    assert_eq!(insns[5..], [0x000e]);
                }
                "Ldev/lutin/phone/Widget;.<init>" => {
                    assert_eq!(flags, ACC_PUBLIC | 0x1_0000);
                    assert_eq!(sizes, (1, 1, 1, 0));
                    // invoke-direct {this}, BroadcastReceiver.<init>; return-void
                    let called = method(u32::from(insns[1]));
                    assert_eq!((insns[0], called.as_str(), insns[2]), (0x1070, "Landroid/content/BroadcastReceiver;.<init>", 0));
                    assert_eq!(insns[3..], [0x000e]);
                }
                other => panic!("unexpected {other}"),
            }
        }
    }
}

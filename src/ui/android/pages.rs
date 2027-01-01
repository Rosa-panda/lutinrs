//! Bounded, Activity-local history. Never retain a View, the drawing closures,
//! or an entire application model to remember scroll or text selection.
use super::*;
#[derive(Default)]
pub(super) struct History {
    saved:RefCell<VecDeque<(String,Page)>>,
    skip:Cell<bool>,
}
#[derive(Default)]
pub(super) struct Page(Vec<(i32,Option<String>,Value)>);
enum Value {
    Edit{declared:String,draft:String,start:i32,end:i32},
    List(u32,i32),
    Scroll{horizontal:bool,state:Global},
}
// Resolve a page entry against the new declarative node before asking
// Android to walk its native view tree. Rejected saved values require no
// findViewById call and cannot block later valid entries on lookup failure.
enum RestoreAction<'a> {
    Edit { text: Option<&'a str>, selection: Option<(i32, i32)> },
    List { first: i32, offset: i32 },
    Scroll(&'a Global),
}

fn restore_action<'a>(n: &Node, value: &'a Value, config: bool) -> Option<RestoreAction<'a>> {
    match (&n.kind, value) {
        // App-owned on_edit values are authoritative unless the exact
        // saved text already matches, or this is a configuration rebuild.
        (Kind::Edit, Value::Edit { declared, draft, start, end })
            if config || n.text == *draft || (n.text == *declared && !n.on_edit) => {
            let text = (n.text != *draft).then_some(draft.as_str());
            let selection = crate::ui::utf16::selection_fits(draft, *start, *end)
                .then_some((*start, *end));
            if text.is_none() && selection.is_none() {
                None
            } else {
                Some(RestoreAction::Edit { text, selection })
            }
        }
        (Kind::List { count, first: wanted, .. }, Value::List(first, offset))
            if *count > 0 && (config || *wanted == 0) =>
            Some(RestoreAction::List {
                first: (*first).min(*count - 1).min(i32::MAX as u32) as i32,
                offset: *offset,
            }),
        (Kind::Scroll | Kind::ScrollX, Value::Scroll { horizontal, state })
            if *horizontal == matches!(n.kind, Kind::ScrollX) =>
            Some(RestoreAction::Scroll(state)),
        _ => None,
    }
}

#[cfg(test)]
#[test]
fn page_restore_rejects_no_op_entries_before_native_lookup() {
    let value = |start, end| Value::Edit {
        declared: "initial".into(), draft: "中😀".into(), start, end,
    };
    let changed = Node::edit(1, "app update", "");
    assert!(restore_action(&changed, &value(0, 3), false).is_none());
    let declared = Node::edit(1, "initial", "");
    assert!(matches!(restore_action(&declared, &value(0, 3), false),
        Some(RestoreAction::Edit { text: Some("中😀"), selection: Some((0, 3)) })));
    assert!(restore_action(&declared.clone().on_edit(), &value(0, 3), false).is_none());
    assert!(matches!(restore_action(&changed, &value(0, 3), true),
        Some(RestoreAction::Edit { text: Some("中😀"), selection: Some((0, 3)) })));
    let exact = Node::edit(1, "中😀", "").on_edit();
    assert!(restore_action(&exact, &value(-1, -1), false).is_none());
    assert!(matches!(restore_action(&exact, &value(3, 0), false),
        Some(RestoreAction::Edit { text: None, selection: Some((3, 0)) })));
    assert!(matches!(restore_action(&declared, &value(4, 4), false),
        Some(RestoreAction::Edit { text: Some("中😀"), selection: None })));
    assert!(restore_action(&Node::text("replacement"), &value(0, 3), true).is_none());

    let saved = Value::List(u32::MAX, -8);
    let list = Node::list(1, 12, 20);
    assert!(matches!(restore_action(&list, &saved, false),
        Some(RestoreAction::List { first: 11, offset: -8 })));
    assert!(restore_action(&list.clone().first_row(4), &saved, false).is_none());
    assert!(matches!(restore_action(&list.first_row(4), &saved, true),
        Some(RestoreAction::List { first: 11, offset: -8 })));
    assert!(restore_action(&Node::list(1, 0, 20), &saved, true).is_none());
    assert!(restore_action(&exact, &saved, true).is_none());
}

const ARRAY:&CStr=c"android/util/SparseArray";
const STATE:&CStr=c"(Landroid/util/SparseArray;)V";
const INDEXED_RESTORE_MIN:usize=16;
const RESTORE_VISIT_BUDGET:usize=512;
const MIN_INDEX_REMAINING:usize=8;
const MAX_CHEAP_LOOKUPS:usize=RESTORE_VISIT_BUDGET/8;
type RestoreIndex<'a> = std::collections::HashMap<i32, Option<&'a Node>>;

// Only index IDs that the page is about to restore. Preorder traversal
// records the first matching node, exactly like find(), including when
// that node's key later fails the caller's key check.
fn restore_index<'a>(root:&'a Node, ids:impl ExactSizeIterator<Item=i32>)->Option<RestoreIndex<'a>> {
    let mut index=RestoreIndex::new();
    index.try_reserve(ids.len()).ok()?;
    index.extend(ids.map(|id|(id,None)));
    let mut remaining=index.len();
    collect_restore_nodes(root,&mut index,&mut remaining);
    Some(index)
}

fn collect_restore_nodes<'a>(node:&'a Node,index:&mut RestoreIndex<'a>,remaining:&mut usize) {
    if *remaining==0 {return;}
    if let Some(slot)=index.get_mut(&node.id) {
        if slot.is_none() {
            *slot=Some(node);
            *remaining-=1;
        }
    }
    for child in &node.children {
        if *remaining==0 {break;}
        collect_restore_nodes(child,index,remaining);
    }
}

// Count only the initial bounded amount of direct lookup work. Once the
// budget is spent, finish this same lookup with the original find semantics.
fn find_with_budget<'a>(node:&'a Node,id:i32,budget:&mut usize)->Option<&'a Node> {
    if *budget==0 {return find(node,id);}
    *budget-=1;
    if node.id==id {Some(node)} else {
        node.children.iter().find_map(|child|find_with_budget(child,id,budget))
    }
}

struct RestoreLookup<'a> {
    index:Option<RestoreIndex<'a>>,
    budget:Option<usize>,
    sampled:usize,
}
impl<'a> RestoreLookup<'a> {
    fn new(count:usize)->Self {
        Self {index:None,budget:(count>=INDEXED_RESTORE_MIN).then_some(RESTORE_VISIT_BUDGET),sampled:0}
    }
    fn target(&mut self,root:&'a Node,id:i32,remaining:impl ExactSizeIterator<Item=i32>)->Option<&'a Node> {
        if let Some(index)=&self.index {return index.get(&id).copied().flatten();}
        let Some(budget)=&mut self.budget else {return find(root,id);};
        if remaining.len()<MIN_INDEX_REMAINING {
            self.budget=None;
            return find(root,id);
        }
        let before=*budget;
        let result=find_with_budget(root,id,budget);
        self.sampled+=1;
        if *budget==0 {
            // Only one attempt; failure simply falls back to direct lookup.
            // The remaining slice excludes this already resolved item.
            self.budget=None;
            // Many very cheap lookups can also spend 512 visits. Do not
            // allocate merely because a duplicate/near-root ID repeated.
            if self.sampled<MAX_CHEAP_LOOKUPS || before>=MAX_CHEAP_LOOKUPS {
                self.index=restore_index(root,remaining);
            }
        }
        result
    }
}

impl State {
    pub(in super::super) fn forget(&self,key:&str){
        self.pages.saved.borrow_mut().retain(|(k,_)|k!=key);
        if self.mounted.borrow().as_ref().is_some_and(|(_,root,..)|root.key.as_deref()==Some(key)){self.pages.skip.set(true);}
    }
}

// Keep the child's original save policy, even when Android rejects the
// parent snapshot. A failure in the restoration must not replace an
// earlier failure; the caller runs that cleanup with the pending Java
// exception temporarily preserved.
fn save_without_child<E, S>(
    enabled: bool,
    mut set: S,
    save: impl FnOnce() -> std::result::Result<(), E>,
    restore_after_error: impl FnOnce(&mut S),
) -> std::result::Result<(), E>
where
    S: FnMut(bool) -> std::result::Result<(), E>,
{
    if !enabled {
        return save();
    }
    match set(false).and_then(|()| save()) {
        Ok(()) => set(true),
        Err(error) => {
            restore_after_error(&mut set);
            Err(error)
        }
    }
}

impl Jni<'_, '_> {
    fn save_scroll_only(&self, parent: Obj, child: Obj, state: Obj) -> Result<()> {
        let env = self.0;
        let view = env.find_class(VIEW)?;
        let getter = method_id(env, &view, c"isSaveFromParentEnabled", c"()Z", "View.isSaveFromParentEnabled")?;
        let table = env.ready_table()?;
        // SAFETY: both receivers are live View instances, and the exact
        // no-argument boolean method was resolved on View.
        let enabled = unsafe {
            let call = addr_of!((*table).call_boolean_method_a).read()
                .ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
            call(env.ptr.as_ptr(), child.as_ptr(), getter.as_ptr(), ptr::null())
        };
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        if enabled == 0 {
            return self.void(parent, VIEW, c"saveHierarchyState", STATE, &[obj(state)]);
        }
        // Resolve before changing the flag. Retain the View class through
        // both setter calls, including best-effort exception-safe cleanup.
        let setter = method_id(env, &view, c"setSaveFromParentEnabled", c"(Z)V", "View.setSaveFromParentEnabled")?;
        save_without_child(
            enabled != 0,
            |enabled| self.call_resolved_void(child, setter, &[flag(enabled)]),
            || self.void(parent, VIEW, c"saveHierarchyState", STATE, &[obj(state)]),
            |set| {
                let _ = env.with_preserved_drop_exception(|| {
                    let _ = set(true);
                });
            },
        )
    }
}

impl Frame<'_, '_> {
    fn save_page(&self,page:&mut Page,n:&Node,remaining:&mut usize)->Result<()> {
        let j=&self.j;
        if n.id>0 && matches!(n.kind,Kind::Edit|Kind::List{..}|Kind::Scroll|Kind::ScrollX) {
            let v=j.lookup(self.activity,n.id)?;
            let p=v.ptr;
            let value=match n.kind {
                Kind::Edit=>{
                    // Read and select from the same checked view. The previous
                    // second findViewById repeated the tree search and could
                    // leave selection getters running on a non-TextView.
                    let class=j.text_class(p)?;
                    let draft=j.read_text_contents(p,&class).unwrap_or_else(|e| {
                        report(j.0,&e);
                        n.text.clone()
                    });
                    let bytes=draft.len()+n.text.len();
                    if bytes>*remaining {report(j.0,&"Page draft exceeds history budget; save large edits in App::pause");return Ok(());}
                    *remaining-=bytes;
                    Value::Edit{declared:n.text.clone(),draft,start:j.integer_on(p,&class,c"getSelectionStart")?,end:j.integer_on(p,&class,c"getSelectionEnd")?}
                }
                Kind::List{..}=>{
                    let first=self.list_first(n.id);
                    let offset=if j.integer(p,GROUP,c"getChildCount")?>0 {j.integer(j.child(p,0)?.ptr,VIEW,c"getTop")?-j.integer(p,VIEW,c"getPaddingTop")?}else{0};
                    Value::List(first,offset)
                }
                _=>{
                    // Save only the scroll container. Its child may include inputs
                    // with independent keys and must never be restored by Android.
                    let state=j.construct(ARRAY,c"()V",&[])?;
                    let child=j.child(p,0)?;
                    j.save_scroll_only(p, child.ptr, state.ptr)?;
                    Value::Scroll{horizontal:matches!(n.kind,Kind::ScrollX),state:VM.get().ok_or(Error::NullVm)?.keep_instance(&LocalInstance(state))?}
                }
            };
            page.0.push((n.id,n.key.clone(),value));
        }
        for child in &n.children{self.save_page(page,child,remaining)?;}
        Ok(())
    }
    pub(super) fn transition(&self,previous:&Node,next:&Node,config:bool)->Option<(Page,bool)>{
        let pages=&self.screen.layout.pages;
        let same=previous.key==next.key;
        let skip=if same{false}else{pages.skip.replace(false)};
        let mut saved=pages.saved.borrow_mut();
        if config && same || (!skip && !same && previous.key.is_some()) {
            let mut page=Page::default();
            let mut remaining=if same {usize::MAX}else{1024*1024};
            if let Err(e)=self.save_page(&mut page,previous,&mut remaining){report(self.j.0,&e);}
            if same {return Some((page,true));}
            if let Some(key)=&previous.key {
                saved.retain(|(k,_)|k!=key);
                if !page.0.is_empty(){saved.push_back((key.clone(),page));}
            }
        }
        let index=saved.iter().position(|(k,_)|Some(k)==next.key.as_ref());
        let page=index.and_then(|i|saved.remove(i).map(|(_,page)|page));
        if saved.len()>16 {saved.pop_front();}
        page.map(|p|(p,false))
    }
    pub(super) fn restore_page(&self,page:Page,root:&Node,config:bool)->Result<()> {
        let mut entries=page.0.into_iter();
        let mut lookup=RestoreLookup::new(entries.len());
        while let Some((id,key,value))=entries.next() {
            let Some(n)=lookup.target(root,id,entries.as_slice().iter().map(|(id,_,_)|*id)).filter(|n|n.key==key) else{continue};
            let Some(action) = restore_action(n, &value, config) else { continue };
            let v=self.j.lookup(self.activity,id)?;
            let p=v.ptr;
            match action {
                RestoreAction::Edit { text, selection } => {
                    if let Some(text) = text { self.j.string(p,c"setText",text)?; }
                    if let Some((start,end)) = selection { self.j.void(p,EDIT,c"setSelection",c"(II)V",&[int(start),int(end)])?; }
                }
                RestoreAction::List { first, offset } => self.j.void(p,c"android/widget/ListView",c"setSelectionFromTop",c"(II)V",&[int(first),int(offset)])?,
                RestoreAction::Scroll(state) => self.j.void(p,VIEW,c"restoreHierarchyState",STATE,&[obj(state.local(self.j.0)?.0.ptr)])?,
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn indexed_page_restore_matches_first_preorder_id_and_key_guard() {
    let root=Node::column(vec![
        Node::row(vec![Node::text("first").id(7).key("old"),
            Node::text("second").id(7).key("wanted")]),
        Node::text("unrelated").id(9),
        Node::column((10..1000).map(|id|Node::text(id.to_string()).id(id)).collect()),
    ]).id(2);
    let ids:Vec<i32> = [7, 2, 9, -8, 0, 7, 1001].into_iter().chain((10..1000).step_by(7)).collect();
    let index=restore_index(&root,ids.iter().copied()).unwrap();
    fn same(a:Option<&Node>,b:Option<&Node>)->bool {
        match (a,b) {(Some(a),Some(b))=>core::ptr::eq(a,b),(None,None)=>true,_=>false}
    }
    let mut lookup=RestoreLookup::new(ids.len());
    for (i,&id) in ids.iter().enumerate() {
        assert!(same(index.get(&id).copied().flatten(),find(&root,id)));
        assert!(same(lookup.target(&root,id,ids[i+1..].iter().copied()),find(&root,id)));
    }
    assert!(lookup.index.is_some());
    let first=index.get(&7).copied().flatten();
    assert_eq!(first.unwrap().text,"first");
    assert!(first.filter(|n|n.key.as_deref()==Some("wanted")).is_none());
    assert!(first.filter(|n|n.key.as_deref()==Some("old")).is_some());
    let empty=restore_index(&root, [].into_iter()).unwrap();
    assert!(empty.is_empty());

    // Cheap/duplicated early IDs must not cause an unnecessary allocation.
    let early=[2;1000];
    let mut lookup=RestoreLookup::new(early.len());
    for (i,&id) in early.iter().enumerate() {
        assert!(same(lookup.target(&root,id,early[i+1..].iter().copied()),Some(&root)));
    }
    assert!(lookup.index.is_none());
    // One late/missing ID consumes the budget, and only remaining IDs
    // enter the index. The first duplicate/key semantics stay unchanged.
    let late:Vec<_>=[1001,7,7,2].into_iter().chain(900..924).collect();
    let mut lookup=RestoreLookup::new(late.len());
    assert!(lookup.target(&root,late[0],late[1..].iter().copied()).is_none());
    assert!(!lookup.index.as_ref().unwrap().contains_key(&1001));
    for (i,&id) in late.iter().enumerate().skip(1) {
        assert!(same(lookup.target(&root,id,late[i+1..].iter().copied()),find(&root,id)));
    }
    // Small page: never count or allocate, even when the ID is very late.
    let small=[2,999,7,1001];
    let mut lookup=RestoreLookup::new(small.len());
    for (i,&id) in small.iter().enumerate() {
        assert!(same(lookup.target(&root,id,small[i+1..].iter().copied()),find(&root,id)));
    }
    assert!(lookup.index.is_none() && lookup.budget.is_none());

}

#[cfg(test)]
#[test]
fn scroll_save_restores_original_flag_and_keeps_first_error() {
    for enabled in [false, true] {
        for fail_disable in [false, true] {
            for fail_save in [false, true] {
                for fail_restore in [false, true] {
                    let actual = Cell::new(enabled);
                    let calls = RefCell::new(Vec::new());
                    let result = save_without_child(
                        enabled,
                        |value| {
                            calls.borrow_mut().push(if value { "restore" } else { "disable" });
                            if value && fail_restore {
                                return Err("restore");
                            }
                            actual.set(value);
                            if !value && fail_disable {
                                // Even if a setter changes state before erroring,
                                // cleanup must attempt to recover the original flag.
                                return Err("disable");
                            }
                            Ok(())
                        },
                        || {
                            calls.borrow_mut().push("save");
                            assert!(!actual.get());
                            if fail_save { Err("save") } else { Ok(()) }
                        },
                        |set| {
                            calls.borrow_mut().push("preserve");
                            let _ = set(true);
                        },
                    );
                    if !enabled {
                        assert_eq!(calls.into_inner(), ["save"]);
                        assert_eq!(result, if fail_save { Err("save") } else { Ok(()) });
                        assert!(!actual.get());
                    } else if fail_disable {
                        assert_eq!(calls.into_inner(), ["disable", "preserve", "restore"]);
                        assert_eq!(result, Err("disable"));
                        assert_eq!(actual.get(), !fail_restore);
                    } else if fail_save {
                        assert_eq!(calls.into_inner(), ["disable", "save", "preserve", "restore"]);
                        assert_eq!(result, Err("save"));
                        assert_eq!(actual.get(), !fail_restore);
                    } else {
                        assert_eq!(calls.into_inner(), ["disable", "save", "restore"]);
                        assert_eq!(result, if fail_restore { Err("restore") } else { Ok(()) });
                        assert_eq!(actual.get(), !fail_restore);
                    }
                }
            }
        }
    }
}

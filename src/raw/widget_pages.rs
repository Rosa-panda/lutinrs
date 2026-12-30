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
                    j.void(child.ptr,VIEW,c"setSaveFromParentEnabled",c"(Z)V",&[flag(false)])?;
                    j.void(p,VIEW,c"saveHierarchyState",STATE,&[obj(state.ptr)])?;
                    j.void(child.ptr,VIEW,c"setSaveFromParentEnabled",c"(Z)V",&[flag(true)])?;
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
            let v=self.j.lookup(self.activity,id)?;
            let p=v.ptr;
            match (&n.kind,value){
                // An editor with `on_edit` lives in the application model, which
                // already declared its text. Others only exist in the view.
                (Kind::Edit,Value::Edit{declared,draft,start,end}) if config || n.text==draft || (n.text==declared && !n.on_edit)=>{
                    if draft!=n.text {self.j.string(p,c"setText",&draft)?;}
                    if start>=0 && end>=0 && (start.max(end) as usize)<=draft.encode_utf16().count(){self.j.void(p,EDIT,c"setSelection",c"(II)V",&[int(start),int(end)])?;}
                }
                // `first_row` on a page that is opened again is a new request.
                (Kind::List{count,first:wanted,..},Value::List(first,offset)) if *count>0 && (config || *wanted==0)=>self.j.void(p,c"android/widget/ListView",c"setSelectionFromTop",c"(II)V",&[int(first.min(*count-1).min(i32::MAX as u32) as i32),int(offset)])?,
                (Kind::Scroll|Kind::ScrollX,Value::Scroll{horizontal,state}) if horizontal==matches!(n.kind,Kind::ScrollX)=>self.j.void(p,VIEW,c"restoreHierarchyState",STATE,&[obj(state.local(self.j.0)?.0.ptr)])?,
                _=>{}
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

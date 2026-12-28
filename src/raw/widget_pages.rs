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
                    let draft=self.read(n.id).unwrap_or_else(||n.text.clone());
                    let bytes=draft.len()+n.text.len();
                    if bytes>*remaining {report(j.0,&"Page draft exceeds history budget; save large edits in App::pause");return Ok(());}
                    *remaining-=bytes;
                    Value::Edit{declared:n.text.clone(),draft,start:j.integer(p,TEXT,c"getSelectionStart")?,end:j.integer(p,TEXT,c"getSelectionEnd")?}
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
        for (id,key,value) in page.0 {
            let Some(n)=find(root,id).filter(|n|n.key==key) else{continue};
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

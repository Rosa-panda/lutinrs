//! Authored identity for a single shared interleaved attribute allocation.
//! Reference: Three.js r188 src/core/InterleavedBuffer.js and
//! InterleavedBufferAttribute.js. This is not the JS arrayBuffers JSON graph.
use crate::{AttributeError,AttributeScalar,BufferAttribute,InterleavedAttributes,InterleavedBufferAttribute};
use std::collections::{BTreeMap,BTreeSet};

/// One existing native interleaved owner, its authored buffer UUID, and
/// independent display names for its views. Geometry attribute keys and view
/// display names are distinct; omitted display names default to the empty string.
/// No second copy of the scalar buffer is created by constructing this record.
#[derive(Clone,Debug,PartialEq)]
pub struct InterleavedAssetRecord<T:AttributeScalar>{
    uuid:String,
    owner:InterleavedAttributes<T>,
    display_names:BTreeMap<String,String>,
}
impl<T:AttributeScalar> InterleavedAssetRecord<T>{
    /// Move an existing owner into an authored record. Every key must be unique
    /// and nonempty, every descriptor must fit the shared stride, and any
    /// supplied display name must refer to an existing key. The UUID is caller
    /// supplied; this type does not generate or globally register identities.
    pub fn new(uuid:String,owner:InterleavedAttributes<T>,display_names:BTreeMap<String,String>)->Result<Self,AttributeError>{
        if uuid.is_empty(){return Err(AttributeError::InvalidValue);}
        if owner.attributes.len()>4096||display_names.len()>4096{return Err(AttributeError::Limit);}
        let mut keys=BTreeSet::new();
        for (key,view) in &owner.attributes{
            if key.is_empty()||!keys.insert(key.as_str()){return Err(AttributeError::InvalidLayout);}
            owner.buffer.attribute(view.item_size(),view.offset(),view.normalized())?;
        }
        if display_names.keys().any(|key|!keys.contains(key.as_str())){return Err(AttributeError::InvalidLayout);}
        Ok(Self{uuid,owner,display_names})
    }
    pub fn uuid(&self)->&str{&self.uuid}
    pub fn owner(&self)->&InterleavedAttributes<T>{&self.owner}
    pub fn view(&self,key:&str)->Option<InterleavedBufferAttribute>{
        self.owner.attributes.iter().find(|(name,_)|name==key).map(|(_,view)|*view)
    }
    pub fn display_name(&self,key:&str)->Option<&str>{
        self.view(key)?;
        Some(self.display_names.get(key).map(String::as_str).unwrap_or(""))
    }
    pub fn set_display_name(&mut self,key:&str,name:String)->Result<(),AttributeError>{
        self.view(key).ok_or(AttributeError::OutOfBounds)?;
        if name.is_empty(){self.display_names.remove(key);}else{self.display_names.insert(key.to_owned(),name);}
        Ok(())
    }
    /// Read through the corresponding shared layout and normalization.
    pub fn get_component(&self,key:&str,item:usize,component:usize)->Result<f64,AttributeError>{
        self.view(key).ok_or(AttributeError::OutOfBounds)?.get_component(&self.owner.buffer,item,component)
    }
    /// Mutate the actual shared allocation: overlapping views observe the
    /// same write. No view is deinterleaved or copied by this operation.
    pub fn set_component(&mut self,key:&str,item:usize,component:usize,value:f64)->Result<(),AttributeError>{
        let view=self.view(key).ok_or(AttributeError::OutOfBounds)?;
        view.set_component(&mut self.owner.buffer,item,component,value)
    }
    /// Explicitly extract one packed copy, preserving its authored display name.
    pub fn deinterleave_named(&self,key:&str)->Result<BufferAttribute<T>,AttributeError>{
        let view=self.view(key).ok_or(AttributeError::OutOfBounds)?;
        let mut attribute=view.deinterleave(&self.owner.buffer)?;
        attribute.name=self.display_name(key).unwrap_or("").to_owned();
        Ok(attribute)
    }
    /// Recover the original owner without another scalar-buffer allocation.
    pub fn into_parts(self)->(String,InterleavedAttributes<T>,BTreeMap<String,String>){
        (self.uuid,self.owner,self.display_names)
    }
}

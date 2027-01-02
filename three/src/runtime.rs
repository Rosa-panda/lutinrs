//! Portable event, timing and uniform value foundations referenced against
//! r188 core EventDispatcher, Clock, Timer, Uniform and UniformsGroup.
//! Event callbacks operate on owner-controlled Rust state, not a global singleton.
use crate::UniformValue;
use std::{collections::BTreeMap,time::{Duration,Instant},fmt};

#[derive(Clone,Copy,Debug,PartialEq,Eq)]pub enum RuntimeError{Limit,UnknownListener,InvalidTime,InvalidValue}
impl fmt::Display for RuntimeError{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{write!(f,"runtime value error: {self:?}")}}
impl std::error::Error for RuntimeError{}

#[derive(Clone,Copy,Debug,PartialEq,Eq,PartialOrd,Ord)]pub struct ListenerId(u64);
type Handler<T>=Box<dyn FnMut(&T)+Send+'static>;
/// Named events with stable listener ids, deterministic registration order and
/// explicit removal. Callbacks cannot mutate this dispatcher during dispatch.
pub struct EventDispatcher<T>{next:u64,listeners:BTreeMap<String,BTreeMap<ListenerId,Handler<T>>>,count:usize}
impl<T> Default for EventDispatcher<T>{fn default()->Self{Self{next:0,listeners:BTreeMap::new(),count:0}}}
impl<T> EventDispatcher<T>{
    pub fn new()->Self{Self::default()}
    pub fn add_event_listener(&mut self,kind:impl Into<String>,listener:impl FnMut(&T)+Send+'static)->Result<ListenerId,RuntimeError>{
        let kind=kind.into();if kind.is_empty()||kind.len()>1024||self.count>=65536{return Err(RuntimeError::Limit);}
        self.next=self.next.checked_add(1).ok_or(RuntimeError::Limit)?;
        let id=ListenerId(self.next);self.listeners.entry(kind).or_default().insert(id,Box::new(listener));self.count+=1;Ok(id)
    }
    pub fn has_event_listener(&self,kind:&str,id:ListenerId)->bool{self.listeners.get(kind).is_some_and(|m|m.contains_key(&id))}
    pub fn remove_event_listener(&mut self,kind:&str,id:ListenerId)->Result<(),RuntimeError>{
        let m=self.listeners.get_mut(kind).ok_or(RuntimeError::UnknownListener)?;
        if m.remove(&id).is_none(){return Err(RuntimeError::UnknownListener);}
        self.count-=1;if m.is_empty(){self.listeners.remove(kind);}Ok(())
    }
    pub fn dispatch_event(&mut self,kind:&str,value:&T)->usize{
        let Some(m)=self.listeners.get_mut(kind)else{return 0;};for f in m.values_mut(){f(value);}m.len()
    }
}

/// Monotonic Clock, preserving auto-start/stop/getDelta/getElapsedTime ideas.
/// Clock values are seconds. An injected clock can use Timer for determinism.
#[derive(Clone,Debug)]
pub struct Clock{pub auto_start:bool,running:bool,last:Option<Instant>,elapsed:Duration}
impl Default for Clock{fn default()->Self{Self::new(true)}}
impl Clock{
    pub fn new(auto_start:bool)->Self{Self{auto_start,running:false,last:None,elapsed:Duration::ZERO}}
    pub fn start(&mut self){self.last=Some(Instant::now());self.elapsed=Duration::ZERO;self.running=true;}
    pub fn stop(&mut self){self.get_delta();self.running=false;self.auto_start=false;self.last=None;}
    pub fn running(&self)->bool{self.running}
    pub fn get_delta(&mut self)->f64{
        if !self.running{if self.auto_start{self.start();}return 0.0;}
        let now=Instant::now();let dt=self.last.map_or(Duration::ZERO,|p|now.saturating_duration_since(p));self.last=Some(now);self.elapsed=self.elapsed.saturating_add(dt);dt.as_secs_f64()
    }
    pub fn get_elapsed_time(&mut self)->f64{self.get_delta();self.elapsed.as_secs_f64()}
}

/// Explicit frame clock. Update once per frame, then read delta repeatedly.
/// No browser page visibility dependency: the application feeds visibility/suspend.
#[derive(Clone,Debug,PartialEq)]
pub struct Timer{previous:Option<f64>,elapsed:f64,delta:f64,timescale:f64,visible:bool}
impl Default for Timer{fn default()->Self{Self{previous:None,elapsed:0.0,delta:0.0,timescale:1.0,visible:true}}}
impl Timer{
    pub fn new()->Self{Self::default()}
    pub fn reset(&mut self){self.previous=None;self.elapsed=0.0;self.delta=0.0;}
    pub fn get_delta(&self)->f64{self.delta}
    pub fn get_elapsed(&self)->f64{self.elapsed}
    pub fn get_timescale(&self)->f64{self.timescale}
    pub fn set_timescale(&mut self,value:f64)->Result<&mut Self,RuntimeError>{if !value.is_finite()||value<0.0{return Err(RuntimeError::InvalidTime);}self.timescale=value;Ok(self)}
    pub fn set_visible(&mut self,visible:bool){if self.visible!=visible{self.previous=None;self.delta=0.0;}self.visible=visible;}
    /// Caller provides monotonic seconds. Negative time and reversed timestamps
    /// are rejected without changing prior clock state.
    pub fn update(&mut self,seconds:f64)->Result<&mut Self,RuntimeError>{
        if !seconds.is_finite()||seconds<0.0||self.previous.is_some_and(|p|seconds<p){return Err(RuntimeError::InvalidTime);}
        let delta=if self.visible{self.previous.map_or(0.0,|p|(seconds-p)*self.timescale)}else{0.0};
        let elapsed=self.elapsed+delta;if !elapsed.is_finite(){return Err(RuntimeError::InvalidTime);}
        self.previous=Some(seconds);self.delta=delta;self.elapsed=elapsed;Ok(self)
    }
}

#[derive(Clone,Debug,PartialEq)]
pub struct Uniform{pub value:UniformValue}
impl Uniform{pub fn new(value:UniformValue)->Self{Self{value}}}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum UniformUsage{#[default] Static,Dynamic,Stream}
/// CPU-side uniform group contents. GPU backend handles binding/layout in the
/// renderer stage; no claim of implicit std140/WGSL buffer layout.
#[derive(Clone,Debug,Default,PartialEq)]
pub struct UniformsGroup{pub name:String,pub usage:UniformUsage,pub uniforms:Vec<Uniform>,pub version:u64}
impl UniformsGroup{
    pub fn new()->Self{Self::default()}
    pub fn set_name(&mut self,name:impl Into<String>)->Result<&mut Self,RuntimeError>{
        let name=name.into();if name.len()>4096{return Err(RuntimeError::Limit);}
        let next=self.version.checked_add(1).ok_or(RuntimeError::Limit)?;self.name=name;self.version=next;Ok(self)
    }
    pub fn set_usage(&mut self,usage:UniformUsage)->Result<&mut Self,RuntimeError>{
        let next=self.version.checked_add(1).ok_or(RuntimeError::Limit)?;self.usage=usage;self.version=next;Ok(self)
    }
    pub fn clear(&mut self)->Result<Vec<Uniform>,RuntimeError>{
        let next=self.version.checked_add(1).ok_or(RuntimeError::Limit)?;let old=std::mem::take(&mut self.uniforms);self.version=next;Ok(old)
    }

    pub fn add(&mut self,uniform:Uniform)->Result<&mut Self,RuntimeError>{
        if self.uniforms.len()>=4096{return Err(RuntimeError::Limit);}
        let next=self.version.checked_add(1).ok_or(RuntimeError::Limit)?;self.uniforms.push(uniform);self.version=next;Ok(self)
    }
    pub fn remove(&mut self,index:usize)->Result<Uniform,RuntimeError>{
        if index>=self.uniforms.len(){return Err(RuntimeError::InvalidValue);}
        let next=self.version.checked_add(1).ok_or(RuntimeError::Limit)?;let value=self.uniforms.remove(index);self.version=next;Ok(value)
    }
    pub fn mark_needs_update(&mut self)->Result<(),RuntimeError>{self.version=self.version.checked_add(1).ok_or(RuntimeError::Limit)?;Ok(())}
}

/// Native typed counterpart to r188 renderers/shaders/UniformsUtils.js.
/// These helpers clone and merge CPU-side uniform definitions only. Texture
/// wrappers are independent while their immutable Source stays shared, as in
/// Three.js Texture.clone. Render-target ownership is not represented in
/// UniformValue and GPU bindings are outside this helper's supported domain.
pub struct UniformsUtils;
impl UniformsUtils{
    const MAX_DEFINITIONS:usize=4096;
    const MAX_FLOATS:usize=1_048_576;
    fn count_value(value:&UniformValue,total:&mut usize)->Result<(),RuntimeError>{
        if let UniformValue::FloatArray(values)=value{
            *total=total.checked_add(values.len()).filter(|&n|n<=Self::MAX_FLOATS).ok_or(RuntimeError::Limit)?;
        }Ok(())
    }
    fn clone_value(value:&UniformValue)->UniformValue{
        match value{
            UniformValue::Texture(texture)=>UniformValue::Texture(std::sync::Arc::new(texture.as_ref().clone())),
            value=>value.clone(),
        }
    }
    /// Copy definitions without sharing editable texture descriptors or
    /// float array storage with the source.
    #[doc(alias="cloneUniforms")]
    pub fn clone_uniforms(source:&BTreeMap<String,UniformValue>)->Result<BTreeMap<String,UniformValue>,RuntimeError>{
        if source.len()>Self::MAX_DEFINITIONS{return Err(RuntimeError::Limit);}
        let mut total=0usize;
        for (name,value) in source{
            if name.len()>4096{return Err(RuntimeError::Limit);}Self::count_value(value,&mut total)?;
        }
        Ok(source.iter().map(|(name,value)|(name.clone(),Self::clone_value(value))).collect())
    }
    /// Later maps replace complete earlier definitions of the same name.
    /// Select the final entries before cloning, so overridden arrays do not
    /// need temporary allocations. Source maps remain unchanged.
    #[doc(alias="mergeUniforms")]
    pub fn merge_uniforms(sources:&[&BTreeMap<String,UniformValue>])->Result<BTreeMap<String,UniformValue>,RuntimeError>{
        if sources.len()>4096{return Err(RuntimeError::Limit);}
        let mut selected:BTreeMap<&str,&UniformValue>=BTreeMap::new();let mut seen=0usize;
        for source in sources{
            seen=seen.checked_add(source.len()).filter(|&n|n<=Self::MAX_DEFINITIONS*4).ok_or(RuntimeError::Limit)?;
            for (name,value) in *source{
                if name.len()>4096{return Err(RuntimeError::Limit);}
                selected.insert(name.as_str(),value);
                if selected.len()>Self::MAX_DEFINITIONS{return Err(RuntimeError::Limit);}
            }
        }
        let mut total=0usize;
        for value in selected.values(){Self::count_value(value,&mut total)?;}
        Ok(selected.into_iter().map(|(name,value)|(name.to_owned(),Self::clone_value(value))).collect())
    }
    /// New native groups with independently cloned uniform values; update
    /// versions reset because they are new unbound groups.
    #[doc(alias="cloneUniformsGroups")]
    pub fn clone_uniforms_groups(source:&[UniformsGroup])->Result<Vec<UniformsGroup>,RuntimeError>{
        if source.len()>Self::MAX_DEFINITIONS{return Err(RuntimeError::Limit);}
        let(mut total,mut count)=(0usize,0usize);
        for group in source{
            if group.name.len()>4096||group.uniforms.len()>Self::MAX_DEFINITIONS{return Err(RuntimeError::Limit);}
            count=count.checked_add(group.uniforms.len()).filter(|&n|n<=Self::MAX_DEFINITIONS).ok_or(RuntimeError::Limit)?;
            for uniform in &group.uniforms{Self::count_value(&uniform.value,&mut total)?;}
        }
        Ok(source.iter().map(|group|UniformsGroup{
            name:group.name.clone(),usage:group.usage,version:0,
            uniforms:group.uniforms.iter().map(|u|Uniform::new(Self::clone_value(&u.value))).collect(),
        }).collect())
    }
}

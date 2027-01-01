//! Only for the fixed Android descriptors in this adapter. A receiver and
//! its arguments must be live locals in the calling thread's JNI frame.
use super::calls::{method_id, object_no_args};
use crate::raw::{Env, Error, JValue, LocalClass, LocalInstance, OwnedRef, Vm, VmGlobalInstance};
use core::{
    ffi::{c_void, CStr},
    ptr::{addr_of, NonNull},
};
use std::sync::OnceLock;

type Result<T> = std::result::Result<T, Error>;
pub(super) type Obj = NonNull<c_void>;
pub(super) type Global = VmGlobalInstance<'static, 'static>;
pub(crate) static VM: OnceLock<Vm<'static>> = OnceLock::new();
pub(super) struct Jni<'a, 't>(pub(super) &'a Env<'t>);

pub(super) fn int(int: i32) -> JValue {
    JValue { int }
}
pub(super) fn obj(p: Obj) -> JValue {
    JValue { object: p.as_ptr() }
}
pub(super) fn null() -> JValue {
    JValue {
        object: core::ptr::null_mut(),
    }
}
pub(super) fn flag(v: bool) -> JValue {
    JValue {
        boolean: u8::from(v),
    }
}

impl<'a, 't> Jni<'a, 't> {
    pub(super) fn call(
        &self,
        receiver: Obj,
        class: &CStr,
        name: &CStr,
        sig: &CStr,
        args: &[JValue],
    ) -> Result<OwnedRef<'a, 't>> {
        self.call_ref(Some(receiver), class, name, sig, args)
    }
    pub(super) fn static_call(
        &self,
        class: &CStr,
        name: &CStr,
        sig: &CStr,
        args: &[JValue],
    ) -> Result<OwnedRef<'a, 't>> {
        self.call_ref(None, class, name, sig, args)
    }
    fn call_ref(
        &self,
        receiver: Option<Obj>,
        class: &CStr,
        name: &CStr,
        sig: &CStr,
        args: &[JValue],
    ) -> Result<OwnedRef<'a, 't>> {
        let env = self.0;
        let ty = env.find_class(class)?;
        let table = env.ready_table()?;
        let e = env.ptr.as_ptr();
        // SAFETY: only object returns, exact static/virtual dispatch and packed
        // JValue descriptors. Own each result even if its Java object is reused.
        unsafe {
            let delete = addr_of!((*table).delete_local_ref)
                .read()
                .ok_or(Error::MissingFunction("DeleteLocalRef"))?;
            let (target, method, call) = if let Some(p) = receiver {
                (
                    p,
                    method_id(env, &ty, name, sig, "Android method")?,
                    addr_of!((*table).call_object_method_a).read(),
                )
            } else {
                let get = addr_of!((*table).get_static_method_id)
                    .read()
                    .ok_or(Error::MissingFunction("GetStaticMethodID"))?;
                let method = env.checked_pointer(
                    get(e, ty.0.ptr.as_ptr(), name.as_ptr(), sig.as_ptr()),
                    "Android static method",
                )?;
                (
                    ty.0.ptr,
                    method,
                    addr_of!((*table).call_static_object_method_a).read(),
                )
            };
            let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
            env.owned_ref(
                call(e, target.as_ptr(), method.as_ptr(), args.as_ptr()),
                delete,
                "Android object",
            )
        }
    }
    pub(super) fn number(
        &self,
        receiver: Obj,
        class: &CStr,
        name: &CStr,
        sig: &CStr,
        args: &[JValue],
    ) -> Result<i32> {
        let env = self.0;
        let ty = env.find_class(class)?;
        let method = method_id(env, &ty, name, sig, "Android int")?;
        let table = env.ready_table()?;
        // SAFETY: the descriptors below return int or boolean, never a pointer.
        let value = unsafe {
            let e = env.ptr.as_ptr();
            if sig.to_bytes().ends_with(b")Z") {
                let call = addr_of!((*table).call_boolean_method_a)
                    .read()
                    .ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
                i32::from(call(e, receiver.as_ptr(), method.as_ptr(), args.as_ptr()))
            } else {
                let call = addr_of!((*table).call_int_method_a)
                    .read()
                    .ok_or(Error::MissingFunction("CallIntMethodA"))?;
                call(e, receiver.as_ptr(), method.as_ptr(), args.as_ptr())
            }
        };
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        Ok(value)
    }
    pub(super) fn keep(&self, p: Obj) -> Result<Global> {
        let env = self.0;
        let table = env.ready_table()?;
        // SAFETY: duplicate the borrowed service parameter, never adopt it.
        let local = unsafe {
            let new = addr_of!((*table).new_local_ref)
                .read()
                .ok_or(Error::MissingFunction("NewLocalRef"))?;
            let delete = addr_of!((*table).delete_local_ref)
                .read()
                .ok_or(Error::MissingFunction("DeleteLocalRef"))?;
            LocalInstance(env.owned_ref(
                new(env.ptr.as_ptr(), p.as_ptr()),
                delete,
                "framework object",
            )?)
        };
        VM.get().ok_or(Error::NullVm)?.keep_instance(&local)
    }
    #[cfg(feature = "ui")]
    pub(super) fn list_len(&self, list: Obj) -> Result<i32> {
        self.number(list, c"java/util/List", c"size", c"()I", &[])
    }
    pub(super) fn list_get(&self, list: Obj, i: i32) -> Result<OwnedRef<'a, 't>> {
        self.call(
            list,
            c"java/util/List",
            c"get",
            c"(I)Ljava/lang/Object;",
            &[int(i)],
        )
    }
    pub(super) fn construct(
        &self,
        name: &CStr,
        sig: &CStr,
        args: &[JValue],
    ) -> Result<OwnedRef<'a, 't>> {
        let env = self.0;
        let class = env.find_class(name)?;
        let ctor = method_id(env, &class, c"<init>", sig, "Android constructor")?;
        self.construct_resolved(&class, ctor, args)
    }
    // The caller retains the matching class and fixed constructor descriptor.
    pub(super) fn construct_resolved(
        &self,
        class: &LocalClass<'a, 't>,
        ctor: Obj,
        args: &[JValue],
    ) -> Result<OwnedRef<'a, 't>> {
        let env = self.0;
        let table = env.ready_table()?;
        // SAFETY: exact constructor resolved on this local class, packed JNI args.
        unsafe {
            let call = addr_of!((*table).new_object_a)
                .read()
                .ok_or(Error::MissingFunction("NewObjectA"))?;
            let delete = addr_of!((*table).delete_local_ref)
                .read()
                .ok_or(Error::MissingFunction("DeleteLocalRef"))?;
            let p = call(
                env.ptr.as_ptr(),
                class.0.ptr.as_ptr(),
                ctor.as_ptr(),
                args.as_ptr(),
            );
            env.owned_ref(p, delete, "Android constructor")
        }
    }
    pub(super) fn void(
        &self,
        p: Obj,
        class: &CStr,
        name: &CStr,
        sig: &CStr,
        args: &[JValue],
    ) -> Result<()> {
        let env = self.0;
        let class = env.find_class(class)?;
        let method = method_id(env, &class, name, sig, "Android method")?;
        self.call_resolved_void(p, method, args)
    }
    // Only used with live class references and fixed SDK method signatures.
    // The caller supplies a matching receiver and argument array.
    pub(super) fn call_resolved_void(&self, p: Obj, method: Obj, args: &[JValue]) -> Result<()> {
        let env = self.0;
        let table = env.ready_table()?;
        // SAFETY: all receivers are live instances of the named framework type.
        unsafe {
            let call = addr_of!((*table).call_void_method_a)
                .read()
                .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
            call(env.ptr.as_ptr(), p.as_ptr(), method.as_ptr(), args.as_ptr());
        }
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        Ok(())
    }
    pub(super) fn object(
        &self,
        p: Obj,
        class: &CStr,
        name: &CStr,
        sig: &CStr,
    ) -> Result<OwnedRef<'a, 't>> {
        let ty = self.0.find_class(class)?;
        unsafe { object_no_args(self.0, p, &ty, name, sig, "Android: object getter") }
    }
}

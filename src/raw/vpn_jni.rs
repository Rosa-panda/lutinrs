//! Only for the fixed Android descriptors in this adapter. A receiver and
//! its arguments must be live locals in the calling thread's JNI frame.
use super::*;

impl<'a, 't> Jni<'a, 't> {
    pub(in super::super) fn call(
        &self,
        receiver: Obj,
        class: &CStr,
        name: &CStr,
        sig: &CStr,
        args: &[JValue],
    ) -> Result<OwnedRef<'a, 't>> {
        self.call_ref(Some(receiver), class, name, sig, args)
    }
    pub(in super::super) fn static_call(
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
                    method_id(env, &ty, name, sig, "VPN method")?,
                    addr_of!((*table).call_object_method_a).read(),
                )
            } else {
                let get = addr_of!((*table).get_static_method_id)
                    .read()
                    .ok_or(Error::MissingFunction("GetStaticMethodID"))?;
                let method = env.checked_pointer(
                    get(e, ty.0.ptr.as_ptr(), name.as_ptr(), sig.as_ptr()),
                    "VPN static method",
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
                "VPN object",
            )
        }
    }
    pub(in super::super) fn number(
        &self,
        receiver: Obj,
        class: &CStr,
        name: &CStr,
        sig: &CStr,
        args: &[JValue],
    ) -> Result<i32> {
        let env = self.0;
        let ty = env.find_class(class)?;
        let method = method_id(env, &ty, name, sig, "VPN int")?;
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
    pub(in super::super) fn keep(&self, p: Obj) -> Result<Global> {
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
            LocalInstance(env.owned_ref(new(env.ptr.as_ptr(), p.as_ptr()), delete, "VpnService")?)
        };
        vm()?.keep_instance(&local)
    }
    pub(in super::super) fn list_len(&self, list: Obj) -> Result<i32> {
        self.number(list, c"java/util/List", c"size", c"()I", &[])
    }
    pub(in super::super) fn list_get(&self, list: Obj, i: i32) -> Result<OwnedRef<'a, 't>> {
        self.call(
            list,
            c"java/util/List",
            c"get",
            c"(I)Ljava/lang/Object;",
            &[int(i)],
        )
    }
}

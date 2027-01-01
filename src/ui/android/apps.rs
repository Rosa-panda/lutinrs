use super::*;
#[cfg(feature = "vpn")]
use crate::raw::android::calls::copy_string_array;
use crate::{
    raw::android::app_info::{field_id, int_field},
    ui::{ApplicationInfo, Bitmap},
};
const PM: &CStr = c"android/content/pm/PackageManager";
const INFO: &CStr = c"android/content/pm/ApplicationInfo";

impl<'a, 't> Jni<'a, 't> {
    fn pm(&self, context: Obj) -> Result<OwnedRef<'a, 't>> {
        self.object(
            context,
            CONTEXT,
            c"getPackageManager",
            c"()Landroid/content/pm/PackageManager;",
        )
    }
    fn label(&self, pm: Obj, info: Obj) -> Result<String> {
        let text = self.call(
            pm,
            PM,
            c"getApplicationLabel",
            c"(Landroid/content/pm/ApplicationInfo;)Ljava/lang/CharSequence;",
            &[obj(info)],
        )?;
        let string = self.object(
            text.ptr,
            c"java/lang/Object",
            c"toString",
            c"()Ljava/lang/String;",
        )?;
        let (value, _) = crate::raw::android::calls::copy_string_bounded(string, 1024)?;
        Ok(value
            .chars()
            .filter(|c| !c.is_control())
            .take(160)
            .collect())
    }
    fn package(&self, info: Obj, field: Obj) -> Result<String> {
        let env = self.0;
        let table = env.ready_table()?;
        // SAFETY: ApplicationInfo inherits PackageItemInfo.packageName: String.
        unsafe {
            let read = addr_of!((*table).get_object_field)
                .read()
                .ok_or(Error::MissingFunction("GetObjectField"))?;
            let delete = addr_of!((*table).delete_local_ref)
                .read()
                .ok_or(Error::MissingFunction("DeleteLocalRef"))?;
            copy_string(env.owned_ref(
                read(env.ptr.as_ptr(), info.as_ptr(), field.as_ptr()),
                delete,
                "packageName",
            )?)
        }
    }
}
#[cfg(feature = "vpn")]
impl<'a, 't> Jni<'a, 't> {
    fn owner_info(&self, service: Obj, uid: u32) -> Result<AppOwner> {
        let pm = self.pm(service)?;
        let packages = self.call(
            pm.ptr,
            PM,
            c"getPackagesForUid",
            c"(I)[Ljava/lang/String;",
            &[int(uid as i32)],
        )?;
        // SAFETY: PackageManager returns a String[] or null (handled above).
        // A shared UID is not proof that the first package owns the socket.
        // The bounded reader rejects larger arrays; lookup keeps just the UID.
        let package = unsafe { copy_string_array(packages, 1, 1024)? }
            .into_iter()
            .flatten()
            .next()
            .ok_or(Error::NullResult("package"))?;
        let name = new_key(self.0, &package)?;
        let info = self.call(
            pm.ptr,
            PM,
            c"getApplicationInfo",
            c"(Ljava/lang/String;I)Landroid/content/pm/ApplicationInfo;",
            &[obj(name.ptr), int(0)],
        )?;
        let label = self.label(pm.ptr, info.ptr).unwrap_or_else(|_| {
            let _ = self.0.discard_pending_exception();
            package.clone()
        });
        Ok(AppOwner {
            uid,
            package,
            label,
        })
    }
    fn socket(&self, addr: SocketAddr) -> Result<OwnedRef<'a, 't>> {
        // Numeric addresses only: no reverse lookup or untrusted host names.
        let ip = new_key(self.0, &addr.ip().to_string())?;
        self.construct(
            c"java/net/InetSocketAddress",
            c"(Ljava/lang/String;I)V",
            &[obj(ip.ptr), int(addr.port().into())],
        )
    }
}
#[cfg(feature = "vpn")]
impl Service {
    pub(super) fn lookup(
        &self,
        j: &Jni<'_, '_>,
        protocol: u8,
        local: SocketAddr,
        remote: SocketAddr,
    ) -> Result<Option<AppOwner>> {
        let cm = self.connectivity.local(j.0)?;
        let local = j.socket(local)?;
        let remote = j.socket(remote)?;
        let uid = j.number(
            cm.0.ptr,
            CM,
            c"getConnectionOwnerUid",
            c"(ILjava/net/InetSocketAddress;Ljava/net/InetSocketAddress;)I",
            &[int(protocol.into()), obj(local.ptr), obj(remote.ptr)],
        )?;
        let Ok(uid) = u32::try_from(uid) else {
            return Ok(None);
        };
        if let Some(cached) = lock(&self.owners).get(&uid) {
            return Ok(Some(cached.clone()));
        }
        let service = self.java.local(j.0)?;
        let value = j.owner_info(service.0.ptr, uid).unwrap_or_else(|_| {
            let _ = j.0.discard_pending_exception();
            AppOwner {
                uid,
                package: String::new(),
                label: format!("UID {uid}"),
            }
        });
        let mut cache = lock(&self.owners);
        if cache.len() >= 4096 {
            cache.clear();
        }
        cache.insert(uid, value.clone());
        Ok(Some(value))
    }
}
impl Frame<'_, '_> {
    pub(in super::super) fn visible_apps(&self) -> Result<Vec<ApplicationInfo>> {
        let j = &self.j;
        let pm = j.pm(self.activity)?;
        let list = j.call(
            pm.ptr,
            PM,
            c"getInstalledApplications",
            c"(I)Ljava/util/List;",
            &[int(0)],
        )?;
        let ty = j.0.find_class(INFO)?;
        let field = field_id(j.0, &ty, c"packageName", c"Ljava/lang/String;")?;
        let mut out = Vec::new();
        for i in 0..j.list_len(list.ptr)? {
            let info = j.list_get(list.ptr, i)?;
            let package = j.package(info.ptr, field)?;
            // SAFETY: these are ApplicationInfo instances from the typed Android list.
            let uid = unsafe { int_field(j.0, info.ptr, &ty, c"uid")? };
            let flags = unsafe { int_field(j.0, info.ptr, &ty, c"flags")? };
            let label = j.label(pm.ptr, info.ptr).unwrap_or_else(|_| {
                let _ = j.0.discard_pending_exception();
                package.clone()
            });
            out.push(ApplicationInfo {
                uid: uid as u32,
                package,
                label,
                system: flags & 0x81 != 0,
            });
        }
        out.sort_unstable_by(|a, b| {
            (a.system, &a.label, &a.package).cmp(&(b.system, &b.label, &b.package))
        });
        Ok(out)
    }
    pub(in super::super) fn icon(&self, package: &str) -> Result<Bitmap> {
        let j = &self.j;
        let pm = j.pm(self.activity)?;
        let package = new_key(j.0, package)?;
        let drawable = j.call(
            pm.ptr,
            PM,
            c"getApplicationIcon",
            c"(Ljava/lang/String;)Landroid/graphics/drawable/Drawable;",
            &[obj(package.ptr)],
        )?;
        let name = new_key(j.0, "ARGB_8888")?;
        let config = j.static_call(
            c"android/graphics/Bitmap$Config",
            c"valueOf",
            c"(Ljava/lang/String;)Landroid/graphics/Bitmap$Config;",
            &[obj(name.ptr)],
        )?;
        const SIZE: i32 = 96;
        let bitmap = j.static_call(
            c"android/graphics/Bitmap",
            c"createBitmap",
            c"(IILandroid/graphics/Bitmap$Config;)Landroid/graphics/Bitmap;",
            &[int(SIZE), int(SIZE), obj(config.ptr)],
        )?;
        let canvas = j.construct(
            c"android/graphics/Canvas",
            c"(Landroid/graphics/Bitmap;)V",
            &[obj(bitmap.ptr)],
        )?;
        let ty = c"android/graphics/drawable/Drawable";
        j.void(
            drawable.ptr,
            ty,
            c"setBounds",
            c"(IIII)V",
            &[int(0), int(0), int(SIZE), int(SIZE)],
        )?;
        j.void(
            drawable.ptr,
            ty,
            c"draw",
            c"(Landroid/graphics/Canvas;)V",
            &[obj(canvas.ptr)],
        )?;
        // SAFETY: fresh mutable software bitmap, no concurrent drawing. Copy
        // only visible RGBA (not stride padding) before the lock is released.
        unsafe {
            j.0.with_app_rgba_bitmap_rows(bitmap.ptr, 128 * 1024, |rows| {
                let mut pixels = Vec::with_capacity((SIZE * SIZE * 4) as usize);
                for y in 0..rows.height() {
                    pixels.extend_from_slice(rows.row(y)?);
                }
                Bitmap::from_rgba(rows.width(), rows.height(), pixels)
            })
        }
        .map_err(|_| Error::ArrayAllocationFailed)?
        .ok_or(Error::ArrayAllocationFailed)
    }
}

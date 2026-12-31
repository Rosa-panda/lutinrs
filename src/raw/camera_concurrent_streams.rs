//! Read-only Camera2 mandatory concurrent stream templates for one selected camera.
use super::super::{
    CallBooleanMethodAFn, CallIntMethodAFn, CallObjectMethodAFn, DeleteRefFn, Env, Error,
    GetArrayLengthFn, GetObjectArrayElementFn, JValue, OwnedRef,
};
use super::{calls::method_id, intent::new_key};
use core::{ffi::c_void, ptr::{self, addr_of, NonNull}};

const MAX_ROWS: usize = 32;
const MAX_SLOTS: usize = 16;
const MAX_SIZES_PER_SLOT: usize = 256;
const MAX_TOTAL_SIZES: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConcurrentStreamSize {
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConcurrentOutputRequest {
    pub format: i32,
    pub size: ConcurrentStreamSize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConcurrentStreamSlot {
    format: i32,
    input: bool,
    sizes: Vec<ConcurrentStreamSize>,
}
impl ConcurrentStreamSlot {
    /// Android's advertised format, not a dynamic-range or use-case setting.
    pub const fn format(&self) -> i32 { self.format }
    pub const fn is_input(&self) -> bool { self.input }
    /// Original SDK order. A smaller listed size is not a session guarantee.
    pub fn listed_sizes(&self) -> &[ConcurrentStreamSize] { &self.sizes }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConcurrentStreamRow(Vec<ConcurrentStreamSlot>);
impl ConcurrentStreamRow {
    pub fn slots(&self) -> &[ConcurrentStreamSlot] { &self.0 }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConcurrentStreamCatalog(Vec<ConcurrentStreamRow>);
impl ConcurrentStreamCatalog {
    pub fn rows(&self) -> &[ConcurrentStreamRow] { &self.0 }

    /// Find one output-only row listing every requested format/size, with
    /// each slot assigned once. Does not validate an Android session or
    /// guarantee all size choices, dynamic ranges, or device availability.
    pub fn find_listed_output_row(&self, outputs: &[ConcurrentOutputRequest]) -> Option<usize> {
        if outputs.is_empty() || outputs.len() > MAX_SLOTS || outputs.iter().any(|o|
            o.format <= 0 || o.size.width == 0 || o.size.height == 0
        ) {
            return None;
        }
        self.0.iter().position(|row| row_matches(&row.0, outputs))
    }
}

fn row_matches(slots: &[ConcurrentStreamSlot], requests: &[ConcurrentOutputRequest]) -> bool {
    if slots.len() != requests.len() || slots.iter().any(|s| s.input) {
        return false;
    }
    if let ([slot], [request]) = (slots, requests) {
        return slot.format == request.format && slot.sizes.contains(&request.size);
    }
    let mut edges = [0u16; MAX_SLOTS];
    for (index, request) in requests.iter().enumerate() {
        // Repeated adjacent requests still need distinct slots, but their
        // compatibility masks are identical. No search of earlier requests.
        if index != 0 && requests[index - 1] == *request {
            edges[index] = edges[index - 1];
            continue;
        }
        let mut mask = 0;
        for (slot_index, slot) in slots.iter().enumerate() {
            if slot.format == request.format && slot.sizes.contains(&request.size) {
                mask |= 1u16 << slot_index;
            }
        }
        // An impossible request cannot become possible by adding more.
        if mask == 0 { return false; }
        edges[index] = mask;
    }
    let mut owner = [None; MAX_SLOTS];
    let mut free = ((1u32 << slots.len()) - 1) as u16;
    for (index, mask) in edges[..requests.len()].iter().enumerate() {
        // Prefer an unused compatible slot. Only search an augmenting
        // path through earlier assignments when this cannot work.
        let available = mask & free;
        if available != 0 {
            let slot = available.trailing_zeros() as usize;
            free &= !(1u16 << slot);
            owner[slot] = Some(index);
        } else {
            let mut seen = 0;
            if !assign(index, &edges, &mut owner, &mut free, &mut seen) {
                return false;
            }
        }
    }
    true
}

fn assign(
    request: usize,
    edges: &[u16; MAX_SLOTS],
    owner: &mut [Option<usize>; MAX_SLOTS],
    free: &mut u16,
    seen: &mut u16,
) -> bool {
    loop {
        let available = edges[request] & !*seen;
        if available == 0 { return false; }
        let slot = available.trailing_zeros() as usize;
        *seen |= 1u16 << slot;
        if let Some(earlier) = owner[slot] {
            if !assign(earlier, edges, owner, free, seen) { continue; }
        } else {
            *free &= !(1u16 << slot);
        }
        owner[slot] = Some(request);
        return true;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConcurrentStreamCatalogQuery {
    UnsupportedApi,
    ServiceUnavailable,
    /// Android returned null for this characteristic; not a support verdict.
    NotListed,
    Listed(ConcurrentStreamCatalog),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConcurrentStreamQueryError {
    InvalidCameraId,
    InvalidCatalog,
    CatalogLimitExceeded,
    Bridge(Error),
}
impl From<Error> for ConcurrentStreamQueryError {
    fn from(error: Error) -> Self { Self::Bridge(error) }
}
impl core::fmt::Display for ConcurrentStreamQueryError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidCameraId => f.write_str("invalid selected camera identifier"),
            Self::InvalidCatalog => f.write_str("invalid mandatory concurrent stream data"),
            Self::CatalogLimitExceeded => f.write_str("mandatory concurrent stream catalog exceeds bridge limits"),
            Self::Bridge(error) => core::fmt::Display::fmt(error, f),
        }
    }
}
impl std::error::Error for ConcurrentStreamQueryError {}

type QError = ConcurrentStreamQueryError;

impl<'thread> Env<'thread> {
    /// Read one selected camera's API 30 mandatory concurrent stream
    /// catalog. No camera opens, no session setup, no permission request.
    ///
    /// # Safety
    /// Context must be an app-owned, live Android Context in this frame.
    pub unsafe fn mandatory_concurrent_camera_streams(
        &self,
        context: NonNull<c_void>,
        camera_id: &str,
    ) -> Result<ConcurrentStreamCatalogQuery, QError> {
        use ConcurrentStreamCatalogQuery as ResultState;
        if camera_id.is_empty() || camera_id.len() > 256 || camera_id.chars().any(char::is_control) {
            return Err(QError::InvalidCameraId);
        }
        if self.android_api_level()? < 30 {
            return Ok(ResultState::UnsupportedApi);
        }
        let context_class = self.find_class(c"android/content/Context")?;
        let manager_class = self.find_class(c"android/hardware/camera2/CameraManager")?;
        let characteristics_class = self.find_class(c"android/hardware/camera2/CameraCharacteristics")?;
        let service = method_id(
            self, &context_class, c"getSystemService", c"(Ljava/lang/Class;)Ljava/lang/Object;", "camera manager service",
        )?;
        let characteristics = method_id(self, &manager_class, c"getCameraCharacteristics",
            c"(Ljava/lang/String;)Landroid/hardware/camera2/CameraCharacteristics;", "camera characteristics")?;
        let get = method_id(self, &characteristics_class, c"get",
            c"(Landroid/hardware/camera2/CameraCharacteristics$Key;)Ljava/lang/Object;", "concurrent stream key")?;
        let calls = Calls::new(self)?;
        let service = match unsafe { calls.object(context, service, &[JValue { object: manager_class.0.ptr.as_ptr() }]) } {
            Ok(service) => service,
            Err(Error::NullResult(_)) => return Ok(ResultState::ServiceUnavailable),
            Err(error) => return Err(error.into()),
        };
        let id = new_key(self, camera_id)?;
        let metadata = unsafe { calls.object(service.ptr, characteristics, &[JValue { object: id.ptr.as_ptr() }]) }?;
        let table = self.ready_table()?;
        let (field, read_field) = unsafe {
            (
                addr_of!((*table).get_static_field_id).read(),
                addr_of!((*table).get_static_object_field).read(),
            )
        };
        let field = field.ok_or(Error::MissingFunction("GetStaticFieldID"))?;
        let read_field = read_field.ok_or(Error::MissingFunction("GetStaticObjectField"))?;
        let key = unsafe { field(self.ptr.as_ptr(), characteristics_class.0.ptr.as_ptr(),
            c"SCALER_MANDATORY_CONCURRENT_STREAM_COMBINATIONS".as_ptr(),
            c"Landroid/hardware/camera2/CameraCharacteristics$Key;".as_ptr()) };
        let key = self.checked_pointer(key, "SCALER_MANDATORY_CONCURRENT_STREAM_COMBINATIONS")?;
        let key = self.owned_ref(
            unsafe { read_field(self.ptr.as_ptr(), characteristics_class.0.ptr.as_ptr(), key.as_ptr()) },
            calls.delete, "concurrent stream key",
        )?;
        let rows = match unsafe { calls.object(metadata.ptr, get, &[JValue { object: key.ptr.as_ptr() }]) } {
            Ok(value) => value,
            Err(Error::NullResult(_)) => return Ok(ResultState::NotListed),
            Err(error) => return Err(error.into()),
        };
        // The SDK key is MandatoryStreamCombination[], with nested lists of
        // stock SDK classes. Check the typed array after erased get().
        let array_class = self.find_class(c"[Landroid/hardware/camera2/params/MandatoryStreamCombination;")?;
        if !unsafe { array_class.is_instance(rows.ptr) }? {
            return Err(QError::InvalidCatalog);
        }
        read_rows(self, &calls, rows.ptr).map(ResultState::Listed)
    }
}

struct Calls<'env, 'thread> {
    env: &'env Env<'thread>,
    object_call: CallObjectMethodAFn,
    int_call: CallIntMethodAFn,
    bool_call: CallBooleanMethodAFn,
    array_length: GetArrayLengthFn,
    array_element: GetObjectArrayElementFn,
    delete: DeleteRefFn,
}

impl<'env, 'thread> Calls<'env, 'thread> {
    fn new(env: &'env Env<'thread>) -> Result<Self, Error> {
        let table = env.ready_table()?;
        // SAFETY: lookup only; typed JNI ABI slots checked against NDK.
        unsafe { Ok(Self {
            env,
            object_call: addr_of!((*table).call_object_method_a).read().ok_or(Error::MissingFunction("CallObjectMethodA"))?,
            int_call: addr_of!((*table).call_int_method_a).read().ok_or(Error::MissingFunction("CallIntMethodA"))?,
            bool_call: addr_of!((*table).call_boolean_method_a).read().ok_or(Error::MissingFunction("CallBooleanMethodA"))?,
            array_length: addr_of!((*table).get_array_length).read().ok_or(Error::MissingFunction("GetArrayLength"))?,
            array_element: addr_of!((*table).get_object_array_element).read().ok_or(Error::MissingFunction("GetObjectArrayElement"))?,
            delete: addr_of!((*table).delete_local_ref).read().ok_or(Error::MissingFunction("DeleteLocalRef"))?,
        }) }
    }
    fn checked<T>(&self, value: T) -> Result<T, Error> {
        if self.env.exception_pending()? { Err(Error::PendingException) } else { Ok(value) }
    }
    unsafe fn object(&self, receiver: NonNull<c_void>, method: NonNull<c_void>, args: &[JValue])
        -> Result<OwnedRef<'env, 'thread>, Error>
    {
        let argv = if args.is_empty() { ptr::null() } else { args.as_ptr() };
        let raw = unsafe { (self.object_call)(self.env.ptr.as_ptr(), receiver.as_ptr(), method.as_ptr(), argv) };
        self.env.owned_ref(raw, self.delete, "concurrent stream object")
    }
    unsafe fn int(&self, receiver: NonNull<c_void>, method: NonNull<c_void>) -> Result<i32, Error> {
        self.checked(unsafe { (self.int_call)(self.env.ptr.as_ptr(), receiver.as_ptr(), method.as_ptr(), ptr::null()) })
    }
    unsafe fn boolean(&self, receiver: NonNull<c_void>, method: NonNull<c_void>) -> Result<bool, Error> {
        self.checked(unsafe { (self.bool_call)(self.env.ptr.as_ptr(), receiver.as_ptr(), method.as_ptr(), ptr::null()) } != 0)
    }
}

fn bounded(count: i32, max: usize) -> Result<usize, QError> {
    let value = usize::try_from(count).map_err(|_| QError::InvalidCatalog)?;
    if value > max { Err(QError::CatalogLimitExceeded) } else { Ok(value) }
}
fn reserve<T>(count: usize) -> Result<Vec<T>, QError> {
    let mut result = Vec::new();
    result.try_reserve_exact(count).map_err(|_| Error::ArrayAllocationFailed)?;
    Ok(result)
}

fn read_rows(env: &Env<'_>, calls: &Calls<'_, '_>, rows: NonNull<c_void>) -> Result<ConcurrentStreamCatalog, QError> {
    let list = env.find_class(c"java/util/List")?;
    let row_type = env.find_class(c"android/hardware/camera2/params/MandatoryStreamCombination")?;
    let slot = env.find_class(c"android/hardware/camera2/params/MandatoryStreamCombination$MandatoryStreamInformation")?;
    let size = env.find_class(c"android/util/Size")?;
    let length = method_id(env, &list, c"size", c"()I", "stream list length")?;
    let at = method_id(env, &list, c"get", c"(I)Ljava/lang/Object;", "stream list element")?;
    let row_slots = method_id(env, &row_type, c"getStreamsInformation", c"()Ljava/util/List;", "mandatory stream slots")?;
    let slot_sizes = method_id(env, &slot, c"getAvailableSizes", c"()Ljava/util/List;", "mandatory stream sizes")?;
    let format = method_id(env, &slot, c"getFormat", c"()I", "format")?;
    let input = method_id(env, &slot, c"isInput", c"()Z", "stream direction")?;
    let width = method_id(env, &size, c"getWidth", c"()I", "stream width")?;
    let height = method_id(env, &size, c"getHeight", c"()I", "stream height")?;

    // SAFETY: exact typed array class was checked and SDK element types are fixed.
    let count = bounded(calls.checked(unsafe { (calls.array_length)(env.ptr.as_ptr(), rows.as_ptr()) })?, MAX_ROWS)?;
    let mut result = reserve(count)?;
    let mut remaining_sizes = MAX_TOTAL_SIZES;
    for index in 0..count {
        let raw = unsafe { (calls.array_element)(env.ptr.as_ptr(), rows.as_ptr(), index as i32) };
        let row = env.owned_ref(raw, calls.delete, "concurrent stream row")?;
        // Use stock SDK lists without trusting an index before validating size.
        let streams = unsafe { calls.object(row.ptr, row_slots, &[]) }?;
        let count = bounded(unsafe { calls.int(streams.ptr, length) }?, MAX_SLOTS)?;
        if count == 0 { return Err(QError::InvalidCatalog); }
        let mut slots = reserve(count)?;
        for index in 0..count {
            let stream = unsafe { calls.object(streams.ptr, at, &[JValue { int: index as i32 }]) }?;
            let fmt = unsafe { calls.int(stream.ptr, format) }?;
            let is_input = unsafe { calls.boolean(stream.ptr, input) }?;
            if fmt <= 0 { return Err(QError::InvalidCatalog); }
            let sizes = unsafe { calls.object(stream.ptr, slot_sizes, &[]) }?;
            let count = bounded(unsafe { calls.int(sizes.ptr, length) }?, MAX_SIZES_PER_SLOT)?;
            if count == 0 { return Err(QError::InvalidCatalog); }
            remaining_sizes = remaining_sizes.checked_sub(count).ok_or(QError::CatalogLimitExceeded)?;
            let mut dimensions = reserve(count)?;
            for index in 0..count {
                let item = unsafe { calls.object(sizes.ptr, at, &[JValue { int: index as i32 }]) }?;
                let w = unsafe { calls.int(item.ptr, width) }?;
                let h = unsafe { calls.int(item.ptr, height) }?;
                if w <= 0 || h <= 0 { return Err(QError::InvalidCatalog); }
                dimensions.push(ConcurrentStreamSize { width: w as u32, height: h as u32 });
            }
            slots.push(ConcurrentStreamSlot { format: fmt, input: is_input, sizes: dimensions });
        }
        result.push(ConcurrentStreamRow(slots));
    }
    Ok(ConcurrentStreamCatalog(result))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(width: u32, height: u32) -> ConcurrentStreamSize { ConcurrentStreamSize { width, height } }
    fn slot(format: i32, sizes: Vec<ConcurrentStreamSize>) -> ConcurrentStreamSlot {
        ConcurrentStreamSlot { format, sizes, input: false }
    }
    fn request(format: i32, size: ConcurrentStreamSize) -> ConcurrentOutputRequest {
        ConcurrentOutputRequest { format, size }
    }

    #[test]
    fn reassigns_an_earlier_output_to_match_each_slot_once() {
        let small = size(640, 480);
        let large = size(1920, 1080);
        let catalog = ConcurrentStreamCatalog(vec![
            ConcurrentStreamRow(vec![slot(35, vec![small, large]), slot(35, vec![small])]),
        ]);
        assert_eq!(catalog.find_listed_output_row(&[request(35, small), request(35, large)]), Some(0));
        assert_eq!(catalog.find_listed_output_row(&[request(35, large), request(35, small)]), Some(0));
        assert_eq!(catalog.find_listed_output_row(&[request(35, large), request(35, large)]), None);
        assert_eq!(catalog.find_listed_output_row(&[request(35, small)]), None);
    }

    #[test]
    fn does_not_mix_rows_strip_inputs_or_accept_unlisted_resolutions() {
        let p = size(1280, 720);
        let small = size(640, 480);
        let input = ConcurrentStreamSlot { input: true, ..slot(35, vec![p]) };
        let catalog = ConcurrentStreamCatalog(vec![
            ConcurrentStreamRow(vec![slot(35, vec![p]), slot(34, vec![small])]),
            ConcurrentStreamRow(vec![slot(35, vec![small]), slot(34, vec![p])]),
            ConcurrentStreamRow(vec![input, slot(34, vec![p])]),
        ]);
        assert_eq!(catalog.find_listed_output_row(&[request(35, p), request(34, p)]), None);
        assert_eq!(catalog.find_listed_output_row(&[request(35, size(1280, 721)), request(34, small)]), None);
        assert_eq!(catalog.find_listed_output_row(&[request(35, small), request(34, p)]), Some(1));
    }
    #[test]
    fn matches_every_small_bipartite_graph_against_exhaustive_assignment() {
        fn oracle(edges: &[u16], used: u16) -> bool {
            let Some((&first, rest)) = edges.split_first() else { return true };
            (0..MAX_SLOTS).any(|bit| {
                let flag = 1u16 << bit;
                first & flag != 0 && used & flag == 0 && oracle(rest, used | flag)
            })
        }
        for n in 1..=4 {
            let requests: Vec<_> = (0..n).map(|i| request(35, size(i as u32 + 1, 1))).collect();
            for graph in 0..(1u32 << (n * n)) {
                let mut masks = [0u16; 4];
                for (i, mask) in masks.iter_mut().take(n).enumerate() {
                    *mask = ((graph >> (i*n)) & ((1<<n)-1)) as u16;
                }
                let slots: Vec<_> = (0..n).map(|column| {
                    let sizes = (0..n).filter(|&i| masks[i] & (1u16<<column) != 0)
                        .map(|i| requests[i].size).collect();
                    slot(35, sizes)
                }).collect();
                assert_eq!(row_matches(&slots, &requests), oracle(&masks[..n], 0), "n={n}, graph={graph}");
            }
        }
        let repeated = request(35, size(1920, 1080));
        let eight = vec![slot(35, vec![repeated.size]); 16];
        assert!(row_matches(&eight, &[repeated; 16]));
        let mut impossible = eight;
        impossible[15].sizes.clear();
        assert!(!row_matches(&impossible, &[repeated; 16]));
    }

}

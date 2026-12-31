use std::io;

#[cfg(target_os = "android")]
use super::{
    mp4_explicit_track_end_supported, AtomicAvcMp4Muxer, AvcSurfaceEncodeConfig, CodecOutput,
    EglDisplay, MediaCodecError, NativeAvcSurfaceEncoder,
};
#[cfg(target_os = "android")]
use std::{
    ffi::OsStr,
    fs::File,
    time::{Duration, Instant},
};

/// Output size, frame rate and timeline for [`encode_rgba_avc`] (Android API 30+).
/// Both dimensions must be even and in 16..=4096. The device encoder may
/// impose tighter size, rate or alignment limits.
#[cfg(target_os = "android")]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RgbaAvcConfig {
    pub width: u32,
    pub height: u32,
    /// Whole frames per second, 1..=120.
    pub fps: u32,
    /// Target bits per second, 16_000..=40_000_000.
    pub bitrate: u32,
    /// Exclusive track end in microseconds, positive and representable in EGL nanoseconds.
    pub duration_us: u64,
}

fn frame_times(fps: u32, duration_us: u64) -> io::Result<impl Iterator<Item = u64> + Clone> {
    if !(1..=120).contains(&fps) || !(1..=i64::MAX as u64 / 1000).contains(&duration_us) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "use 1..=120 fps and a positive duration that fits in signed EGL nanoseconds",
        ));
    }
    // Both products fit u64 under the bounds above. Round only the final
    // division, never accumulate a rounded frame interval.
    let fps = u64::from(fps);
    let count = (duration_us * fps).div_ceil(1_000_000);
    Ok((0..count).map(move |i| i * 1_000_000 / fps))
}

/// Encode RGBA frames to a silent H.264/AVC MP4 on a worker thread (Android API 30+).
///
/// Requires `media-codec`, a recordable EGL window and no current EGL context
/// on this thread. No permission is needed. `target` is one entry in the open
/// app-owned `directory`, published atomically by [`AtomicAvcMp4Muxer`].
///
/// `frame` receives `floor(index * 1_000_000 / fps)` microseconds starting at
/// zero, strictly before `duration_us`. Fill the whole reused buffer with
/// tightly packed RGBA8 rows, left to right from the top left. Alpha is ignored.
/// The last frame ends at `duration_us` subject to MP4 timescale rounding.
/// Dropped or reordered frames fail the export rather than changing its timing.
///
/// Both callbacks run on the calling thread. Cancellation returns
/// [`io::ErrorKind::Interrupted`]; callback errors propagate unchanged.
/// Neither publishes the staged file. A directory sync error after successful
/// publication is reported separately by the underlying [`super::AtomicAvcError`].
#[cfg(target_os = "android")]
#[doc(alias = "render")]
#[doc(alias = "mp4")]
#[doc(alias = "h264")]
pub fn encode_rgba_avc(
    directory: &File,
    target: &OsStr,
    config: RgbaAvcConfig,
    canceled: impl Fn() -> bool,
    mut frame: impl FnMut(u64, &mut [u8]) -> io::Result<()>,
) -> io::Result<()> {
    let check = || {
        if canceled() {
            Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "AVC export canceled",
            ))
        } else {
            Ok(())
        }
    };
    check()?;
    let times = frame_times(config.fps, config.duration_us)?;
    if !mp4_explicit_track_end_supported() {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "explicit MP4 track duration requires Android API 30+",
        ));
    }
    // MediaFormat.KEY_MAX_B_FRAMES defaults to zero. Verify actual output
    // timestamps as well: this muxer cannot represent reordered pictures.
    let mut encoder = NativeAvcSurfaceEncoder::new(AvcSurfaceEncodeConfig {
        width: config.width,
        height: config.height,
        frames_per_second: config.fps,
        bitrate: config.bitrate,
        keyframe_seconds: 1,
    })
    .map_err(|e| match e {
        MediaCodecError::InvalidConfig => io::Error::new(
            io::ErrorKind::InvalidInput,
            "use even AVC dimensions in 16..=4096 and a bitrate in 16_000..=40_000_000",
        ),
        _ => io::Error::other(e),
    })?;
    // A sync request is a hint; only the packet flag proves a sync point.
    let _ = encoder.request_sync_frame();
    let mut expected = times.clone();
    let mut muxer = None;
    let mut consume = |event: CodecOutput<'_>| -> io::Result<bool> {
        match event {
            CodecOutput::WouldBlock | CodecOutput::BuffersChanged => {}
            CodecOutput::FormatChanged(format) => {
                if muxer.is_some() {
                    return Err(io::Error::other("AVC format changed during MP4 export"));
                }
                muxer = Some(
                    AtomicAvcMp4Muxer::new(directory, target, &format).map_err(io::Error::other)?,
                );
            }
            CodecOutput::Packet(packet) => {
                let info = packet.info();
                if !info.is_config() && !packet.bytes().is_empty() {
                    const BUFFER_FLAG_PARTIAL_FRAME: u32 = 8;
                    if info.flags & BUFFER_FLAG_PARTIAL_FRAME != 0 {
                        return Err(io::Error::other("AVC encoder returned a partial frame"));
                    }
                    let time = expected
                        .next()
                        .ok_or_else(|| io::Error::other("extra AVC frame"))?;
                    if time == 0 && !info.is_sync() {
                        return Err(io::Error::other("first AVC frame is not a sync frame"));
                    }
                    if info.presentation_time_us != time as i64 {
                        return Err(io::Error::other(format!(
                            "expected AVC frame at {time} us, got {} us",
                            info.presentation_time_us
                        )));
                    }
                    muxer
                        .as_mut()
                        .ok_or_else(|| io::Error::other("AVC frame before output format"))?
                        .write_packet(&packet)
                        .map_err(io::Error::other)?;
                }
                packet.release().map_err(io::Error::other)?;
                return Ok(info.is_eos());
            }
        }
        Ok(false)
    };
    {
        let (window, mut drain) = encoder.split().map_err(io::Error::other)?;
        let display = EglDisplay::initialize_default().map_err(io::Error::other)?;
        let egl = display
            .recordable_window_config()
            .map_err(io::Error::other)?;
        let mut surface = egl.window(window).map_err(io::Error::other)?;
        let size = surface.size().map_err(io::Error::other)?;
        if size != (config.width as i32, config.height as i32) {
            return Err(io::Error::other(
                "AVC input surface has the wrong dimensions",
            ));
        }
        let mut context = egl.context().map_err(io::Error::other)?;
        let current = context.bind(&mut surface).map_err(io::Error::other)?;
        gl::prepare(&current, size)?;
        current.unbind().map_err(io::Error::other)?;

        // NativeAvcSurfaceEncoder checked both dimensions before opening.
        let len = config.width as usize * config.height as usize * 4;
        let mut rgba = Vec::new();
        rgba.try_reserve_exact(len)
            .map_err(|e| io::Error::new(io::ErrorKind::OutOfMemory, e))?;
        rgba.resize(len, 0);
        for time in times {
            check()?;
            frame(time, &mut rgba)?;
            check()?;
            // Release every available output slot before a potentially blocking swap.
            loop {
                let event = drain.poll(Duration::ZERO).map_err(io::Error::other)?;
                if matches!(event, CodecOutput::WouldBlock) {
                    break;
                }
                if consume(event)? {
                    return Err(io::Error::other(
                        "AVC encoder ended before input was complete",
                    ));
                }
                check()?;
            }
            // Never expose the private context or its GL state to either callback.
            let mut current = context.bind(&mut surface).map_err(io::Error::other)?;
            gl::draw(&current, size, &rgba)?;
            current
                .swap_at_presentation_time(Duration::from_micros(time))
                .map_err(io::Error::other)?;
            current.unbind().map_err(io::Error::other)?;
        }
        check()?;
        // Signal EOS and drain while the EGL window surface is still
        // connected. Destroying the producer first can discard frames that
        // were swapped but not yet acquired by the encoder.
        drain.finish_input().map_err(io::Error::other)?;
        let start = Instant::now();
        loop {
            check()?;
            if start.elapsed() >= Duration::from_secs(10) {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "AVC encoder did not finish",
                ));
            }
            let event = drain
                .poll(Duration::from_millis(20))
                .map_err(io::Error::other)?;
            if consume(event)? {
                break;
            }
        }
        // The surface, context and display drop here, after the EOS packet.
    }
    encoder.close().map_err(io::Error::other)?;
    if expected.next().is_some() {
        return Err(io::Error::other("AVC encoder omitted one or more frames"));
    }
    let mut muxer = muxer.ok_or_else(|| io::Error::other("missing AVC output format"))?;
    muxer
        .end_at(config.duration_us as i64)
        .map_err(io::Error::other)?;
    check()?;
    muxer.finish().map_err(io::Error::other)
}

#[cfg(target_os = "android")]
mod gl {
    use crate::native::CurrentEgl;
    use core::ffi::{c_char, c_void};
    use std::io;

    const TEXTURE_2D: u32 = 0x0de1;
    const RGBA: u32 = 0x1908;
    const UNSIGNED_BYTE: u32 = 0x1401;
    const NEAREST: i32 = 0x2600;
    const CLAMP_TO_EDGE: i32 = 0x812f;

    #[link(name = "GLESv2")]
    unsafe extern "C" {
        fn glCreateProgram() -> u32;
        fn glCreateShader(kind: u32) -> u32;
        fn glShaderSource(
            shader: u32,
            count: i32,
            sources: *const *const c_char,
            lengths: *const i32,
        );
        fn glCompileShader(shader: u32);
        fn glGetShaderiv(shader: u32, key: u32, value: *mut i32);
        fn glAttachShader(program: u32, shader: u32);
        fn glDeleteShader(shader: u32);
        fn glBindAttribLocation(program: u32, index: u32, name: *const c_char);
        fn glLinkProgram(program: u32);
        fn glGetProgramiv(program: u32, key: u32, value: *mut i32);
        fn glUseProgram(program: u32);
        fn glDeleteProgram(program: u32);
        fn glEnableVertexAttribArray(index: u32);
        fn glVertexAttribPointer(
            index: u32,
            size: i32,
            kind: u32,
            normalized: u8,
            stride: i32,
            data: *const c_void,
        );
        fn glGenTextures(count: i32, textures: *mut u32);
        fn glBindTexture(target: u32, name: u32);
        fn glTexParameteri(target: u32, key: u32, value: i32);
        fn glTexImage2D(
            target: u32,
            level: i32,
            internal: i32,
            w: i32,
            h: i32,
            border: i32,
            format: u32,
            kind: u32,
            data: *const c_void,
        );
        fn glTexSubImage2D(
            target: u32,
            level: i32,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
            format: u32,
            kind: u32,
            data: *const c_void,
        );
        fn glViewport(x: i32, y: i32, width: i32, height: i32);
        fn glGetIntegerv(name: u32, value: *mut i32);
        fn glDisable(cap: u32);
        fn glDrawArrays(mode: u32, first: i32, count: i32);
        fn glGetError() -> u32;
    }

    fn check(operation: &str) -> io::Result<()> {
        let code = unsafe { glGetError() };
        if code == 0 {
            Ok(())
        } else {
            Err(io::Error::other(format!(
                "{operation}: GLES error {code:#x}"
            )))
        }
    }

    pub(super) fn prepare(_current: &CurrentEgl<'_, '_, '_>, (w, h): (i32, i32)) -> io::Result<()> {
        static QUAD: [f32; 8] = [-1., -1., 1., -1., -1., 1., 1., 1.];
        let varying = c"
            #ifdef GL_FRAGMENT_PRECISION_HIGH
            precision highp float;
            #else
            precision mediump float;
            #endif
            varying vec2 uv;
        ";
        // Texture row zero is the callback's top row, so sample v=0 at clip y=+1.
        let vertex = c"
            attribute vec2 position;
            void main() {
                gl_Position = vec4(position, 0.0, 1.0);
                uv = position * vec2(0.5, -0.5) + 0.5;
            }";
        let fragment = c"
            uniform sampler2D pixels;
            void main() { gl_FragColor = vec4(texture2D(pixels, uv).rgb, 1.0); }";
        // SAFETY: fresh, unshared ES2 context. The source pointers refer to
        // terminated strings, the client array is static and no VBO is bound.
        // Destroying this context reclaims all its objects even on early return.
        unsafe {
            let program = glCreateProgram();
            if program == 0 {
                return Err(io::Error::other("cannot create AVC blit program"));
            }
            let shaders = [(0x8b31, "vertex", vertex), (0x8b30, "fragment", fragment)];
            for (kind, stage, source) in shaders {
                let shader = glCreateShader(kind);
                if shader == 0 {
                    return Err(io::Error::other("cannot create AVC shader"));
                }
                let sources = [varying.as_ptr(), source.as_ptr()];
                glShaderSource(shader, 2, sources.as_ptr(), core::ptr::null());
                glCompileShader(shader);
                let mut compiled = 0;
                glGetShaderiv(shader, 0x8b81, &mut compiled); // COMPILE_STATUS
                if compiled == 0 {
                    return Err(io::Error::other(format!(
                        "cannot compile AVC {stage} shader"
                    )));
                }
                glAttachShader(program, shader);
                glDeleteShader(shader);
            }
            glBindAttribLocation(program, 0, c"position".as_ptr());
            glLinkProgram(program);
            let mut linked = 0;
            glGetProgramiv(program, 0x8b82, &mut linked); // LINK_STATUS
            if linked == 0 {
                return Err(io::Error::other("cannot link AVC blit program"));
            }
            glUseProgram(program);
            glDeleteProgram(program); // Retained while current in this context.
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 2, 0x1406, 0, 0, QUAD.as_ptr().cast()); // FLOAT
            glViewport(0, 0, w, h);
            // GLES silently clamps oversized viewports instead of raising an error.
            let mut viewport = [0; 4];
            glGetIntegerv(0x0ba2, viewport.as_mut_ptr()); // VIEWPORT
            if viewport != [0, 0, w, h] {
                return Err(io::Error::other("AVC frame exceeds the GLES viewport"));
            }
            glDisable(0x0bd0); // DITHER

            // Sampler and active texture both default to unit zero. Non-power-of-two
            // textures require non-mipmapped filtering and edge clamping in ES2.
            let mut texture = 0;
            glGenTextures(1, &mut texture);
            glBindTexture(TEXTURE_2D, texture);
            glTexParameteri(TEXTURE_2D, 0x2800, NEAREST); // MAG_FILTER
            glTexParameteri(TEXTURE_2D, 0x2801, NEAREST); // MIN_FILTER
            glTexParameteri(TEXTURE_2D, 0x2802, CLAMP_TO_EDGE); // WRAP_S
            glTexParameteri(TEXTURE_2D, 0x2803, CLAMP_TO_EDGE); // WRAP_T
            glTexImage2D(
                TEXTURE_2D,
                0,
                RGBA as i32,
                w,
                h,
                0,
                RGBA,
                UNSIGNED_BYTE,
                core::ptr::null(),
            );
        }
        check("prepare AVC texture")
    }

    pub(super) fn draw(
        _current: &CurrentEgl<'_, '_, '_>,
        (w, h): (i32, i32),
        rgba: &[u8],
    ) -> io::Result<()> {
        assert_eq!(rgba.len(), w as usize * h as usize * 4);
        // SAFETY: same private context and fixed size as prepare. RGBA8 rows
        // meet the default 4-byte unpack alignment. GL consumes the client
        // bytes before returning; the next callback may reuse them immediately.
        unsafe {
            glTexSubImage2D(
                TEXTURE_2D,
                0,
                0,
                0,
                w,
                h,
                RGBA,
                UNSIGNED_BYTE,
                rgba.as_ptr().cast(),
            );
            glDrawArrays(0x0005, 0, 4); // TRIANGLE_STRIP
        }
        check("draw AVC frame")
    }
}

#[cfg(test)]
mod tests {
    use super::frame_times;

    #[test]
    fn exact_frame_grid_and_partial_tail() {
        assert_eq!(frame_times(30, 1).unwrap().collect::<Vec<_>>(), [0]);
        assert_eq!(
            frame_times(30, 100_000).unwrap().collect::<Vec<_>>(),
            [0, 33_333, 66_666]
        );
        assert_eq!(frame_times(30, 100_001).unwrap().last(), Some(100_000));
        assert_eq!(
            frame_times(60, 3_600_000_001).unwrap().nth(216_000),
            Some(3_600_000_000)
        );
        assert!(frame_times(0, 1).is_err());
        assert!(frame_times(30, 0).is_err());
        assert!(frame_times(120, i64::MAX as u64 / 1000 + 1).is_err());
    }
}

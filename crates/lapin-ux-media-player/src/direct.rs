//! The graphics card path. mpv draws with OpenGL ES into buffers on the card,
//! and in full screen the compositor shows those buffers as they are, on a
//! surface under the window, without a copy through memory. In a window the
//! same renderer's picture is read back and goes the copy path's way.
//! Everything here runs on the video thread. libEGL, libgbm and libGLESv2 are
//! loaded on first use, so a system that cannot do this keeps the copy path.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::fs::{File, OpenOptions};
use std::os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd};
use std::pin::Pin;
use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::task::{Context, Wake, Waker};
use std::time::{Duration, Instant};

use cosmic::iced::platform_specific::shell::subsurface_widget::{
    BufferSource, Dmabuf, Plane, SubsurfaceBuffer, SubsurfaceBufferRelease,
};
use libloading::Library;
use libmpv2_sys as ffi;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_buffer::WlBuffer, wl_registry::WlRegistry};
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle};
use wayland_protocols::wp::linux_dmabuf::zv1::client::{
    zwp_linux_buffer_params_v1::{self, ZwpLinuxBufferParamsV1},
    zwp_linux_dmabuf_v1::{self, ZwpLinuxDmabufV1},
};

const EGL_NONE: i32 = 0x3038;
const EGL_EXTENSIONS: i32 = 0x3055;
const EGL_HEIGHT: i32 = 0x3056;
const EGL_WIDTH: i32 = 0x3057;
const EGL_CONTEXT_MAJOR_VERSION: i32 = 0x3098;
const EGL_OPENGL_ES_API: u32 = 0x30A0;
const EGL_PLATFORM_GBM_KHR: u32 = 0x31D7;
const EGL_LINUX_DMA_BUF_EXT: u32 = 0x3270;
const EGL_LINUX_DRM_FOURCC_EXT: i32 = 0x3271;
/// For each plane: descriptor, offset, pitch, modifier low, modifier high.
const EGL_PLANES: [[i32; 5]; 4] = [
    [0x3272, 0x3273, 0x3274, 0x3443, 0x3444],
    [0x3275, 0x3276, 0x3277, 0x3445, 0x3446],
    [0x3278, 0x3279, 0x327A, 0x3447, 0x3448],
    [0x3440, 0x3441, 0x3442, 0x3449, 0x344A],
];

const GL_TEXTURE_2D: u32 = 0x0DE1;
const GL_UNSIGNED_BYTE: u32 = 0x1401;
const GL_RGBA: u32 = 0x1908;
const GL_LINEAR: i32 = 0x2601;
const GL_TEXTURE_MAG_FILTER: u32 = 0x2800;
const GL_TEXTURE_MIN_FILTER: u32 = 0x2801;
const GL_COLOR_ATTACHMENT0: u32 = 0x8CE0;
const GL_FRAMEBUFFER_COMPLETE: u32 = 0x8CD5;
const GL_FRAMEBUFFER: u32 = 0x8D40;
const GL_RENDERBUFFER: u32 = 0x8D41;

const GBM_BO_USE_RENDERING: u32 = 4;
/// XRGB8888: every compositor takes it, and the picture is opaque.
const XR24: u32 = 0x3432_5258;
/// "The driver knows the layout": the modifier for buffers made without one.
const MOD_INVALID: u64 = 0x00ff_ffff_ffff_ffff;

/// Buffers a full screen picture goes round: two waiting for the app, one
/// shown by it, one held by the compositor, one being drawn.
const SLOTS: usize = 5;
const PROBE_SIZE: (u32, u32) = (256, 256);
const PROBE_WAIT: Duration = Duration::from_secs(1);

/// Functions taken from a library at run time. Each field is named and typed
/// as the C symbol it holds.
macro_rules! table {
    ($name:ident { $($f:ident: fn($($a:ty),*) $(-> $r:ty)?;)* }) => {
        #[allow(non_snake_case)]
        struct $name {
            $($f: unsafe extern "C" fn($($a),*) $(-> $r)?,)*
        }

        impl $name {
            fn load(find: &dyn Fn(&CStr) -> *mut c_void) -> Result<Self, String> {
                Ok(Self {
                    $($f: {
                        let symbol = concat!(stringify!($f), "\0").as_bytes();
                        let at = CStr::from_bytes_with_nul(symbol).map(find).unwrap_or(null_mut());
                        if at.is_null() {
                            return Err(format!("{} is missing", stringify!($f)));
                        }
                        // SAFETY: the symbol's C declaration is the one written here
                        unsafe {
                            std::mem::transmute::<*mut c_void, unsafe extern "C" fn($($a),*) $(-> $r)?>(at)
                        }
                    },)*
                })
            }
        }
    };
}

// Displays, contexts, images and buffer objects are all opaque pointers.
table!(Egl {
    eglGetProcAddress: fn(*const c_char) -> *mut c_void;
    eglGetPlatformDisplay: fn(u32, *mut c_void, *const isize) -> *mut c_void;
    eglInitialize: fn(*mut c_void, *mut i32, *mut i32) -> u32;
    eglTerminate: fn(*mut c_void) -> u32;
    eglBindAPI: fn(u32) -> u32;
    eglQueryString: fn(*mut c_void, i32) -> *const c_char;
    eglCreateContext: fn(*mut c_void, *mut c_void, *mut c_void, *const i32) -> *mut c_void;
    eglDestroyContext: fn(*mut c_void, *mut c_void) -> u32;
    eglMakeCurrent: fn(*mut c_void, *mut c_void, *mut c_void, *mut c_void) -> u32;
});

table!(EglImage {
    eglCreateImageKHR: fn(*mut c_void, *mut c_void, u32, *mut c_void, *const i32) -> *mut c_void;
    eglDestroyImageKHR: fn(*mut c_void, *mut c_void) -> u32;
});

table!(Gbm {
    gbm_create_device: fn(c_int) -> *mut c_void;
    gbm_device_destroy: fn(*mut c_void);
    gbm_bo_create: fn(*mut c_void, u32, u32, u32, u32) -> *mut c_void;
    gbm_bo_create_with_modifiers: fn(*mut c_void, u32, u32, u32, *const u64, u32) -> *mut c_void;
    gbm_bo_destroy: fn(*mut c_void);
    gbm_bo_get_modifier: fn(*mut c_void) -> u64;
    gbm_bo_get_plane_count: fn(*mut c_void) -> c_int;
    gbm_bo_get_fd_for_plane: fn(*mut c_void, c_int) -> c_int;
    gbm_bo_get_stride_for_plane: fn(*mut c_void, c_int) -> u32;
    gbm_bo_get_offset: fn(*mut c_void, c_int) -> u32;
});

table!(Gl {
    glGenRenderbuffers: fn(i32, *mut u32);
    glDeleteRenderbuffers: fn(i32, *const u32);
    glBindRenderbuffer: fn(u32, u32);
    glGenFramebuffers: fn(i32, *mut u32);
    glDeleteFramebuffers: fn(i32, *const u32);
    glBindFramebuffer: fn(u32, u32);
    glGenTextures: fn(i32, *mut u32);
    glDeleteTextures: fn(i32, *const u32);
    glBindTexture: fn(u32, u32);
    glTexImage2D: fn(u32, i32, i32, i32, i32, i32, u32, u32, *const c_void);
    glTexParameteri: fn(u32, u32, i32);
    glFramebufferRenderbuffer: fn(u32, u32, u32, u32);
    glFramebufferTexture2D: fn(u32, u32, u32, u32, i32);
    glCheckFramebufferStatus: fn(u32) -> u32;
    glEGLImageTargetRenderbufferStorageOES: fn(u32, *mut c_void);
    glReadPixels: fn(i32, i32, i32, i32, u32, u32, *mut c_void);
    glGetError: fn() -> u32;
    glFinish: fn();
});

struct Libs {
    egl: Egl,
    image: EglImage,
    gbm: Gbm,
    gl: Gl,
    // never unloaded: the functions above live in them
    gles: Library,
    _egl: Library,
    _gbm: Library,
}

static LIBS: OnceLock<Result<Libs, String>> = OnceLock::new();

/// The address of `name` in `library`, or null.
fn symbol(library: &Library, name: &CStr) -> *mut c_void {
    // SAFETY: only the address is read here; `table!` gives it its C type
    unsafe { library.get::<*mut c_void>(name.to_bytes_with_nul()) }
        .map(|s| *s)
        .unwrap_or(null_mut())
}

impl Libs {
    fn load() -> Result<Self, String> {
        let open = |name: &str| {
            // SAFETY: the system's graphics libraries, whose loading runs no
            // code that depends on this program's state
            unsafe { Library::new(name) }.map_err(|e| format!("{name} could not be loaded ({e})"))
        };
        let egl_library = open("libEGL.so.1")?;
        let gbm_library = open("libgbm.so.1")?;
        let gles = open("libGLESv2.so.2")?;
        let egl = Egl::load(&|name| symbol(&egl_library, name))?;
        let drawing = |name: &CStr| {
            // SAFETY: a C string, as the function asks
            let at = unsafe { (egl.eglGetProcAddress)(name.as_ptr()) };
            if at.is_null() { symbol(&gles, name) } else { at }
        };
        let image = EglImage::load(&drawing)?;
        let gl = Gl::load(&drawing)?;
        let gbm = Gbm::load(&|name| symbol(&gbm_library, name))?;
        Ok(Self { egl, image, gbm, gl, gles, _egl: egl_library, _gbm: gbm_library })
    }

    fn gl_symbol(&self, name: &CStr) -> *mut c_void {
        // SAFETY: a C string, as the function asks
        let at = unsafe { (self.egl.eglGetProcAddress)(name.as_ptr()) };
        if at.is_null() { symbol(&self.gles, name) } else { at }
    }
}

fn libs() -> Result<&'static Libs, String> {
    LIBS.get_or_init(Libs::load).as_ref().map_err(Clone::clone)
}

/// How mpv finds the OpenGL functions it draws with.
unsafe extern "C" fn proc_address(_: *mut c_void, name: *const c_char) -> *mut c_void {
    match LIBS.get() {
        // SAFETY: mpv passes a C string
        Some(Ok(libs)) => libs.gl_symbol(unsafe { CStr::from_ptr(name) }),
        _ => null_mut(),
    }
}

/// One render node with an OpenGL ES context, current on this thread.
struct Gpu {
    libs: &'static Libs,
    device: *mut c_void,
    display: *mut c_void,
    context: *mut c_void,
    modifiers_ext: bool,
    // closed after `drop` has destroyed the device that uses it
    node: File,
}

impl Gpu {
    fn open(libs: &'static Libs, node: File) -> Result<Self, String> {
        let mut gpu =
            Self { libs, device: null_mut(), display: null_mut(), context: null_mut(), modifiers_ext: false, node };
        let egl = &libs.egl;
        // SAFETY: each handle is checked before it is used, and `drop` frees
        // whatever had been made when something fails
        unsafe {
            gpu.device = (libs.gbm.gbm_create_device)(gpu.node.as_raw_fd());
            if gpu.device.is_null() {
                return Err("The graphics device could not be opened".into());
            }
            let display = (egl.eglGetPlatformDisplay)(EGL_PLATFORM_GBM_KHR, gpu.device, null());
            if display.is_null() || (egl.eglInitialize)(display, null_mut(), null_mut()) == 0 {
                return Err("OpenGL could not start on the graphics device".into());
            }
            gpu.display = display;
            let listed = (egl.eglQueryString)(display, EGL_EXTENSIONS);
            let listed = if listed.is_null() { "".into() } else { CStr::from_ptr(listed).to_string_lossy() };
            let has = |wanted: &str| listed.split_ascii_whitespace().any(|name| name == wanted);
            for needed in [
                "EGL_KHR_no_config_context",
                "EGL_KHR_surfaceless_context",
                "EGL_KHR_image_base",
                "EGL_EXT_image_dma_buf_import",
            ] {
                if !has(needed) {
                    return Err(format!("The graphics driver lacks {needed}"));
                }
            }
            gpu.modifiers_ext = has("EGL_EXT_image_dma_buf_import_modifiers");
            if (egl.eglBindAPI)(EGL_OPENGL_ES_API) == 0 {
                return Err("The graphics driver has no OpenGL ES".into());
            }
            for version in [3, 2] {
                let attributes = [EGL_CONTEXT_MAJOR_VERSION, version, EGL_NONE];
                gpu.context = (egl.eglCreateContext)(display, null_mut(), null_mut(), attributes.as_ptr());
                if !gpu.context.is_null() {
                    break;
                }
            }
            if gpu.context.is_null() || (egl.eglMakeCurrent)(display, null_mut(), null_mut(), gpu.context) == 0 {
                return Err("OpenGL ES could not start".into());
            }
        }
        Ok(gpu)
    }

    /// Forgets earlier OpenGL errors, so the next check is about what follows.
    fn clear_errors(&self) {
        for _ in 0..16 {
            // SAFETY: the context is current on this thread
            if unsafe { (self.libs.gl.glGetError)() } == 0 {
                break;
            }
        }
    }

    fn failed(&self) -> bool {
        // SAFETY: the context is current on this thread
        unsafe { (self.libs.gl.glGetError)() != 0 }
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        // SAFETY: only handles that were made, each destroyed once
        unsafe {
            if !self.display.is_null() {
                if !self.context.is_null() {
                    (self.libs.egl.eglMakeCurrent)(self.display, null_mut(), null_mut(), null_mut());
                    (self.libs.egl.eglDestroyContext)(self.display, self.context);
                }
                (self.libs.egl.eglTerminate)(self.display);
            }
            if !self.device.is_null() {
                (self.libs.gbm.gbm_device_destroy)(self.device);
            }
        }
    }
}

/// A buffer object on the card.
struct Bo {
    gpu: Rc<Gpu>,
    at: *mut c_void,
}

impl Drop for Bo {
    fn drop(&mut self) {
        // SAFETY: made by this device, destroyed once
        unsafe { (self.gpu.libs.gbm.gbm_bo_destroy)(self.at) }
    }
}

/// A buffer on the card and its description for the compositor. With no
/// `modifiers` the layout is left to the driver.
fn allocate(gpu: &Rc<Gpu>, size: (u32, u32), modifiers: &[u64]) -> Result<(Bo, Dmabuf), String> {
    let gbm = &gpu.libs.gbm;
    // SAFETY: a live device; the list is read only during the call
    let at = unsafe {
        if modifiers.is_empty() {
            (gbm.gbm_bo_create)(gpu.device, size.0, size.1, XR24, GBM_BO_USE_RENDERING)
        } else {
            let count = modifiers.len() as u32;
            (gbm.gbm_bo_create_with_modifiers)(gpu.device, size.0, size.1, XR24, modifiers.as_ptr(), count)
        }
    };
    if at.is_null() {
        return Err("The graphics card gave no video buffer".into());
    }
    let bo = Bo { gpu: gpu.clone(), at };
    // SAFETY: a live buffer object
    let count = unsafe { (gbm.gbm_bo_get_plane_count)(at) };
    if !(1..=EGL_PLANES.len() as c_int).contains(&count) {
        return Err("The video buffer has an unusable layout".into());
    }
    let mut planes = Vec::new();
    for i in 0..count {
        // SAFETY: a live buffer object and one of its planes
        let fd = unsafe { (gbm.gbm_bo_get_fd_for_plane)(at, i) };
        if fd < 0 {
            return Err("The video buffer could not be shared".into());
        }
        planes.push(Plane {
            // SAFETY: a new descriptor that is ours to close
            fd: unsafe { OwnedFd::from_raw_fd(fd) },
            plane_idx: i as u32,
            // SAFETY: as above
            offset: unsafe { (gbm.gbm_bo_get_offset)(at, i) },
            // SAFETY: as above
            stride: unsafe { (gbm.gbm_bo_get_stride_for_plane)(at, i) },
        });
    }
    // SAFETY: a live buffer object
    let modifier = if modifiers.is_empty() { MOD_INVALID } else { unsafe { (gbm.gbm_bo_get_modifier)(at) } };
    let shared = Dmabuf { width: size.0 as i32, height: size.1 as i32, planes, format: XR24, modifier };
    Ok((bo, shared))
}

/// What EGL needs to draw into a shared buffer.
fn image_attributes(buffer: &Dmabuf) -> Vec<i32> {
    let mut list = vec![EGL_WIDTH, buffer.width, EGL_HEIGHT, buffer.height, EGL_LINUX_DRM_FOURCC_EXT];
    list.push(buffer.format as i32);
    for (plane, [fd, offset, pitch, low, high]) in buffer.planes.iter().zip(EGL_PLANES) {
        list.extend([fd, plane.fd.as_raw_fd(), offset, plane.offset as i32, pitch, plane.stride as i32]);
        if buffer.modifier != MOD_INVALID {
            list.extend([low, buffer.modifier as u32 as i32, high, (buffer.modifier >> 32) as u32 as i32]);
        }
    }
    list.push(EGL_NONE);
    list
}

/// A buffer mpv draws into and the compositor shows.
struct Slot {
    gpu: Rc<Gpu>,
    image: *mut c_void,
    renderbuffer: u32,
    framebuffer: u32,
    shared: Arc<BufferSource>,
    /// Resolves when the app and the compositor have let go of the picture.
    busy: Option<SubsurfaceBufferRelease>,
    _bo: Bo,
}

impl Slot {
    fn new(gpu: &Rc<Gpu>, size: (u32, u32), modifier: u64) -> Result<Self, String> {
        let one = [modifier];
        let modifiers: &[u64] = if modifier == MOD_INVALID { &[] } else { &one };
        let (bo, shared) = allocate(gpu, size, modifiers)?;
        let attributes = image_attributes(&shared);
        // SAFETY: a live display, and a list that ends in EGL_NONE
        let image = unsafe {
            (gpu.libs.image.eglCreateImageKHR)(
                gpu.display,
                null_mut(),
                EGL_LINUX_DMA_BUF_EXT,
                null_mut(),
                attributes.as_ptr(),
            )
        };
        if image.is_null() {
            return Err("The graphics card cannot draw into its video buffer".into());
        }
        let mut slot = Self {
            gpu: gpu.clone(),
            image,
            renderbuffer: 0,
            framebuffer: 0,
            shared: Arc::new(BufferSource::Dma(shared)),
            busy: None,
            _bo: bo,
        };
        let gl = &gpu.libs.gl;
        gpu.clear_errors();
        // SAFETY: the context is current; the bindings are cleared afterwards
        // because mpv expects them so
        let complete = unsafe {
            (gl.glGenRenderbuffers)(1, &mut slot.renderbuffer);
            (gl.glBindRenderbuffer)(GL_RENDERBUFFER, slot.renderbuffer);
            (gl.glEGLImageTargetRenderbufferStorageOES)(GL_RENDERBUFFER, image);
            (gl.glGenFramebuffers)(1, &mut slot.framebuffer);
            (gl.glBindFramebuffer)(GL_FRAMEBUFFER, slot.framebuffer);
            (gl.glFramebufferRenderbuffer)(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, slot.renderbuffer);
            let status = (gl.glCheckFramebufferStatus)(GL_FRAMEBUFFER);
            (gl.glBindFramebuffer)(GL_FRAMEBUFFER, 0);
            (gl.glBindRenderbuffer)(GL_RENDERBUFFER, 0);
            status == GL_FRAMEBUFFER_COMPLETE
        };
        if !complete || gpu.failed() {
            return Err("The graphics card cannot draw into its video buffer".into());
        }
        Ok(slot)
    }

    /// Whether nothing shows this buffer any more. While something does,
    /// `waker` is called once it lets go.
    fn free(&mut self, waker: &Waker) -> bool {
        let Some(release) = &mut self.busy else { return true };
        let done = Pin::new(release).poll(&mut Context::from_waker(waker)).is_ready();
        if done {
            self.busy = None;
        }
        done
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let gl = &self.gpu.libs.gl;
        // SAFETY: the context is current; deleting name 0 does nothing
        unsafe {
            (gl.glDeleteFramebuffers)(1, &self.framebuffer);
            (gl.glDeleteRenderbuffers)(1, &self.renderbuffer);
            (self.gpu.libs.image.eglDestroyImageKHR)(self.gpu.display, self.image);
        }
    }
}

/// Where mpv draws a picture that is to be read back.
struct Back {
    gpu: Rc<Gpu>,
    size: (u32, u32),
    texture: u32,
    framebuffer: u32,
}

impl Back {
    fn new(gpu: &Rc<Gpu>, size: (u32, u32)) -> Option<Self> {
        let mut back = Self { gpu: gpu.clone(), size, texture: 0, framebuffer: 0 };
        let gl = &gpu.libs.gl;
        let (w, h) = (size.0 as i32, size.1 as i32);
        gpu.clear_errors();
        // SAFETY: the context is current; the bindings are cleared afterwards
        let complete = unsafe {
            (gl.glGenTextures)(1, &mut back.texture);
            (gl.glBindTexture)(GL_TEXTURE_2D, back.texture);
            (gl.glTexImage2D)(GL_TEXTURE_2D, 0, GL_RGBA as i32, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, null());
            (gl.glTexParameteri)(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
            (gl.glTexParameteri)(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
            (gl.glGenFramebuffers)(1, &mut back.framebuffer);
            (gl.glBindFramebuffer)(GL_FRAMEBUFFER, back.framebuffer);
            (gl.glFramebufferTexture2D)(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, back.texture, 0);
            let status = (gl.glCheckFramebufferStatus)(GL_FRAMEBUFFER);
            (gl.glBindFramebuffer)(GL_FRAMEBUFFER, 0);
            (gl.glBindTexture)(GL_TEXTURE_2D, 0);
            status == GL_FRAMEBUFFER_COMPLETE
        };
        (complete && !gpu.failed()).then_some(back)
    }

    /// The drawn picture as RGBA bytes, top row first.
    fn read(&self, pixels: &mut Vec<u32>) -> bool {
        let gl = &self.gpu.libs.gl;
        let (w, h) = self.size;
        pixels.resize(w as usize * h as usize, 0);
        self.gpu.clear_errors();
        // SAFETY: `pixels` holds w * h four byte pixels, which is what is read
        unsafe {
            (gl.glBindFramebuffer)(GL_FRAMEBUFFER, self.framebuffer);
            let to = pixels.as_mut_ptr().cast();
            (gl.glReadPixels)(0, 0, w as i32, h as i32, GL_RGBA, GL_UNSIGNED_BYTE, to);
            (gl.glBindFramebuffer)(GL_FRAMEBUFFER, 0);
        }
        !self.gpu.failed()
    }
}

impl Drop for Back {
    fn drop(&mut self) {
        let gl = &self.gpu.libs.gl;
        // SAFETY: the context is current; deleting name 0 does nothing
        unsafe {
            (gl.glDeleteFramebuffers)(1, &self.framebuffer);
            (gl.glDeleteTextures)(1, &self.texture);
        }
    }
}

/// A second connection to the compositor, used to find out before playing
/// whether it takes this card's buffers. Handing the window toolkit a buffer
/// the compositor refuses would end the whole player.
struct Compositor {
    queue: EventQueue<Probe>,
    dmabuf: ZwpLinuxDmabufV1,
    state: Probe,
}

#[derive(Default)]
struct Probe {
    /// Layouts the compositor lists for XR24.
    listed: Vec<u64>,
    answer: Option<bool>,
}

impl Compositor {
    fn connect() -> Result<Self, String> {
        let fail = |e: String| format!("The compositor could not be asked about video buffers ({e})");
        let connection = Connection::connect_to_env().map_err(|e| fail(e.to_string()))?;
        let (globals, mut queue) = registry_queue_init::<Probe>(&connection).map_err(|e| fail(e.to_string()))?;
        let has = |name: &str| globals.contents().with_list(|list| list.iter().any(|g| g.interface == name));
        if !has("wl_subcompositor") || !has("wp_viewporter") {
            return Err("The compositor cannot place a video surface".into());
        }
        let dmabuf = globals.bind(&queue.handle(), 3..=3, ()).map_err(|e| fail(e.to_string()))?;
        let mut state = Probe::default();
        queue.roundtrip(&mut state).map_err(|e| fail(e.to_string()))?;
        Ok(Self { queue, dmabuf, state })
    }

    fn accepts(&mut self, buffer: &Dmabuf) -> bool {
        let params = self.dmabuf.create_params(&self.queue.handle(), ());
        for p in &buffer.planes {
            let (high, low) = ((buffer.modifier >> 32) as u32, buffer.modifier as u32);
            params.add(p.fd.as_fd(), p.plane_idx, p.offset, p.stride, high, low);
        }
        self.state.answer = None;
        let flags = zwp_linux_buffer_params_v1::Flags::empty();
        params.create(buffer.width, buffer.height, buffer.format, flags);
        let deadline = Instant::now() + PROBE_WAIT;
        while self.state.answer.is_none() && Instant::now() < deadline {
            if self.queue.roundtrip(&mut self.state).is_err() {
                break;
            }
        }
        params.destroy();
        self.state.answer == Some(true)
    }

    /// The layout that both `gpu` and the compositor take, found by trying:
    /// first one the compositor lists, then the driver's own.
    fn choose(&mut self, gpu: &Rc<Gpu>) -> Result<u64, String> {
        if self.state.listed.is_empty() {
            return Err("The compositor takes no video buffers of this kind".into());
        }
        let named: Vec<u64> = self.state.listed.iter().copied().filter(|m| *m != MOD_INVALID).collect();
        let named: &[u64] = if gpu.modifiers_ext { &named } else { &[] };
        let driver: &[u64] = &[];
        let tries = if named.is_empty() { vec![driver] } else { vec![named, driver] };
        for modifiers in tries {
            let Ok((_bo, buffer)) = allocate(gpu, PROBE_SIZE, modifiers) else { continue };
            if self.accepts(&buffer) && Slot::new(gpu, PROBE_SIZE, buffer.modifier).is_ok() {
                return Ok(buffer.modifier);
            }
        }
        Err("The compositor does not take the graphics card's video buffers".into())
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Probe {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as wayland_client::Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwpLinuxDmabufV1, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &ZwpLinuxDmabufV1,
        event: zwp_linux_dmabuf_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwp_linux_dmabuf_v1::Event::Modifier { format: XR24, modifier_hi, modifier_lo } = event {
            state.listed.push((u64::from(modifier_hi) << 32) | u64::from(modifier_lo));
        }
    }
}

impl Dispatch<ZwpLinuxBufferParamsV1, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &ZwpLinuxBufferParamsV1,
        event: zwp_linux_buffer_params_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwp_linux_buffer_params_v1::Event::Created { buffer } => {
                buffer.destroy();
                state.answer = Some(true);
            }
            zwp_linux_buffer_params_v1::Event::Failed => state.answer = Some(false),
            _ => {}
        }
    }

    wayland_client::event_created_child!(Probe, ZwpLinuxBufferParamsV1, [
        zwp_linux_buffer_params_v1::EVT_CREATED_OPCODE => (WlBuffer, ()),
    ]);
}

impl Dispatch<WlBuffer, ()> for Probe {
    fn event(
        _: &mut Self,
        _: &WlBuffer,
        _: <WlBuffer as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

/// Calls back when a buffer comes free.
struct Nudge(Box<dyn Fn() + Send + Sync>);

impl Wake for Nudge {
    fn wake(self: Arc<Self>) {
        (self.0)()
    }
}

/// The renderer on the card, for one video engine.
pub struct Direct {
    // before `gpu`: they are deleted while its context is alive
    slots: Vec<Slot>,
    size: (u32, u32),
    back: Option<Back>,
    /// Set when no more surface buffers can be made; pictures are then read
    /// back, in full screen too.
    surfaces_failed: bool,
    modifier: u64,
    waker: Waker,
    /// Tells mpv which device to decode on.
    device: Box<ffi::mpv_opengl_drm_params_v2>,
    gpu: Rc<Gpu>,
}

impl Direct {
    /// Starts OpenGL on a graphics device whose buffers the compositor takes.
    /// `nudge` is called when a buffer that was in use comes free.
    pub fn open(nudge: impl Fn() + Send + Sync + 'static) -> Result<Self, String> {
        let libs = libs()?;
        let mut compositor = Compositor::connect()?;
        let mut why = String::from("No graphics device was found");
        for number in 128..136 {
            let path = format!("/dev/dri/renderD{number}");
            let Ok(node) = OpenOptions::new().read(true).write(true).open(path) else { continue };
            let tried = Gpu::open(libs, node).and_then(|gpu| {
                let gpu = Rc::new(gpu);
                let modifier = compositor.choose(&gpu)?;
                Ok((gpu, modifier))
            });
            match tried {
                Ok((gpu, modifier)) => return Ok(Self::on(gpu, modifier, Waker::from(Arc::new(Nudge(Box::new(nudge)))))),
                Err(e) => why = e,
            }
        }
        Err(why)
    }

    fn on(gpu: Rc<Gpu>, modifier: u64, waker: Waker) -> Self {
        let device = Box::new(ffi::mpv_opengl_drm_params_v2 {
            fd: -1,
            crtc_id: -1,
            connector_id: -1,
            atomic_request_ptr: null_mut(),
            render_fd: gpu.node.as_raw_fd(),
        });
        Self { slots: Vec::new(), size: (0, 0), back: None, surfaces_failed: false, modifier, waker, device, gpu }
    }

    /// mpv's renderer on this context. It must be freed before `self` is
    /// dropped, on this thread.
    pub fn render_context(&mut self, handle: *mut ffi::mpv_handle) -> Result<*mut ffi::mpv_render_context, c_int> {
        let mut init = ffi::mpv_opengl_init_params {
            get_proc_address: Some(proc_address),
            get_proc_address_ctx: null_mut(),
        };
        let device: *mut ffi::mpv_opengl_drm_params_v2 = &mut *self.device;
        let mut params = [
            param(
                ffi::mpv_render_param_type_MPV_RENDER_PARAM_API_TYPE,
                ffi::MPV_RENDER_API_TYPE_OPENGL.as_ptr() as *mut c_void,
            ),
            param(ffi::mpv_render_param_type_MPV_RENDER_PARAM_OPENGL_INIT_PARAMS, (&raw mut init).cast()),
            param(ffi::mpv_render_param_type_MPV_RENDER_PARAM_DRM_DISPLAY_V2, device.cast()),
            param(ffi::mpv_render_param_type_MPV_RENDER_PARAM_INVALID, null_mut()),
        ];
        let mut context = null_mut();
        // SAFETY: a live mpv handle, the context current, and parameters that
        // outlive the call
        let code = unsafe { ffi::mpv_render_context_create(&mut context, handle, params.as_mut_ptr()) };
        if code < 0 { Err(code) } else { Ok(context) }
    }

    /// Whether pictures can still go to the screen as they are.
    pub fn surfaces(&self) -> bool {
        !self.surfaces_failed
    }

    /// A free buffer of `size`, made if there is room for another.
    fn free_slot(&mut self, size: (u32, u32)) -> Option<usize> {
        if self.surfaces_failed {
            return None;
        }
        if self.size != size {
            self.slots.clear();
            self.size = size;
        }
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if slot.free(&self.waker) {
                return Some(i);
            }
        }
        if self.slots.len() >= SLOTS {
            return None;
        }
        match Slot::new(&self.gpu, size, self.modifier) {
            Ok(slot) => {
                self.slots.push(slot);
                Some(self.slots.len() - 1)
            }
            Err(why) => {
                tracing::warn!("video: {why}; pictures are copied instead");
                self.surfaces_failed = true;
                self.slots.clear();
                None
            }
        }
    }

    /// Whether a buffer of `size` can be drawn into now.
    pub fn ready(&mut self, size: (u32, u32)) -> bool {
        self.free_slot(size).is_some()
    }

    /// A picture in a buffer the compositor can show. None when the drawing
    /// failed; ask `ready` first.
    pub fn screen(&mut self, rc: *mut ffi::mpv_render_context, size: (u32, u32)) -> Option<SubsurfaceBuffer> {
        let i = self.free_slot(size)?;
        let slot = &mut self.slots[i];
        if !paint(rc, slot.framebuffer, size) {
            return None;
        }
        // the compositor must not see a half drawn picture
        // SAFETY: the context is current
        unsafe { (self.gpu.libs.gl.glFinish)() };
        let (picture, release) = SubsurfaceBuffer::new(slot.shared.clone());
        slot.busy = Some(release);
        slot.free(&self.waker); // registers the waker
        Some(picture)
    }

    /// Draws a picture and reads it back into `pixels`, as RGBA bytes.
    pub fn copy(&mut self, rc: *mut ffi::mpv_render_context, size: (u32, u32), pixels: &mut Vec<u32>) -> bool {
        if self.back.as_ref().is_none_or(|b| b.size != size) {
            self.back = Back::new(&self.gpu, size);
        }
        let Some(back) = &self.back else { return false };
        paint(rc, back.framebuffer, size) && back.read(pixels)
    }

    /// Lets the surface buffers go while the video is in a window.
    pub fn rest(&mut self) {
        self.slots.clear();
    }
}

fn param(type_: ffi::mpv_render_param_type, data: *mut c_void) -> ffi::mpv_render_param {
    ffi::mpv_render_param { type_, data }
}

/// mpv draws one picture into `framebuffer`, its top row first in memory.
fn paint(rc: *mut ffi::mpv_render_context, framebuffer: u32, size: (u32, u32)) -> bool {
    let mut target = ffi::mpv_opengl_fbo {
        fbo: framebuffer as c_int,
        w: size.0 as c_int,
        h: size.1 as c_int,
        internal_format: 0,
    };
    let mut flip: c_int = 0;
    let mut params = [
        param(ffi::mpv_render_param_type_MPV_RENDER_PARAM_OPENGL_FBO, (&raw mut target).cast()),
        param(ffi::mpv_render_param_type_MPV_RENDER_PARAM_FLIP_Y, (&raw mut flip).cast()),
        param(ffi::mpv_render_param_type_MPV_RENDER_PARAM_INVALID, null_mut()),
    ];
    // SAFETY: `rc` is live, its context current, and the parameters outlive
    // the call
    unsafe { ffi::mpv_render_context_render(rc, params.as_mut_ptr()) >= 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buffer(modifier: u64) -> Dmabuf {
        let plane = Plane {
            fd: File::open("/dev/null").unwrap().into(),
            plane_idx: 0,
            offset: 8,
            stride: 1024,
        };
        Dmabuf { width: 256, height: 128, planes: vec![plane], format: XR24, modifier }
    }

    fn value_of(list: &[i32], name: i32) -> Option<i32> {
        list.chunks_exact(2).find(|pair| pair[0] == name).map(|pair| pair[1])
    }

    #[test]
    fn a_buffer_is_described_to_egl() {
        let named = buffer(0x0100_0000_0000_0002);
        let list = image_attributes(&named);
        assert_eq!(list.last(), Some(&EGL_NONE));
        assert_eq!(value_of(&list, EGL_WIDTH), Some(256));
        assert_eq!(value_of(&list, EGL_HEIGHT), Some(128));
        assert_eq!(value_of(&list, EGL_LINUX_DRM_FOURCC_EXT), Some(XR24 as i32));
        assert_eq!(value_of(&list, EGL_PLANES[0][0]), Some(named.planes[0].fd.as_raw_fd()));
        assert_eq!(value_of(&list, EGL_PLANES[0][1]), Some(8));
        assert_eq!(value_of(&list, EGL_PLANES[0][2]), Some(1024));
        assert_eq!(value_of(&list, EGL_PLANES[0][3]), Some(2));
        assert_eq!(value_of(&list, EGL_PLANES[0][4]), Some(0x0100_0000));
    }

    #[test]
    fn a_driver_layout_names_no_modifier() {
        let list = image_attributes(&buffer(MOD_INVALID));
        assert_eq!(value_of(&list, EGL_PLANES[0][3]), None);
        assert_eq!(value_of(&list, EGL_PLANES[0][4]), None);
    }

    table!(Clearing {
        glClearColor: fn(f32, f32, f32, f32);
        glClear: fn(u32);
    });

    table!(Mapping {
        gbm_bo_map: fn(*mut c_void, u32, u32, u32, u32, u32, *mut u32, *mut *mut c_void) -> *mut c_void;
        gbm_bo_unmap: fn(*mut c_void, *mut c_void);
    });

    const GL_COLOR_BUFFER_BIT: u32 = 0x4000;
    const GBM_BO_TRANSFER_READ: u32 = 1;

    fn card() -> Rc<Gpu> {
        let node = OpenOptions::new().read(true).write(true).open("/dev/dri/renderD128").unwrap();
        Rc::new(Gpu::open(libs().unwrap(), node).unwrap())
    }

    fn clear(gpu: &Gpu, framebuffer: u32) {
        let clearing = Clearing::load(&|name| gpu.libs.gl_symbol(name)).unwrap();
        // SAFETY: the context is current
        unsafe {
            (gpu.libs.gl.glBindFramebuffer)(GL_FRAMEBUFFER, framebuffer);
            (clearing.glClearColor)(1.0, 0.0, 0.0, 1.0);
            (clearing.glClear)(GL_COLOR_BUFFER_BIT);
            (gpu.libs.gl.glFinish)();
            (gpu.libs.gl.glBindFramebuffer)(GL_FRAMEBUFFER, 0);
        }
    }

    /// Draws red into a shared buffer and reads it through the buffer itself.
    /// 0 is the linear layout.
    #[test]
    #[ignore = "needs a graphics card"]
    fn the_card_draws_into_a_shared_buffer() {
        let gpu = card();
        // SAFETY: the system's buffer library
        let library = unsafe { Library::new("libgbm.so.1") }.unwrap();
        let mapping = Mapping::load(&|name| symbol(&library, name)).unwrap();
        for modifier in [MOD_INVALID, 0] {
            let slot = Slot::new(&gpu, (64, 64), modifier).unwrap();
            clear(&gpu, slot.framebuffer);
            let (mut stride, mut handle) = (0, null_mut());
            // SAFETY: a live buffer object, unmapped before it is dropped
            unsafe {
                let at = (mapping.gbm_bo_map)(slot._bo.at, 0, 0, 64, 64, GBM_BO_TRANSFER_READ, &mut stride, &mut handle);
                assert!(!at.is_null());
                assert_eq!(*at.cast::<u32>() & 0x00ff_ffff, 0x00ff_0000);
                (mapping.gbm_bo_unmap)(slot._bo.at, handle);
            }
        }
    }

    #[test]
    #[ignore = "needs a graphics card"]
    fn a_picture_is_read_back_as_rgba() {
        let gpu = card();
        let back = Back::new(&gpu, (32, 16)).unwrap();
        clear(&gpu, back.framebuffer);
        let mut pixels = Vec::new();
        assert!(back.read(&mut pixels));
        assert_eq!(pixels.len(), 32 * 16);
        assert_eq!(pixels[0].to_ne_bytes(), [255, 0, 0, 255]);
    }

    #[test]
    #[ignore = "needs a running compositor"]
    fn the_compositor_takes_the_cards_buffers() {
        let mut direct = Direct::open(|| {}).unwrap();
        assert!(direct.ready((640, 360)));
    }
}

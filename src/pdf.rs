use super::*;
use libloading::Library;
use std::{ffi::c_void, ptr, sync::Mutex};

type Handle = *mut c_void;
type Close = unsafe extern "system" fn(Handle);
struct Resource(Handle, Close);
impl Drop for Resource {
    fn drop(&mut self) {
        unsafe { (self.1)(self.0) }
    }
}
struct Session(unsafe extern "system" fn());
impl Drop for Session {
    fn drop(&mut self) {
        unsafe { (self.0)() }
    }
}
static SERIAL: Mutex<()> = Mutex::new(());

pub(super) fn render(data: Vec<u8>, size: u32) -> io::Result<Preview> {
    let _guard = SERIAL
        .lock()
        .map_err(|_| invalid("PDF engine unavailable"))?;
    use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
    use windows::{
        Win32::{Foundation::HMODULE, System::LibraryLoader::*},
        core::PCWSTR,
    };
    // When hosted by COM, current_exe() points to the Windows surrogate.
    let mut module = HMODULE::default();
    let mut buffer = vec![0u16; 32768];
    let n = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(render as *const () as *const u16),
            &mut module,
        )
        .map_err(io::Error::other)?;
        GetModuleFileNameW(module, &mut buffer) as usize
    };
    if n == 0 || n >= buffer.len() {
        return Err(invalid("could not locate ThumbForge module"));
    }
    let mut dll = PathBuf::from(OsString::from_wide(&buffer[..n])).with_file_name("pdfium.dll");
    if !dll.exists()
        && std::env::var_os("THUMBFORGE_DEV").is_some()
        && std::env::var_os("CARGO_MANIFEST_DIR").is_some()
    {
        dll = std::env::current_dir()?.join(".tools/pdfium/pypdfium2_raw/pdfium.dll");
    }
    // Load by absolute path only. Look up all symbols
    // before initialization. Resource guards release handles before the library.
    unsafe {
        let lib = Library::new(dll).map_err(io::Error::other)?;
        macro_rules! api {
            ($name:literal,$ty:ty) => {
                *lib.get::<$ty>($name).map_err(io::Error::other)?
            };
        }
        let init = api!(b"FPDF_InitLibrary", unsafe extern "system" fn());
        let destroy = api!(b"FPDF_DestroyLibrary", unsafe extern "system" fn());
        let load = api!(
            b"FPDF_LoadMemDocument64",
            unsafe extern "system" fn(*const u8, usize, *const u8) -> Handle
        );
        let close = api!(b"FPDF_CloseDocument", Close);
        let load_page = api!(
            b"FPDF_LoadPage",
            unsafe extern "system" fn(Handle, i32) -> Handle
        );
        let close_page = api!(b"FPDF_ClosePage", Close);
        let width = api!(
            b"FPDF_GetPageWidthF",
            unsafe extern "system" fn(Handle) -> f32
        );
        let height = api!(
            b"FPDF_GetPageHeightF",
            unsafe extern "system" fn(Handle) -> f32
        );
        let create = api!(
            b"FPDFBitmap_CreateEx",
            unsafe extern "system" fn(i32, i32, i32, *mut u8, i32) -> Handle
        );
        let free = api!(b"FPDFBitmap_Destroy", Close);
        let draw = api!(
            b"FPDF_RenderPageBitmap",
            unsafe extern "system" fn(Handle, Handle, i32, i32, i32, i32, i32, i32)
        );
        init();
        let _session = Session(destroy);
        let doc = load(data.as_ptr(), data.len(), ptr::null());
        if doc.is_null() {
            return Err(invalid("invalid or encrypted PDF artwork"));
        }
        let _doc = Resource(doc, close);
        let page = load_page(doc, 0);
        if page.is_null() {
            return Err(invalid("missing PDF page"));
        }
        let _page = Resource(page, close_page);
        let (w, h) = (width(page), height(page));
        if !w.is_finite() || !h.is_finite() || w <= 0. || h <= 0. {
            return Err(invalid("bad PDF dimensions"));
        }
        let dim = |n: f32| {
            ((n / w.max(h)) * size.clamp(1, 1024) as f32)
                .round()
                .max(1.) as u32
        };
        let (w, h) = (dim(w), dim(h));
        let mut pixels = image::RgbaImage::from_pixel(w, h, image::Rgba([255; 4]));
        let bitmap = create(w as i32, h as i32, 4, pixels.as_mut_ptr(), (4 * w) as i32);
        if bitmap.is_null() {
            return Err(invalid("PDF bitmap allocation failed"));
        }
        let buffer = Resource(bitmap, free);
        draw(bitmap, page, 0, 0, w as i32, h as i32, 0, 0);
        drop(buffer);
        for p in pixels.pixels_mut() {
            p.0.swap(0, 2);
        }
        Ok(Preview {
            image: pixels.into(),
            source: "AI PDF page 1 (PDFium)",
        })
    }
}

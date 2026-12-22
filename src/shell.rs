use std::{
    cell::OnceCell,
    ffi::c_void,
    io::{self, Read, Seek, SeekFrom},
    ptr,
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::Com::*,
        UI::Shell::{PropertiesSystem::*, *},
    },
    core::*,
};

const CLSID: GUID = GUID::from_u128(0x594ad93a_9cde_4b4f_82b2_01d7a2b55812);

#[test]
fn stream_to_bitmap() -> Result<()> {
    unsafe {
        let mut raw = ptr::null_mut();
        DllGetClassObject(&CLSID, &IClassFactory::IID, &mut raw).ok()?;
        let factory = IClassFactory::from_raw(raw);
        let init: IInitializeWithStream = factory.CreateInstance(None)?;
        let stream =
            SHCreateMemStream(Some(b"%!PS\n%%BeginPreview: 2 1 1 1\n%80\n%%EndPreview\n")).unwrap();
        init.Initialize(&stream, 0)?;
        assert!(init.Initialize(&stream, 0).is_err());
        let provider: IThumbnailProvider = init.cast()?;
        let mut bmp = HBITMAP::default();
        let mut alpha = WTSAT_UNKNOWN;
        provider.GetThumbnail(64, &mut bmp, &mut alpha)?;
        assert_eq!(alpha, WTSAT_ARGB);
        assert!(!bmp.is_invalid());
        let mut info = BITMAP::default();
        assert_ne!(
            GetObjectW(
                HGDIOBJ(bmp.0),
                size_of::<BITMAP>() as i32,
                Some((&mut info as *mut BITMAP).cast())
            ),
            0
        );
        assert_eq!((info.bmWidth, info.bmHeight), (64, 32));
        assert!(DeleteObject(HGDIOBJ(bmp.0)).as_bool());
    }
    Ok(())
}

struct Input(IStream);
impl Read for Input {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let mut n = 0;
        unsafe {
            self.0
                .Read(
                    b.as_mut_ptr().cast(),
                    b.len().min(u32::MAX as usize) as u32,
                    Some(&mut n),
                )
                .ok()
                .map_err(io::Error::other)?;
        }
        Ok(n as usize)
    }
}
impl Seek for Input {
    fn seek(&mut self, p: SeekFrom) -> io::Result<u64> {
        let (off, mode) = match p {
            SeekFrom::Start(n) => (i64::try_from(n).map_err(io::Error::other)?, STREAM_SEEK_SET),
            SeekFrom::Current(n) => (n, STREAM_SEEK_CUR),
            SeekFrom::End(n) => (n, STREAM_SEEK_END),
        };
        let mut pos = 0;
        unsafe {
            self.0
                .Seek(off, mode, Some(&mut pos))
                .map_err(io::Error::other)?;
        }
        Ok(pos)
    }
}

#[implement(IInitializeWithStream, IThumbnailProvider)]
struct Provider(OnceCell<IStream>);
impl IInitializeWithStream_Impl for Provider_Impl {
    fn Initialize(&self, s: Option<&IStream>, _: u32) -> Result<()> {
        self.0
            .set(s.ok_or(E_POINTER)?.clone())
            .map_err(|_| ERROR_ALREADY_INITIALIZED.to_hresult().into())
    }
}
impl IThumbnailProvider_Impl for Provider_Impl {
    fn GetThumbnail(&self, cx: u32, out: *mut HBITMAP, alpha: *mut WTS_ALPHATYPE) -> Result<()> {
        if out.is_null() || alpha.is_null() || cx == 0 {
            return Err(E_INVALIDARG.into());
        }
        unsafe {
            *out = HBITMAP::default();
            *alpha = WTSAT_UNKNOWN;
        }
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let s = self.0.get().ok_or(E_UNEXPECTED)?.clone();
            let size = cx.min(1024);
            let p = crate::extract_at(&mut io::BufReader::new(Input(s)), size)
                .map_err(|_| Error::from(E_FAIL))?;
            let mut pixels = if p.image.width().max(p.image.height()) != size {
                p.image
                    .resize(size, size, image::imageops::FilterType::CatmullRom)
            } else {
                p.image
            }
            .into_rgba8();
            for pixel in pixels.pixels_mut() {
                pixel.0.swap(0, 2);
                let a = pixel[3] as u16;
                for v in &mut pixel.0[..3] {
                    *v = ((*v as u16 * a + 127) / 255) as u8;
                }
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: pixels.width() as i32,
                    biHeight: -(pixels.height() as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = ptr::null_mut();
            unsafe {
                let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
                ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast(), pixels.len());
                *out = bitmap;
                *alpha = WTSAT_ARGB;
            }
            Ok(())
        }))
        .unwrap_or_else(|_| Err(E_FAIL.into()))
    }
}

#[implement(IClassFactory)]
struct Factory;
impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Option<&IUnknown>,
        iid: *const GUID,
        out: *mut *mut c_void,
    ) -> Result<()> {
        if out.is_null() || iid.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe {
            *out = ptr::null_mut();
        }
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let p: IThumbnailProvider = Provider(OnceCell::new()).into();
        unsafe { p.query(iid, out).ok() }
    }
    fn LockServer(&self, _: BOOL) -> Result<()> {
        Ok(())
    }
}

#[unsafe(no_mangle)]
unsafe extern "system" fn DllGetClassObject(
    id: *const GUID,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    if id.is_null() || iid.is_null() || out.is_null() {
        return E_POINTER;
    }
    unsafe {
        *out = ptr::null_mut();
        if *id != CLSID {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        let f: IClassFactory = Factory.into();
        f.query(iid, out)
    }
}

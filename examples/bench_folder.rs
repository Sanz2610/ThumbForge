//! Benchmark generated local files. The Shell pass deliberately avoids
//! populating the user's Windows cache with thousands of synthetic entries.
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ImageFormat, RgbImage};
use std::{
    fs,
    io::{BufReader, Cursor},
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    time::Instant,
};
use windows::{
    Win32::{
        System::{Com::*, ProcessStatus::*, Threading::GetCurrentProcess},
        UI::Shell::*,
    },
    core::PCWSTR,
};

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn photoshop(psb: bool) -> Vec<u8> {
    let mut b = b"8BPS".to_vec();
    b.extend([0, if psb { 2 } else { 1 }]);
    b.resize(12, 0);
    b.extend([0, 3, 0, 0, 0, 128, 0, 0, 1, 0, 0, 8, 0, 3]);
    b.resize(if psb { 42 } else { 38 }, 0);
    b.extend([0, 1]);
    for _ in 0..384 {
        if psb {
            b.extend([0, 0]);
        }
        b.extend([0, 4]);
    }
    for y in 0..384 {
        b.extend([129, y as u8, 129, 255 - y as u8]);
    }
    b
}

fn samples() -> [(&'static str, Vec<u8>); 4] {
    let mut jpeg = Cursor::new(Vec::new());
    RgbImage::from_fn(256, 128, |x, y| image::Rgb([x as u8, y as u8, 120]))
        .write_to(&mut jpeg, ImageFormat::Jpeg)
        .unwrap();
    let ai = format!(
        "%PDF-1.6\n<xmpGImg:image>{}</xmpGImg:image>",
        STANDARD.encode(jpeg.get_ref())
    );
    let eps = format!(
        "%!PS-Adobe-3.0 EPSF-3.0\n%%BeginPreview: 256 128 1 128\n{}%%EndPreview\n",
        format!("%{}\n", "aa55".repeat(16)).repeat(128)
    );
    [
        ("psd", photoshop(false)),
        ("psb", photoshop(true)),
        ("ai", ai.into_bytes()),
        ("eps", eps.into_bytes()),
    ]
}

fn shell(cache: &IThumbnailCache, path: &Path) -> windows::core::Result<()> {
    let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None)?;
        let mut bmp = None;
        cache.GetThumbnail(
            &item,
            256,
            WTS_EXTRACTDONOTCACHE,
            Some(&mut bmp),
            None,
            None,
        )?;
        let size = bmp.unwrap().GetSize()?;
        assert_eq!((size.cx, size.cy), (256, 128));
    }
    Ok(())
}

fn peak_kib() -> usize {
    let mut m = PROCESS_MEMORY_COUNTERS::default();
    unsafe {
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut m,
            size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        )
        .unwrap();
    }
    m.PeakWorkingSetSize / 1024
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let with_shell = std::env::args().any(|v| v == "--shell");
    let cache: Option<IThumbnailCache> = if with_shell {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            Some(CoCreateInstance(
                &LocalThumbnailCache,
                None,
                CLSCTX_INPROC_SERVER,
            )?)
        }
    } else {
        None
    };
    let inputs = samples();
    let dir = std::env::temp_dir().join(format!("ThumbForge-bench-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let folder = Temp(dir);
    let mut written = 0;
    for count in [1000, 10000] {
        for i in written..count {
            let (ext, b) = &inputs[i % 4];
            fs::write(folder.0.join(format!("{i:05}.{ext}")), b)?;
        }
        written = count;
        for backend in ["engine", "shell"] {
            if backend == "shell" && cache.is_none() {
                continue;
            }
            let total = Instant::now();
            let mut times = Vec::with_capacity(count);
            for entry in fs::read_dir(&folder.0)? {
                let path = entry?.path();
                let start = Instant::now();
                if backend == "shell" {
                    shell(cache.as_ref().unwrap(), &path)?;
                } else {
                    let mut f = BufReader::new(fs::File::open(path)?);
                    let result = thumbforge::extract_at(&mut f, 256)?;
                    assert_eq!((result.image.width(), result.image.height()), (256, 128));
                }
                times.push(start.elapsed().as_micros());
            }
            let elapsed = total.elapsed();
            assert_eq!(times.len(), count);
            times.sort_unstable();
            println!(
                "{backend}: {count} files; {:.2?}; median {} us; p95 {} us; client peak {} KiB",
                elapsed,
                times[count / 2],
                times[count * 95 / 100],
                peak_kib()
            );
        }
    }
    drop(cache);
    if with_shell {
        unsafe { CoUninitialize() };
    }
    Ok(())
}

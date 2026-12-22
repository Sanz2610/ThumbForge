use std::{
    fs::{self, File},
    io::{self, BufReader, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::Instant,
};

struct Meter(File, u64);
fn peak_kib() -> usize {
    use windows::Win32::System::{ProcessStatus::*, Threading::GetCurrentProcess};
    let mut m = PROCESS_MEMORY_COUNTERS::default();
    unsafe {
        let _ = GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut m,
            size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        );
    }
    m.PeakWorkingSetSize / 1024
}
impl Read for Meter {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let n = self.0.read(b)?;
        self.1 += n as u64;
        Ok(n)
    }
}
impl Seek for Meter {
    fn seek(&mut self, p: SeekFrom) -> io::Result<u64> {
        self.0.seek(p)
    }
}

fn run(path: &Path, out: &Path) -> io::Result<()> {
    let start = Instant::now();
    let mut reader = BufReader::new(Meter(File::open(path)?, 0));
    let size = thumbforge::DEFAULT_SIZE;
    let p = thumbforge::extract_at(&mut reader, size)?;
    let img = if p.image.width().max(p.image.height()) > size {
        p.image.thumbnail(size, size)
    } else {
        p.image
    };
    let extract = start.elapsed();
    let mut png = io::Cursor::new(Vec::new());
    img.write_to(&mut png, image::ImageFormat::Png)
        .map_err(io::Error::other)?;
    fs::create_dir_all(out)?;
    let mut name = path
        .file_name()
        .ok_or(io::ErrorKind::InvalidInput)?
        .to_owned();
    name.push(".png");
    let dest = out.join(name);
    let mut f = File::create_new(&dest)?;
    if let Err(e) = f.write_all(png.get_ref()) {
        drop(f);
        let _ = fs::remove_file(&dest);
        return Err(e);
    }
    println!(
        "{} | {}x{} | {} bytes read | {:.2?} extract | {:.2?} total | {} KiB process peak | {}",
        p.source,
        img.width(),
        img.height(),
        reader.get_ref().1,
        extract,
        start.elapsed(),
        peak_kib(),
        dest.display()
    );
    Ok(())
}

fn main() -> std::process::ExitCode {
    let mut args = std::env::args_os().skip(1).peekable();
    let mut out = PathBuf::from("previews");
    if args.peek().is_some_and(|a| a == "--out") {
        args.next();
        let Some(dir) = args.next() else {
            eprintln!("Missing output directory");
            return 2.into();
        };
        out = dir.into();
    }
    if args.peek().is_none() {
        eprintln!("thumbforge [--out folder] file.psd file.psb file.ai file.eps ...");
        return 2.into();
    }
    let mut failed = false;
    for arg in args {
        let path = Path::new(&arg);
        if let Err(e) = run(path, &out) {
            failed = true;
            eprintln!("{}: {e}", path.display());
        }
    }
    std::process::ExitCode::from(failed as u8)
}

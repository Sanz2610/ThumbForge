use std::{
    collections::BTreeSet,
    ffi::{OsStr, OsString, c_void},
    fs::{self, Metadata},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::MetadataExt,
    },
    path::{Component, Path, PathBuf, Prefix},
    process::ExitCode,
    ptr,
};

use windows::{
    Win32::{
        Foundation::RPC_E_CHANGED_MODE,
        System::Com::{
            CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED,
            COINIT_DISABLE_OLE1DDE, CoCreateInstance, CoInitializeEx, CoUninitialize, IBindCtx,
        },
        UI::Shell::{
            ISharedBitmap, IThumbnailCache, LocalThumbnailCache, SHCreateItemFromParsingName,
            WTS_ALPHATYPE, WTS_CACHED, WTS_CACHEFLAGS, WTS_DEFAULT, WTS_E_DATAFILEUNAVAILABLE,
            WTS_E_EXTRACTIONBLOCKED, WTS_E_EXTRACTIONPENDING, WTS_E_EXTRACTIONTIMEDOUT,
            WTS_E_FAILEDEXTRACTION, WTS_E_FASTEXTRACTIONNOTSUPPORTED,
            WTS_E_NOSTORAGEPROVIDERTHUMBNAILHANDLER, WTS_E_SURROGATEUNAVAILABLE, WTS_EXTRACT,
            WTS_FLAGS, WTS_FORCEEXTRACTION, WTS_INCACHEONLY, WTS_LOWQUALITY, WTS_THUMBNAILID,
            WTSAT_ARGB, WTSAT_RGB, WTSAT_UNKNOWN,
        },
    },
    core::{Error, HRESULT, IUnknown, PCWSTR},
};

const SUPPORTED_EXTENSIONS: [&str; 4] = ["psd", "psb", "ai", "eps"];
const THUMBNAIL_HANDLER_GUID: &str = "{e357fccd-a995-4576-b01f-234630154e96}";
const MIN_SIZE: u32 = 1;
const MAX_SIZE: u32 = 1024;

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
const FILE_ATTRIBUTE_OFFLINE: u32 = 0x0000_1000;
const FILE_ATTRIBUTE_RECALL_ON_OPEN: u32 = 0x0004_0000;
const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;

const RRF_RT_REG_SZ: u32 = 0x0000_0002;
const RRF_RT_REG_EXPAND_SZ: u32 = 0x0000_0004;
const ERROR_SUCCESS: i32 = 0;
const ERROR_MORE_DATA: i32 = 234;

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegGetValueW(
        hkey: *mut c_void,
        lpsubkey: *const u16,
        lpvalue: *const u16,
        dwflags: u32,
        pdwtype: *mut u32,
        pvdata: *mut c_void,
        pcbdata: *mut u32,
    ) -> i32;
}

const USAGE: &str = "\
ThumbForge cache - inspect or request thumbnails through the active Windows thumbnail provider

USAGE:
    cache <status|warm|refresh> <file|folder> [more files...] [--size <px>]

COMMANDS:
    status     Query the Windows thumbnail cache only (WTS_INCACHEONLY, no extraction)
    warm       Extract and cache a missing thumbnail via the active Windows provider
    refresh    Force re-extraction and refresh of the cached thumbnail

OPTIONS:
    --size <px>    Requested edge size from 1 to 1024 (default: 512)
    -h, --help     Show this help

NOTES:
    Only .psd, .psb, .ai, and .eps files are handled. Folders are scanned
    non-recursively. Reparse points, offline files, and cloud placeholders are
    skipped. The provider label is resolved by reading the registry; nothing is
    written to the registry.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    Status,
    Warm,
    Refresh,
}

impl Command {
    fn name(self) -> &'static str {
        match self {
            Self::Status => "status",
            Self::Warm => "warm",
            Self::Refresh => "refresh",
        }
    }

    fn wts_flags(self) -> WTS_FLAGS {
        match self {
            Self::Status => WTS_INCACHEONLY,
            Self::Warm => WTS_EXTRACT,
            Self::Refresh => WTS_FORCEEXTRACTION,
        }
    }
}

struct Cli {
    command: Command,
    paths: Vec<PathBuf>,
    size: u32,
}

enum Parsed {
    Help,
    Run(Cli),
}

struct ComGuard {
    uninitialize: bool,
}

impl ComGuard {
    fn init() -> Result<Self, String> {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        if hr.is_ok() {
            Ok(Self { uninitialize: true })
        } else if hr == RPC_E_CHANGED_MODE {
            Ok(Self {
                uninitialize: false,
            })
        } else {
            Err(format!("CoInitializeEx failed: {}", format_hresult(hr)))
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.uninitialize {
            unsafe { CoUninitialize() };
        }
    }
}

#[derive(Default)]
struct Scan {
    files: Vec<PathBuf>,
    skipped: Vec<(PathBuf, String)>,
    errors: Vec<String>,
}

fn main() -> ExitCode {
    let parsed = parse_args(std::env::args_os().skip(1).collect());
    match parsed {
        Ok(Parsed::Help) => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Parsed::Run(cli)) => ExitCode::from(run(cli)),
        Err(message) => {
            eprintln!("error: {message}");
            eprintln!("Try 'cache --help' for usage.");
            ExitCode::from(2)
        }
    }
}

fn parse_args(args: Vec<OsString>) -> Result<Parsed, String> {
    let mut args = args.into_iter();
    let Some(first) = args.next() else {
        return Err("missing command".to_string());
    };
    let Some(first_text) = first.to_str() else {
        return Err("command must be status, warm, or refresh".to_string());
    };
    if matches!(first_text, "-h" | "--help" | "help") {
        return Ok(Parsed::Help);
    }
    let command = match first_text.to_ascii_lowercase().as_str() {
        "status" => Command::Status,
        "warm" => Command::Warm,
        "refresh" => Command::Refresh,
        _ => {
            return Err(format!(
                "unknown command {:?} (expected status, warm, or refresh)",
                first_text
            ));
        }
    };

    let mut paths = Vec::new();
    let mut size = thumbforge::DEFAULT_SIZE;
    let mut parse_options = true;
    while let Some(arg) = args.next() {
        if parse_options {
            if arg == OsStr::new("--") {
                parse_options = false;
                continue;
            }
            if let Some(text) = arg.to_str() {
                if matches!(text, "-h" | "--help") {
                    return Ok(Parsed::Help);
                }
                if text == "--size" {
                    let Some(value) = args.next() else {
                        return Err("--size requires a value".to_string());
                    };
                    size = parse_size(value.to_str())?;
                    continue;
                }
                if let Some(value) = text.strip_prefix("--size=") {
                    size = parse_size(Some(value))?;
                    continue;
                }
                if text.starts_with('-') {
                    return Err(format!("unknown option: {text}"));
                }
            }
        }
        paths.push(PathBuf::from(arg));
    }

    if paths.is_empty() {
        return Err("missing file or folder path".to_string());
    };
    Ok(Parsed::Run(Cli {
        command,
        paths,
        size,
    }))
}

fn parse_size(value: Option<&str>) -> Result<u32, String> {
    let Some(value) = value else {
        return Err(format!(
            "--size must be a whole number from {MIN_SIZE} to {MAX_SIZE}"
        ));
    };
    let size = value.trim().parse::<u32>().map_err(|_| {
        format!(
            "invalid --size value {value:?}: expected a whole number from {MIN_SIZE} to {MAX_SIZE}"
        )
    })?;
    if !(MIN_SIZE..=MAX_SIZE).contains(&size) {
        return Err(format!(
            "--size must be from {MIN_SIZE} to {MAX_SIZE}, got {size}"
        ));
    }
    Ok(size)
}

fn extension_of(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    SUPPORTED_EXTENSIONS.contains(&ext.as_str()).then_some(ext)
}

fn avoidance_reason(meta: &Metadata) -> Option<String> {
    let attrs = meta.file_attributes();
    let mut reasons = Vec::new();
    if attrs & FILE_ATTRIBUTE_OFFLINE != 0 {
        reasons.push("offline");
    }
    if attrs & (FILE_ATTRIBUTE_RECALL_ON_OPEN | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS) != 0 {
        reasons.push("cloud placeholder");
    }
    if meta.file_type().is_symlink() || attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        reasons.push("reparse point");
    }
    if reasons.is_empty() {
        None
    } else {
        Some(reasons.join(", "))
    }
}

fn scan_input(path: &Path) -> Result<Scan, String> {
    let meta = fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let file_type = meta.file_type();

    if file_type.is_file() {
        if extension_of(path).is_none() {
            return Err(format!(
                "{}: unsupported file type (only .psd, .psb, .ai, and .eps are handled)",
                path.display()
            ));
        }
        if let Some(reason) = avoidance_reason(&meta) {
            return Err(format!("{}: skipped ({reason})", path.display()));
        }
        return Ok(Scan {
            files: vec![path.to_path_buf()],
            ..Scan::default()
        });
    }

    if file_type.is_dir() {
        if let Some(reason) = avoidance_reason(&meta) {
            return Err(format!(
                "{}: refusing to scan folder ({reason})",
                path.display()
            ));
        }
        let entries = fs::read_dir(path)
            .map_err(|e| format!("{}: cannot read folder: {e}", path.display()))?;
        let mut scan = Scan::default();
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(e) => {
                    scan.errors
                        .push(format!("{}: cannot read folder entry: {e}", path.display()));
                    continue;
                }
            };
            let entry_path = entry.path();
            if extension_of(&entry_path).is_none() {
                continue;
            }
            let meta = match entry.metadata() {
                Ok(meta) => meta,
                Err(e) => {
                    scan.errors
                        .push(format!("{}: cannot inspect: {e}", entry_path.display()));
                    continue;
                }
            };
            let entry_type = meta.file_type();
            if entry_type.is_dir() {
                continue;
            }
            if let Some(reason) = avoidance_reason(&meta) {
                scan.skipped.push((entry_path, reason));
                continue;
            }
            if !entry_type.is_file() {
                continue;
            }
            scan.files.push(entry_path);
        }
        scan.files.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
        scan.skipped
            .sort_by(|a, b| a.0.file_name().cmp(&b.0.file_name()));
        return Ok(scan);
    }

    if let Some(reason) = avoidance_reason(&meta) {
        return Err(format!("{}: skipped ({reason})", path.display()));
    }
    Err(format!("{}: not a regular file or folder", path.display()))
}

fn run(cli: Cli) -> u8 {
    let mut scan = Scan::default();
    for path in &cli.paths {
        match scan_input(path) {
            Ok(mut part) => {
                scan.files.append(&mut part.files);
                scan.skipped.append(&mut part.skipped);
                scan.errors.append(&mut part.errors);
            }
            Err(message) => scan.errors.push(message),
        }
    }

    for (path, reason) in &scan.skipped {
        eprintln!("skipped: {} ({reason})", path.display());
    }
    for error in &scan.errors {
        eprintln!("error: {error}");
    }

    if scan.files.is_empty() {
        println!(
            "No eligible .psd, .psb, .ai, or .eps files in {}",
            cli.paths[0].display()
        );
        println!(
            "summary: 0 ok, {} failed, {} skipped",
            scan.errors.len(),
            scan.skipped.len()
        );
        return u8::from(!scan.errors.is_empty());
    }

    println!("cache backend: Windows IThumbnailCache (LocalThumbnailCache)");
    let mut extensions = BTreeSet::new();
    for path in &scan.files {
        if let Some(ext) = extension_of(path) {
            extensions.insert(ext);
        }
    }
    for ext in &extensions {
        println!(
            "active Windows provider [.{ext}]: {}",
            active_provider_label(&format!(".{ext}"))
        );
    }

    let _com = match ComGuard::init() {
        Ok(com) => com,
        Err(message) => {
            eprintln!("error: {message}");
            return 1;
        }
    };
    let cache = match create_cache() {
        Ok(cache) => cache,
        Err(message) => {
            eprintln!("error: {message}");
            return 1;
        }
    };

    let mut ok = 0usize;
    let mut failed = scan.errors.len();
    for path in &scan.files {
        match process_file(&cache, cli.command, path, cli.size) {
            Ok(()) => ok += 1,
            Err(message) => {
                failed += 1;
                eprintln!("error: {}: {message}", path.display());
            }
        }
    }
    println!(
        "summary: {ok} ok, {failed} failed, {} skipped",
        scan.skipped.len()
    );
    u8::from(failed > 0)
}

fn create_cache() -> Result<IThumbnailCache, String> {
    let mut last_error = String::new();
    for context in [
        CLSCTX_INPROC_SERVER | CLSCTX_LOCAL_SERVER,
        CLSCTX_LOCAL_SERVER,
        CLSCTX_INPROC_SERVER,
    ] {
        let result: std::result::Result<IThumbnailCache, Error> =
            unsafe { CoCreateInstance(&LocalThumbnailCache, None::<&IUnknown>, context) };
        match result {
            Ok(cache) => return Ok(cache),
            Err(e) => last_error = format_error(&e),
        }
    }
    Err(format!(
        "cannot create Windows thumbnail cache (LocalThumbnailCache): {last_error}"
    ))
}

fn process_file(
    cache: &IThumbnailCache,
    command: Command,
    path: &Path,
    size: u32,
) -> Result<(), String> {
    let item = make_shell_item(path)?;
    let mut thumb: Option<ISharedBitmap> = None;
    let mut cache_flags = WTS_DEFAULT;
    let mut thumbnail_id = WTS_THUMBNAILID::default();
    let result = unsafe {
        cache.GetThumbnail(
            &item,
            size,
            command.wts_flags(),
            Some(&mut thumb),
            Some(&mut cache_flags),
            Some(&mut thumbnail_id),
        )
    };

    match (command, result) {
        (Command::Status, Ok(())) => {
            if let Some(thumb) = thumb.as_ref() {
                println!(
                    "{} | cached | {} | cache_flags={}",
                    path.display(),
                    thumb_info(thumb),
                    cache_flags_label(cache_flags)
                );
            } else {
                println!(
                    "{} | not cached | thumbnail cache returned no bitmap",
                    path.display()
                );
            }
            Ok(())
        }
        (Command::Status, Err(e)) => {
            println!(
                "{} | not cached | {}",
                path.display(),
                format_hresult(e.code())
            );
            Ok(())
        }
        (Command::Warm | Command::Refresh, Ok(())) => {
            let Some(thumb) = thumb.as_ref() else {
                return Err("thumbnail cache reported success but returned no bitmap".to_string());
            };
            let state = match command {
                Command::Warm if cache_flags.contains(WTS_CACHED) => "already cached",
                Command::Warm => "cached",
                Command::Refresh => "refreshed",
                Command::Status => "ok",
            };
            println!(
                "{} | {} | {} | {} | cache_flags={}",
                path.display(),
                command.name(),
                state,
                thumb_info(thumb),
                cache_flags_label(cache_flags)
            );
            Ok(())
        }
        (Command::Warm | Command::Refresh, Err(e)) => Err(format!(
            "{} failed: {}",
            command.name(),
            format_hresult(e.code())
        )),
    }
}

fn make_shell_item(path: &Path) -> Result<windows::Win32::UI::Shell::IShellItem, String> {
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|e| format!("cannot resolve current folder: {e}"))?
            .join(path)
    };
    let absolute = normalize_shell_path(&joined);
    let wide: Vec<u16> = absolute
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe { SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None::<&IBindCtx>) }
        .map_err(|e| format!("cannot create shell item: {}", format_error(&e)))
}

fn normalize_shell_path(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => {
                let value = match prefix.kind() {
                    Prefix::VerbatimDisk(letter) => OsString::from(format!("{}:", letter as char)),
                    Prefix::VerbatimUNC(server, share) => {
                        let mut wide = vec![b'\\' as u16, b'\\' as u16];
                        wide.extend(server.encode_wide());
                        wide.push(b'\\' as u16);
                        wide.extend(share.encode_wide());
                        OsString::from_wide(&wide)
                    }
                    _ => prefix.as_os_str().to_os_string(),
                };
                normalized.push(value);
            }
            Component::RootDir => normalized.push(Component::RootDir.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(
                    normalized.components().next_back(),
                    Some(Component::Normal(_))
                ) {
                    normalized.pop();
                }
            }
            Component::Normal(part) => normalized.push(part),
        }
    }
    normalized
}

fn thumb_info(thumb: &ISharedBitmap) -> String {
    let dimensions = match unsafe { thumb.GetSize() } {
        Ok(size) => format!("{}x{}", size.cx, size.cy),
        Err(e) => format!("size-error({})", format_error(&e)),
    };
    let format = match unsafe { thumb.GetFormat() } {
        Ok(format) => alpha_label(format).to_string(),
        Err(e) => format!("format-error({})", format_error(&e)),
    };
    format!("{dimensions} {format}")
}

fn alpha_label(format: WTS_ALPHATYPE) -> &'static str {
    if format == WTSAT_ARGB {
        "ARGB"
    } else if format == WTSAT_RGB {
        "RGB"
    } else if format == WTSAT_UNKNOWN {
        "UNKNOWN"
    } else {
        "OTHER"
    }
}

fn cache_flags_label(flags: WTS_CACHEFLAGS) -> String {
    let mut parts = Vec::new();
    if flags.contains(WTS_CACHED) {
        parts.push("cached");
    }
    if flags.contains(WTS_LOWQUALITY) {
        parts.push("low-quality");
    }
    if parts.is_empty() {
        "default".to_string()
    } else {
        parts.join("+")
    }
}

fn clean_message(message: &str) -> String {
    message
        .trim_matches(|c: char| c.is_whitespace() || c == '\0')
        .to_string()
}

fn format_error(e: &Error) -> String {
    let message = clean_message(&e.message());
    let hex = format!("0x{:08X}", e.code().0 as u32);
    if message.is_empty() {
        hex
    } else {
        format!("{hex}: {message}")
    }
}

fn format_hresult(code: HRESULT) -> String {
    let label = if code == WTS_E_FAILEDEXTRACTION {
        Some("extraction failed")
    } else if code == WTS_E_EXTRACTIONTIMEDOUT {
        Some("extraction timed out")
    } else if code == WTS_E_SURROGATEUNAVAILABLE {
        Some("thumbnail surrogate unavailable")
    } else if code == WTS_E_FASTEXTRACTIONNOTSUPPORTED {
        Some("fast extraction not supported")
    } else if code == WTS_E_DATAFILEUNAVAILABLE {
        Some("thumbnail data file unavailable")
    } else if code == WTS_E_EXTRACTIONPENDING {
        Some("extraction pending")
    } else if code == WTS_E_EXTRACTIONBLOCKED {
        Some("extraction blocked by policy")
    } else if code == WTS_E_NOSTORAGEPROVIDERTHUMBNAILHANDLER {
        Some("no storage provider thumbnail handler")
    } else {
        None
    };
    let message = clean_message(&code.message());
    let hex = format!("0x{:08X}", code.0 as u32);
    match label {
        Some(label) if message.is_empty() => format!("{label} [{hex}]"),
        Some(label) => format!("{label} [{hex}: {message}]"),
        None if message.is_empty() => format!("[{hex}]"),
        None => format!("[{hex}: {message}]"),
    }
}

fn reg_get_string(subkey: &str, value: Option<&str>) -> Option<String> {
    let subkey_wide: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
    let value_wide: Option<Vec<u16>> =
        value.map(|value| value.encode_utf16().chain(std::iter::once(0)).collect());
    let value_ptr = value_wide
        .as_ref()
        .map_or(ptr::null(), |value| value.as_ptr());
    let mut data = vec![0u16; 512];

    loop {
        let mut bytes = (data.len() * size_of::<u16>()) as u32;
        let result = unsafe {
            RegGetValueW(
                i32::MIN as isize as *mut c_void, // HKEY_CLASSES_ROOT is sign-extended
                subkey_wide.as_ptr(),
                value_ptr,
                RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
                ptr::null_mut(),
                data.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        if result == ERROR_SUCCESS {
            let words = (bytes as usize / size_of::<u16>()).min(data.len());
            let end = data[..words]
                .iter()
                .position(|&unit| unit == 0)
                .unwrap_or(words);
            if end == 0 {
                return None;
            }
            return Some(String::from_utf16_lossy(&data[..end]));
        }
        if result == ERROR_MORE_DATA && data.len() < 32_768 {
            let needed = (bytes as usize).div_ceil(size_of::<u16>());
            data.resize(needed.clamp(data.len() + 1, 32_768), 0);
            continue;
        }
        return None;
    }
}

fn active_provider_label(ext: &str) -> String {
    let mut candidate_keys = vec![format!(r"{ext}\ShellEx\{THUMBNAIL_HANDLER_GUID}")];
    if let Some(prog_id) = reg_get_string(ext, None) {
        let prog_id = prog_id.trim();
        if !prog_id.is_empty() && !prog_id.eq_ignore_ascii_case(ext) {
            candidate_keys.push(format!(r"{prog_id}\ShellEx\{THUMBNAIL_HANDLER_GUID}"));
        }
    }
    candidate_keys.push(format!(
        r"SystemFileAssociations\{ext}\ShellEx\{THUMBNAIL_HANDLER_GUID}"
    ));

    for key in candidate_keys {
        let Some(clsid) = reg_get_string(&key, None) else {
            continue;
        };
        let clsid = clsid.trim().trim_matches('"').trim().to_string();
        if clsid.is_empty() {
            continue;
        }
        let server = reg_get_string(&format!(r"CLSID\{clsid}\InprocServer32"), None)
            .or_else(|| reg_get_string(&format!(r"CLSID\{clsid}\LocalServer32"), None))
            .map(|server| server.trim().trim_matches('"').trim().to_string())
            .filter(|server| !server.is_empty());
        if let Some(server) = server {
            if server.to_ascii_lowercase().contains("thumbforge") {
                return format!("ThumbForge ({server}) [CLSID {clsid}]");
            }
            return format!("{server} [CLSID {clsid}]");
        }
        return format!("CLSID {clsid} (server path not found)");
    }
    "Windows default shell thumbnail provider (no registered ShellEx thumbnail handler)".to_string()
}

use std::collections::HashSet;
use std::env;
use std::error::Error;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
#[cfg(feature = "embedded")]
use std::io::Cursor;
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use rawzip::{CompressionMethod, MAX_CENTRAL_DIRECTORY_RECORD_SIZE, ZipArchive};
use tempfile::{Builder, TempDir};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const USAGE: &str = "usage:\n  weaft-zip-runtime host ZIP APP_DIR\n  \
                     weaft-zip-runtime source ZIP COMPILER HOST APP_DIR [--param KEY=VALUE]";

#[cfg(feature = "embedded")]
const EMBEDDED_USAGE: &str = "\n  weaft-zip-runtime embedded-host APP_DIR\n  \
                              weaft-zip-runtime embedded-source HOST APP_DIR [--param KEY=VALUE]";

#[cfg(feature = "embedded")]
const HOST_ZIP: &[u8] = include_bytes!(env!("WEAFT_HOST_ZIP"));
#[cfg(feature = "embedded")]
const SOURCE_ZIP: &[u8] = include_bytes!(env!("WEAFT_SOURCE_ZIP"));
#[cfg(feature = "embedded")]
const COMPILER: &[u8] = include_bytes!(env!("WEAFT_COMPILER"));

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("weaft-zip-runtime: {error}");
            ExitCode::FAILURE
        },
    }
}

fn run(args: &[OsString]) -> Result<()> {
    let Some((mode, args)) = args.split_first() else {
        return Err(usage());
    };
    let (stage, host_dir) = match (mode.to_str(), args) {
        (Some("host"), [zip, app_dir]) => unpack_host(open_input(zip)?, Path::new(app_dir))?,
        (Some("source"), [zip, compiler, host, app_dir, params @ ..]) => build_source(
            open_input(zip)?,
            open_input(compiler)?,
            SourceArgs::new(host, app_dir, params)?,
        )?,
        #[cfg(feature = "embedded")]
        (Some("embedded-host"), [app_dir]) => {
            unpack_host(Cursor::new(HOST_ZIP), Path::new(app_dir))?
        },
        #[cfg(feature = "embedded")]
        (Some("embedded-source"), [host, app_dir, params @ ..]) => build_source(
            Cursor::new(SOURCE_ZIP),
            COMPILER,
            SourceArgs::new(host, app_dir, params)?,
        )?,
        _ => return Err(usage()),
    };

    let path = host_dir
        .to_str()
        .filter(|path| !path.contains(['\r', '\n']))
        .ok_or_else(|| {
            format!("cannot print the host directory as one UTF-8 line: {host_dir:?}")
        })?;
    writeln!(io::stdout().lock(), "{path}")?;
    drop(stage.keep());
    Ok(())
}

fn usage() -> Box<dyn Error> {
    #[cfg(feature = "embedded")]
    return format!("{USAGE}{EMBEDDED_USAGE}").into();
    #[cfg(not(feature = "embedded"))]
    USAGE.into()
}

fn open_input(path: &OsStr) -> Result<File> {
    File::open(path).map_err(|error| format!("cannot open {path:?}: {error}").into())
}

struct SourceArgs<'a> {
    host: &'a str,
    app_dir: &'a Path,
    params: &'a [OsString],
}

impl<'a> SourceArgs<'a> {
    fn new(host: &'a OsStr, app_dir: &'a OsStr, params: &'a [OsString]) -> Result<Self> {
        let host = host
            .to_str()
            .filter(|host| valid_component(host))
            .ok_or_else(|| format!("invalid host name {host:?}"))?;
        for pair in params.chunks(2) {
            let [flag, value] = pair else {
                return Err(usage());
            };
            let assignment = value.to_str().and_then(|value| value.split_once('='));
            if flag != "--param" || assignment.is_none_or(|(key, _)| key.is_empty()) {
                return Err(usage());
            }
        }
        Ok(Self {
            host,
            app_dir: Path::new(app_dir),
            params,
        })
    }
}

fn unpack_host(zip: impl Read + Seek, app_dir: &Path) -> Result<(TempDir, PathBuf)> {
    let output = staging_dir(&absolute_app_dir(app_dir)?, "weaft-output-")?;
    let host_dir = output.path().to_owned();
    extract(zip, &host_dir)?;
    Ok((output, host_dir))
}

fn build_source(
    zip: impl Read + Seek,
    compiler: impl Read,
    args: SourceArgs<'_>,
) -> Result<(TempDir, PathBuf)> {
    let app_dir = absolute_app_dir(args.app_dir)?;
    let source = staging_dir(&app_dir, "weaft-source-")?;
    extract(zip, source.path())?;

    let bin = staging_dir(&app_dir, "weaft-compiler-")?;
    let executable = bin.path().join(format!("weaft{}", env::consts::EXE_SUFFIX));
    stage_compiler(compiler, &executable)?;

    let output = staging_dir(&app_dir, "weaft-output-")?;
    let host_dir = output.path().join(args.host);
    fs::create_dir(&host_dir)?;

    let status = Command::new(&executable)
        .current_dir(source.path())
        .arg("build")
        .arg("--manifest-path")
        .arg(source.path())
        .arg("--target")
        .arg(args.host)
        .arg("--out")
        .arg(output.path())
        .args(args.params)
        .stdin(Stdio::null())
        .stdout(Stdio::from(io::stderr()))
        .stderr(Stdio::inherit())
        .status()
        .map_err(|error| format!("cannot launch {}: {error}", executable.display()))?;
    if !status.success() {
        return Err(format!("compiler build for {} failed with {status}", args.host).into());
    }

    bin.close()?;
    source.close()?;
    Ok((output, host_dir))
}

fn staging_dir(app_dir: &Path, prefix: &str) -> Result<TempDir> {
    let mut builder = Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    builder
        .prefix(prefix)
        .tempdir_in(app_dir)
        .map_err(|error| format!("cannot stage files in {}: {error}", app_dir.display()).into())
}

fn absolute_app_dir(app_dir: &Path) -> Result<PathBuf> {
    app_dir.canonicalize().map_err(|error| {
        format!(
            "cannot resolve app directory {}: {error}",
            app_dir.display()
        )
        .into()
    })
}

fn stage_compiler(mut input: impl Read, path: &Path) -> Result<()> {
    let mut file = File::create_new(path)?;
    io::copy(&mut input, &mut file)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        file.set_permissions(fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn extract(zip: impl Read + Seek, destination: &Path) -> Result<()> {
    let mut buffer = vec![0; MAX_CENTRAL_DIRECTORY_RECORD_SIZE];
    let archive = ZipArchive::from_seekable(zip, &mut buffer)?;
    let mut entries = archive.entries(&mut buffer);
    let mut directories = HashSet::new();

    while let Some(entry) = entries.next_entry()? {
        let raw_path = entry.file_path();
        let name = std::str::from_utf8(raw_path.as_ref())
            .map_err(|error| format!("invalid UTF-8 in ZIP member name: {error}"))?;
        let directory = name.strip_suffix('/');
        let path = directory.unwrap_or(name);
        if !path.split('/').all(valid_component) {
            return Err(format!("invalid ZIP member path {name:?}").into());
        }
        if entry.compression_method() != CompressionMethod::STORE || entry.flags().is_encrypted() {
            return Err(format!("ZIP member {name:?} must be unencrypted and Stored").into());
        }

        let mut output = destination.to_owned();
        let mut components = path.split('/').peekable();
        while let Some(component) = components.next() {
            output.push(component);
            // A different spelling must try to create the directory and surface filesystem aliases.
            if (components.peek().is_some() || directory.is_some())
                && directories.insert(output.clone())
            {
                fs::create_dir(&output).map_err(|error| {
                    format!(
                        "cannot create directory {} for ZIP member {name:?}: {error}",
                        output.display()
                    )
                })?;
            }
        }
        if directory.is_none() {
            let member = archive
                .get_entry(entry.wayfinder())
                .map_err(|error| format!("cannot read ZIP member {name:?}: {error}"))?;
            let mut file = File::create_new(&output)
                .map_err(|error| format!("cannot create ZIP member {name:?}: {error}"))?;
            io::copy(&mut member.verifying_reader(member.reader()), &mut file)
                .map_err(|error| format!("cannot extract ZIP member {name:?}: {error}"))?;
        }
    }
    Ok(())
}

fn valid_component(name: &str) -> bool {
    if name.is_empty()
        || name.ends_with(['.', ' '])
        || name.contains(['\\', '/', ':', '<', '>', '"', '|', '?', '*'])
        || name.chars().any(|character| character < ' ')
    {
        return false;
    }
    let stem = name.split('.').next().unwrap_or(name).trim_end_matches(' ');
    let stem = stem.to_ascii_uppercase();
    let device_number = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"));
    !matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) && !matches!(
        device_number,
        Some("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
    )
}

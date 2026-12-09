use crate::package::{self, Manifest, RuntimeSource};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use zip::write::{SimpleFileOptions, ZipWriter};
use zip::{CompressionMethod, ZipArchive};

pub const MAX_PACKAGE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_PACKAGE_ENTRIES: usize = 4096;
const MAX_PACKAGE_FILE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_PACKAGE_CONTENT_BYTES: u64 = 256 * 1024 * 1024;
const HASH_BUFFER_BYTES: usize = 64 * 1024;

#[derive(Debug)]
pub struct PackageReport {
    pub manifest: Manifest,
    pub path: PathBuf,
    pub sha256: String,
}

struct SourceFile {
    path: PathBuf,
    archive_name: String,
    size: u64,
}

struct ArchiveEntry {
    index: usize,
    path: PathBuf,
    directory: bool,
    size: u64,
}

pub fn pack_project(project_path: &Path, output_path: &Path) -> Result<PackageReport, String> {
    require_gwp_extension(output_path)?;
    let source = package::validate_project(project_path)?;
    let mut files = Vec::new();
    let mut total_bytes = 0_u64;
    collect_source_files(&source.root, &source.root, &mut files, &mut total_bytes)?;
    files.sort_by(|left, right| left.archive_name.cmp(&right.archive_name));

    let parent = output_parent(output_path);
    fs::create_dir_all(parent).map_err(|error| {
        format!(
            "create package output directory {}: {error}",
            parent.display()
        )
    })?;
    let output = OpenOptions::new()
        .write(true)
        .read(true)
        .create_new(true)
        .mode(0o644)
        .open(output_path)
        .map_err(|error| format!("create package {}: {error}", output_path.display()))?;

    let package_result = (|| -> Result<(), String> {
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .compression_level(Some(6))
            .unix_permissions(0o644);
        let mut writer = ZipWriter::new(output);
        for source_file in &files {
            let metadata = fs::symlink_metadata(&source_file.path).map_err(|error| {
                format!(
                    "inspect package file {}: {error}",
                    source_file.path.display()
                )
            })?;
            if metadata.file_type().is_symlink() || !metadata.is_file() {
                return Err(format!(
                    "package source {} changed while packing",
                    source_file.path.display()
                ));
            }
            writer
                .start_file(&source_file.archive_name, options)
                .map_err(|error| format!("add {} to package: {error}", source_file.archive_name))?;
            let mut input = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(&source_file.path)
                .map_err(|error| format!("read {}: {error}", source_file.path.display()))?;
            let input_metadata = input
                .metadata()
                .map_err(|error| format!("inspect {}: {error}", source_file.path.display()))?;
            if !input_metadata.is_file()
                || input_metadata.len() != source_file.size
                || input_metadata.len() > MAX_PACKAGE_FILE_BYTES
            {
                return Err(format!(
                    "package source {} changed while packing",
                    source_file.path.display()
                ));
            }
            let copied = io::copy(
                &mut Read::by_ref(&mut input).take(MAX_PACKAGE_FILE_BYTES.saturating_add(1)),
                &mut writer,
            )
            .map_err(|error| {
                format!("write {} into package: {error}", source_file.path.display())
            })?;
            if copied != source_file.size {
                return Err(format!(
                    "package source {} changed while packing",
                    source_file.path.display()
                ));
            }
        }
        writer
            .finish()
            .map_err(|error| format!("finish package archive: {error}"))?;
        Ok(())
    })();

    if let Err(error) = package_result {
        let _ = fs::remove_file(output_path);
        return Err(error);
    }

    let size = fs::metadata(output_path)
        .map_err(|error| format!("inspect package {}: {error}", output_path.display()))?
        .len();
    if size > MAX_PACKAGE_BYTES {
        let _ = fs::remove_file(output_path);
        return Err(format!(
            "package is {size} bytes; the limit is {MAX_PACKAGE_BYTES} bytes"
        ));
    }
    let sha256 = sha256_file(output_path)?;
    Ok(PackageReport {
        manifest: source.manifest,
        path: output_path.to_path_buf(),
        sha256,
    })
}

pub fn install_package(
    package_path: &Path,
    expected_sha256: Option<&str>,
) -> Result<PackageReport, String> {
    install_package_inner(package_path, expected_sha256, false)
}

pub fn update_package(
    package_path: &Path,
    expected_sha256: Option<&str>,
) -> Result<PackageReport, String> {
    install_package_inner(package_path, expected_sha256, true)
}

pub fn validate_package(
    package_path: &Path,
    expected_sha256: Option<&str>,
) -> Result<PackageReport, String> {
    require_gwp_extension(package_path)?;
    let metadata = fs::symlink_metadata(package_path)
        .map_err(|error| format!("inspect package {}: {error}", package_path.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err("package must be a regular file, not a symlink".to_string());
    }

    let mut input = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(package_path)
        .map_err(|error| format!("open package {}: {error}", package_path.display()))?;
    let metadata = input
        .metadata()
        .map_err(|error| format!("inspect package {}: {error}", package_path.display()))?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > MAX_PACKAGE_BYTES {
        return Err(format!(
            "package size must be between 1 byte and {MAX_PACKAGE_BYTES} bytes"
        ));
    }

    let sha256 = sha256_reader(&mut input)
        .map_err(|error| format!("hash {}: {error}", package_path.display()))?;
    if let Some(expected) = expected_sha256.map(normalize_sha256).transpose()? {
        if sha256 != expected {
            return Err(format!(
                "SHA-256 mismatch: expected {expected}, got {sha256}"
            ));
        }
    }

    input
        .seek(SeekFrom::Start(0))
        .map_err(|error| format!("rewind package {}: {error}", package_path.display()))?;
    let mut archive =
        ZipArchive::new(input).map_err(|error| format!("read .gwp archive: {error}"))?;
    let entries = inspect_archive(&mut archive)?;
    let staging = create_temporary_validation_directory()?;
    let result = (|| {
        extract_archive(&mut archive, &entries, &staging)?;
        let source = package::validate_project(&staging)
            .map_err(|error| format!("package manifest validation failed: {error}"))?;
        Ok(PackageReport {
            manifest: source.manifest,
            path: package_path.to_path_buf(),
            sha256,
        })
    })();
    let cleanup = fs::remove_dir_all(&staging)
        .map_err(|error| format!("remove package validation staging directory: {error}"));
    match (result, cleanup) {
        (Ok(report), Ok(())) => Ok(report),
        (Err(error), _) => Err(error),
        (Ok(_), Err(error)) => Err(error),
    }
}

fn install_package_inner(
    package_path: &Path,
    expected_sha256: Option<&str>,
    replace_existing: bool,
) -> Result<PackageReport, String> {
    require_gwp_extension(package_path)?;
    let metadata = fs::symlink_metadata(package_path)
        .map_err(|error| format!("inspect package {}: {error}", package_path.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err("package must be a regular file, not a symlink".to_string());
    }
    let mut input = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(package_path)
        .map_err(|error| format!("open package {}: {error}", package_path.display()))?;
    let metadata = input
        .metadata()
        .map_err(|error| format!("inspect package {}: {error}", package_path.display()))?;
    if !metadata.is_file() {
        return Err("package must be a regular file".to_string());
    }
    if metadata.len() == 0 || metadata.len() > MAX_PACKAGE_BYTES {
        return Err(format!(
            "package size must be between 1 byte and {MAX_PACKAGE_BYTES} bytes"
        ));
    }

    let expected_sha256 = expected_sha256.map(normalize_sha256).transpose()?;
    let sha256 = sha256_reader(&mut input)
        .map_err(|error| format!("hash {}: {error}", package_path.display()))?;
    if let Some(expected) = expected_sha256 {
        if sha256 != expected {
            return Err(format!(
                "SHA-256 mismatch: expected {expected}, got {sha256}"
            ));
        }
    }

    input
        .seek(SeekFrom::Start(0))
        .map_err(|error| format!("rewind package {}: {error}", package_path.display()))?;
    let mut archive =
        ZipArchive::new(input).map_err(|error| format!("read .gwp archive: {error}"))?;
    let entries = inspect_archive(&mut archive)?;
    let install_root = installed_packages_root()?;
    fs::create_dir_all(&install_root)
        .map_err(|error| format!("create installed game directory: {error}"))?;
    secure_directory(&install_root)?;

    let stage = create_staging_directory(&install_root)?;
    let extracted = extract_archive(&mut archive, &entries, &stage);
    if let Err(error) = extracted {
        let _ = fs::remove_dir_all(&stage);
        return Err(error);
    }

    let validated = match package::validate_project(&stage) {
        Ok(source) => source,
        Err(error) => {
            let _ = fs::remove_dir_all(&stage);
            return Err(format!("package manifest validation failed: {error}"));
        }
    };
    let destination = install_root.join(&validated.manifest.id);
    let previous = match fs::symlink_metadata(&destination) {
        Ok(_) if replace_existing => {
            match validate_installed_root(&destination, &validated.manifest.id) {
                Ok(source) => {
                    if compare_versions(&validated.manifest.version, &source.manifest.version)
                        != std::cmp::Ordering::Greater
                    {
                        let _ = fs::remove_dir_all(&stage);
                        return Err(format!(
                            "update version {} must be newer than installed version {}",
                            validated.manifest.version, source.manifest.version
                        ));
                    }
                    Some(source.manifest)
                }
                Err(error) => {
                    let _ = fs::remove_dir_all(&stage);
                    return Err(error);
                }
            }
        }
        Ok(_) => {
            let _ = fs::remove_dir_all(&stage);
            return Err(format!(
                "{} is already installed; use the update command to replace it",
                validated.manifest.id
            ));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            if replace_existing {
                let _ = fs::remove_dir_all(&stage);
                return Err(format!(
                    "{} is not installed; use install for a new game",
                    validated.manifest.id
                ));
            }
            None
        }
        Err(error) => {
            let _ = fs::remove_dir_all(&stage);
            return Err(format!(
                "inspect installed game {}: {error}",
                destination.display()
            ));
        }
    };
    if previous.is_some() {
        let backup = create_backup_path(&install_root, &validated.manifest.id)?;
        fs::rename(&destination, &backup).map_err(|error| {
            let _ = fs::remove_dir_all(&stage);
            format!(
                "stage installed game update {}: {error}",
                validated.manifest.id
            )
        })?;
        if let Err(error) = fs::rename(&stage, &destination) {
            let restore = fs::rename(&backup, &destination);
            let _ = fs::remove_dir_all(&stage);
            return Err(match restore {
                Ok(()) => format!("commit installed game update {}: {error}", validated.manifest.id),
                Err(restore_error) => format!(
                    "commit installed game update {}: {error}; restoring the previous version also failed: {restore_error}",
                    validated.manifest.id
                ),
            });
        }
        let _ = fs::remove_dir_all(backup);
    } else {
        fs::rename(&stage, &destination).map_err(|error| {
            let _ = fs::remove_dir_all(&stage);
            format!("commit installed game {}: {error}", validated.manifest.id)
        })?;
    }

    Ok(PackageReport {
        manifest: validated.manifest,
        path: destination,
        sha256,
    })
}

pub fn installed_manifest(id: &str) -> Result<Option<Manifest>, String> {
    package::validate_id(id)?;
    let root = installed_packages_root()?.join(id);
    match fs::symlink_metadata(&root) {
        Ok(_) => validate_installed_root(&root, id).map(|source| Some(source.manifest)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!(
            "inspect installed game {}: {error}",
            root.display()
        )),
    }
}

fn compare_versions(left: &str, right: &str) -> std::cmp::Ordering {
    let left: Vec<&str> = left.split('.').collect();
    let right: Vec<&str> = right.split('.').collect();
    for (left_part, right_part) in left.iter().zip(&right) {
        let left_part = left_part.trim_start_matches('0');
        let right_part = right_part.trim_start_matches('0');
        let order = left_part
            .len()
            .cmp(&right_part.len())
            .then_with(|| left_part.cmp(right_part));
        if order != std::cmp::Ordering::Equal {
            return order;
        }
    }
    left.len().cmp(&right.len())
}

fn create_backup_path(root: &Path, id: &str) -> Result<PathBuf, String> {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    for attempt in 0..8_u8 {
        let path = root.join(format!(
            ".gwtore-update-{id}-{}-{timestamp}-{attempt}",
            std::process::id()
        ));
        match fs::symlink_metadata(&path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(path),
            Ok(_) => continue,
            Err(error) => return Err(format!("inspect update backup path: {error}")),
        }
    }
    Err("could not create a unique update backup path".to_string())
}

pub fn activate_installed(id: &str) -> Result<Manifest, String> {
    package::validate_id(id)?;
    let root = installed_packages_root()?.join(id);
    let source = validate_installed_root(&root, id)?;
    write_active_id(id)?;
    Ok(source.manifest)
}

pub fn activate_builtin() -> Result<Manifest, String> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("wallpapers/flappy");
    let source = package::validate_project(&root)?;
    clear_active_id()?;
    Ok(source.manifest)
}

pub fn remove_installed(id: &str) -> Result<Manifest, String> {
    package::validate_id(id)?;
    let root = installed_packages_root()?.join(id);
    let source = validate_installed_root(&root, id)?;

    if active_wallpaper_id()?.as_deref() == Some(id) {
        clear_active_id()?;
    }
    fs::remove_dir_all(&root)
        .map_err(|error| format!("remove installed game {}: {error}", root.display()))?;
    Ok(source.manifest)
}

pub fn selected_source() -> Result<Option<RuntimeSource>, String> {
    let Some(id) = active_wallpaper_id()? else {
        return Ok(None);
    };
    let root = installed_packages_root()?.join(&id);
    validate_installed_root(&root, &id)
        .map(Some)
        .map_err(|error| format!("selected wallpaper {id} is unavailable: {error}"))
}

fn validate_installed_root(root: &Path, expected_id: &str) -> Result<RuntimeSource, String> {
    let metadata = fs::symlink_metadata(root)
        .map_err(|error| format!("inspect installed game {}: {error}", root.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(format!(
            "{} is not a regular installed game directory",
            root.display()
        ));
    }
    let source = package::validate_project(root)?;
    if source.manifest.id != expected_id {
        return Err(format!(
            "installed directory ID mismatch: expected {expected_id}, found {}",
            source.manifest.id
        ));
    }
    Ok(source)
}

fn collect_source_files(
    root: &Path,
    directory: &Path,
    files: &mut Vec<SourceFile>,
    total_bytes: &mut u64,
) -> Result<(), String> {
    let mut children = fs::read_dir(directory)
        .map_err(|error| format!("read project directory {}: {error}", directory.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("read project entry: {error}"))?;
    children.sort_by_key(|entry| entry.file_name());

    for child in children {
        if child.file_name() == ".git" {
            continue;
        }
        let path = child.path();
        let metadata = fs::symlink_metadata(&path)
            .map_err(|error| format!("inspect project entry {}: {error}", path.display()))?;
        if metadata.file_type().is_symlink() {
            return Err(format!(
                "project contains a symlink, which cannot be packaged: {}",
                path.display()
            ));
        }
        if metadata.is_dir() {
            collect_source_files(root, &path, files, total_bytes)?;
            continue;
        }
        if !metadata.is_file() {
            return Err(format!("unsupported project entry: {}", path.display()));
        }
        if metadata.len() > MAX_PACKAGE_FILE_BYTES {
            return Err(format!(
                "{} exceeds the per-file limit of {MAX_PACKAGE_FILE_BYTES} bytes",
                path.display()
            ));
        }
        *total_bytes = total_bytes
            .checked_add(metadata.len())
            .ok_or_else(|| "project size overflow".to_string())?;
        if *total_bytes > MAX_PACKAGE_CONTENT_BYTES {
            return Err(format!(
                "project content exceeds the total limit of {MAX_PACKAGE_CONTENT_BYTES} bytes"
            ));
        }
        let relative = path
            .strip_prefix(root)
            .map_err(|_| format!("project entry escaped its root: {}", path.display()))?;
        let archive_name = relative
            .to_str()
            .ok_or_else(|| format!("project path is not UTF-8: {}", path.display()))?
            .to_string();
        package::validate_relative_path(&archive_name)?;
        files.push(SourceFile {
            path,
            archive_name,
            size: metadata.len(),
        });
        if files.len() > MAX_PACKAGE_ENTRIES {
            return Err(format!(
                "project contains more than {MAX_PACKAGE_ENTRIES} files"
            ));
        }
    }
    Ok(())
}

fn inspect_archive(archive: &mut ZipArchive<File>) -> Result<Vec<ArchiveEntry>, String> {
    if archive.is_empty() || archive.len() > MAX_PACKAGE_ENTRIES {
        return Err(format!(
            "package must contain 1 to {MAX_PACKAGE_ENTRIES} entries"
        ));
    }

    let mut entries = Vec::with_capacity(archive.len());
    let mut seen = HashSet::with_capacity(archive.len());
    let mut total_bytes = 0_u64;
    let mut has_root_manifest = false;

    for index in 0..archive.len() {
        let file = archive
            .by_index(index)
            .map_err(|error| format!("read package entry {index}: {error}"))?;
        if file.is_symlink() {
            return Err(format!("package entry {index} is a symlink"));
        }
        let raw_name = file.name_raw();
        if raw_name.is_empty() || !raw_name.is_ascii() || raw_name.contains(&0) {
            return Err("package paths must be non-empty ASCII text".to_string());
        }
        let raw_name =
            std::str::from_utf8(raw_name).map_err(|_| "package paths must be UTF-8".to_string())?;
        let directory = file.is_dir();
        let normalized_name = if directory {
            raw_name.strip_suffix('/').unwrap_or(raw_name)
        } else {
            if raw_name.ends_with('/') {
                return Err(format!(
                    "package entry has an invalid file path: {raw_name}"
                ));
            }
            raw_name
        };
        let path = package::validate_relative_path(normalized_name)?;
        if file.enclosed_name().as_ref() != Some(&path) {
            return Err(format!("package entry has an unsafe path: {raw_name}"));
        }
        if !seen.insert(path.clone()) {
            return Err(format!("package contains a duplicate path: {raw_name}"));
        }

        if let Some(mode) = file.unix_mode() {
            let file_type = mode & 0o170000;
            let expected_type = if directory { 0o040000 } else { 0o100000 };
            if file_type != 0 && file_type != expected_type {
                return Err(format!(
                    "package entry has an unsupported file type: {raw_name}"
                ));
            }
        }

        let size = file.size();
        if directory {
            if size != 0 {
                return Err(format!("package directory contains data: {raw_name}"));
            }
        } else {
            if size > MAX_PACKAGE_FILE_BYTES {
                return Err(format!(
                    "package entry {raw_name} exceeds {MAX_PACKAGE_FILE_BYTES} bytes"
                ));
            }
            total_bytes = total_bytes
                .checked_add(size)
                .ok_or_else(|| "package content size overflow".to_string())?;
            if total_bytes > MAX_PACKAGE_CONTENT_BYTES {
                return Err(format!(
                    "package content exceeds {MAX_PACKAGE_CONTENT_BYTES} bytes"
                ));
            }
            if path == Path::new("manifest.json") {
                has_root_manifest = true;
            }
        }
        entries.push(ArchiveEntry {
            index,
            path,
            directory,
            size,
        });
    }

    if !has_root_manifest {
        return Err("package must contain manifest.json at its root".to_string());
    }
    Ok(entries)
}

fn extract_archive(
    archive: &mut ZipArchive<File>,
    entries: &[ArchiveEntry],
    destination: &Path,
) -> Result<(), String> {
    for entry in entries {
        let target = destination.join(&entry.path);
        if entry.directory {
            fs::create_dir_all(&target).map_err(|error| {
                format!("create package directory {}: {error}", target.display())
            })?;
            continue;
        }

        let parent = target
            .parent()
            .ok_or_else(|| format!("package file has no parent: {}", target.display()))?;
        fs::create_dir_all(parent)
            .map_err(|error| format!("create package directory {}: {error}", parent.display()))?;
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o644)
            .open(&target)
            .map_err(|error| format!("create package file {}: {error}", target.display()))?;
        let mut input = archive
            .by_index(entry.index)
            .map_err(|error| format!("open package entry {}: {error}", target.display()))?;
        let copied = io::copy(
            &mut input.by_ref().take(entry.size.saturating_add(1)),
            &mut output,
        )
        .map_err(|error| format!("extract package file {}: {error}", target.display()))?;
        if copied != entry.size {
            return Err(format!(
                "package entry size mismatch for {}: expected {}, extracted {copied}",
                target.display(),
                entry.size
            ));
        }
        output
            .sync_all()
            .map_err(|error| format!("sync package file {}: {error}", target.display()))?;
    }
    Ok(())
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|error| format!("read {}: {error}", path.display()))?;
    sha256_reader(&mut file).map_err(|error| format!("hash {}: {error}", path.display()))
}

fn sha256_reader(reader: &mut impl Read) -> io::Result<String> {
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; HASH_BUFFER_BYTES];
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

fn require_gwp_extension(path: &Path) -> Result<(), String> {
    if !path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("gwp"))
    {
        return Err(format!(
            "package path must use the .gwp extension: {}",
            path.display()
        ));
    }
    Ok(())
}

fn normalize_sha256(value: &str) -> Result<String, String> {
    if value.len() != 64 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("SHA-256 must contain exactly 64 hexadecimal characters".to_string());
    }
    Ok(value.to_ascii_lowercase())
}

fn create_staging_directory(parent: &Path) -> Result<PathBuf, String> {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    for attempt in 0..8_u8 {
        let path = parent.join(format!(
            ".gwtore-install-{}-{timestamp}-{attempt}",
            std::process::id()
        ));
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(format!("create package staging directory: {error}"));
            }
        }
    }
    Err("could not create a unique package staging directory".to_string())
}

fn create_temporary_validation_directory() -> Result<PathBuf, String> {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    for attempt in 0..8_u8 {
        let path = std::env::temp_dir().join(format!(
            "gwtore-validate-{}-{timestamp}-{attempt}",
            std::process::id()
        ));
        match fs::DirBuilder::new().mode(0o700).create(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("create package validation directory: {error}")),
        }
    }
    Err("could not create a unique package validation directory".to_string())
}

fn installed_packages_root() -> Result<PathBuf, String> {
    Ok(user_data_home()?.join("gwtore").join("wallpapers"))
}

fn active_selection_path() -> Result<PathBuf, String> {
    Ok(user_config_home()?.join("gwtore").join("active-wallpaper"))
}

fn active_wallpaper_id() -> Result<Option<String>, String> {
    let path = active_selection_path()?;
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("inspect active wallpaper selection: {error}")),
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() || metadata.len() > 129 {
        return Err("active wallpaper selection must be a small regular file".to_string());
    }
    let value = fs::read_to_string(&path)
        .map_err(|error| format!("read active wallpaper selection: {error}"))?;
    let id = value.trim().to_string();
    package::validate_id(&id)?;
    Ok(Some(id))
}

fn write_active_id(id: &str) -> Result<(), String> {
    let path = active_selection_path()?;
    let parent = path
        .parent()
        .ok_or_else(|| "active wallpaper selection has no parent directory".to_string())?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("create gwtore configuration directory: {error}"))?;
    secure_directory(parent)?;
    let temporary = parent.join(format!(".active-wallpaper-{}-{id}.tmp", std::process::id()));
    let result = (|| -> Result<(), String> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temporary)
            .map_err(|error| format!("create active selection: {error}"))?;
        writeln!(file, "{id}").map_err(|error| format!("write active selection: {error}"))?;
        file.sync_all()
            .map_err(|error| format!("sync active selection: {error}"))?;
        fs::rename(&temporary, &path).map_err(|error| format!("save active selection: {error}"))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

fn clear_active_id() -> Result<(), String> {
    let path = active_selection_path()?;
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("clear active wallpaper selection: {error}")),
    }
}

fn user_data_home() -> Result<PathBuf, String> {
    xdg_home("XDG_DATA_HOME", ".local/share")
}

fn user_config_home() -> Result<PathBuf, String> {
    xdg_home("XDG_CONFIG_HOME", ".config")
}

fn xdg_home(variable: &str, default_suffix: &str) -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os(variable) {
        let path = PathBuf::from(path);
        if !path.is_absolute() {
            return Err(format!("{variable} must be an absolute path"));
        }
        return Ok(path);
    }
    let home = std::env::var_os("HOME").ok_or_else(|| format!("HOME and {variable} are unset"))?;
    Ok(PathBuf::from(home).join(default_suffix))
}

fn secure_directory(path: &Path) -> Result<(), String> {
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
        .map_err(|error| format!("secure directory {}: {error}", path.display()))
}

fn output_parent(path: &Path) -> &Path {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

#[cfg(test)]
mod tests {
    use super::validate_package;
    use std::fs::{self, File};
    use std::io::Write;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};
    use zip::write::{SimpleFileOptions, ZipWriter};
    use zip::CompressionMethod;

    #[test]
    fn validates_a_package_without_installing_it() {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "gwtore-archive-test-{}-{timestamp}",
            std::process::id()
        ));
        fs::create_dir(&directory).unwrap();
        let package_path = directory.join("test.gwp");
        let package_file = File::create(&package_path).unwrap();
        let mut archive = ZipWriter::new(package_file);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        archive.start_file("manifest.json", options).unwrap();
        archive
            .write_all(
                br#"{"schema_version":1,"id":"org.example.test-game","name":"Test Game","version":"1.0.0","entry":"index.html"}"#,
            )
            .unwrap();
        archive.start_file("index.html", options).unwrap();
        archive.write_all(b"<!doctype html>").unwrap();
        archive.finish().unwrap();

        let report = validate_package(&package_path, None).unwrap();
        assert_eq!(report.manifest.id, "org.example.test-game");
        assert_eq!(report.manifest.name, "Test Game");
        assert_eq!(report.path, PathBuf::from(&package_path));
        assert!(validate_package(&package_path, Some(&"0".repeat(64))).is_err());
        assert!(package_path.is_file());

        fs::remove_dir_all(directory).unwrap();
    }
}

use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const DEFAULT_CATALOG_URL: &str =
    "https://raw.githubusercontent.com/JustPirate/GWtore/main/registry/catalog.json";
const MAX_CATALOG_BYTES: u64 = 4 * 1024 * 1024;
const MAX_CATALOG_ENTRIES: usize = 5_000;
const MAX_PACKAGE_BYTES: u64 = 128 * 1024 * 1024;
const REGISTRY_REPO: &str = "JustPirate/GWtore";

#[derive(Clone, Debug)]
struct CatalogEntry {
    id: String,
    name: String,
    version: String,
    description: String,
    tags: Vec<String>,
    download_url: String,
    sha256: String,
    preview_url: Option<String>,
    source_url: Option<String>,
}

#[derive(Clone, Debug)]
pub struct StoreGame {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub tags: Vec<String>,
    pub sha256: String,
    pub preview_url: Option<String>,
    pub source_url: Option<String>,
    pub installed_version: Option<String>,
    pub built_in: bool,
}

impl StoreGame {
    pub fn status(&self) -> &'static str {
        match self.installed_version.as_deref() {
            Some(version) if version == self.version => "installed",
            Some(_) => "update available",
            None => "available",
        }
    }
}

pub fn default_catalog_source() -> String {
    std::env::var("GWTore_CATALOG_URL").unwrap_or_else(|_| DEFAULT_CATALOG_URL.to_string())
}

pub fn catalog_games(source: &str) -> Result<Vec<StoreGame>, String> {
    load_catalog(source)?
        .into_iter()
        .map(|entry| {
            let installed = crate::archive::installed_manifest(&entry.id)?;
            Ok(StoreGame {
                id: entry.id,
                name: entry.name,
                version: entry.version,
                description: entry.description,
                tags: entry.tags,
                sha256: entry.sha256,
                preview_url: entry.preview_url,
                source_url: entry.source_url,
                installed_version: installed.map(|manifest| manifest.version),
                built_in: false,
            })
        })
        .collect()
}

pub fn built_in_game() -> Result<StoreGame, String> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("wallpapers/flappy");
    let source = crate::package::validate_project(&path)?;
    Ok(StoreGame {
        id: source.manifest.id,
        name: source.manifest.name,
        version: source.manifest.version.clone(),
        description: "The bundled Flappy Bird wallpaper game.".into(),
        tags: vec!["built-in".into(), "arcade".into()],
        sha256: String::new(),
        preview_url: None,
        source_url: None,
        installed_version: Some(source.manifest.version),
        built_in: true,
    })
}

pub fn matches_query(game: &StoreGame, query: &str) -> bool {
    matches_fields(&game.id, &game.name, &game.description, &game.tags, query)
}

fn matches_fields(id: &str, name: &str, description: &str, tags: &[String], query: &str) -> bool {
    let query = query.trim().to_ascii_lowercase();
    query.is_empty()
        || name.to_ascii_lowercase().contains(&query)
        || id.to_ascii_lowercase().contains(&query)
        || description.to_ascii_lowercase().contains(&query)
        || tags
            .iter()
            .any(|tag| tag.to_ascii_lowercase().contains(&query))
}

pub fn install_catalog_game(source: &str, id: &str) -> Result<String, String> {
    install_game(source, id, false)
}

pub fn update_catalog_game(source: &str, id: &str) -> Result<String, String> {
    install_game(source, id, true)
}

pub fn open_preview(source: &str, id: &str) -> Result<String, String> {
    preview_game(source, id)
}

pub fn open_source(source: &str, id: &str) -> Result<String, String> {
    let entry = find_game(source, id)?;
    let url = entry
        .source_url
        .ok_or_else(|| format!("{} has no source URL in the catalog", entry.name))?;
    Command::new("xdg-open")
        .arg(&url)
        .spawn()
        .map_err(|error| format!("open source with xdg-open: {error}"))?;
    Ok(format!("opened {} source: {url}", entry.name))
}

pub fn submit_release(source_url: &str) -> Result<String, String> {
    submit_game(source_url)
}

pub fn run_command(args: &[String]) -> Result<String, String> {
    let Some(action) = args.first().map(String::as_str) else {
        return Err(store_usage());
    };
    let mut catalog_source = default_catalog_source();
    let mut positional = Vec::new();
    let mut index = 1;
    while index < args.len() {
        if args[index] == "--catalog" {
            if index + 1 >= args.len() {
                return Err(
                    "--catalog must be followed by an HTTPS URL or local catalog path".into(),
                );
            }
            catalog_source = args[index + 1].clone();
            index += 2;
        } else if args[index].starts_with('-') {
            return Err(format!(
                "unknown Store option '{}'; use --catalog",
                args[index]
            ));
        } else {
            positional.push(args[index].as_str());
            index += 1;
        }
    }

    match action {
        "list" if positional.is_empty() => list_games(&catalog_source),
        "search" if positional.len() == 1 => search_games(&catalog_source, positional[0]),
        "show" if positional.len() == 1 => show_game(&catalog_source, positional[0]),
        "preview" if positional.len() == 1 => preview_game(&catalog_source, positional[0]),
        "install" if positional.len() == 1 => install_game(&catalog_source, positional[0], false),
        "update" if positional.len() == 1 => install_game(&catalog_source, positional[0], true),
        "submit" if positional.len() == 1 => submit_game(positional[0]),
        "verify" if positional.is_empty() => verify_catalog(&catalog_source),
        _ => Err(store_usage()),
    }
}

fn store_usage() -> String {
    "usage: gwtorectl store <list | search <text> | show <id> | preview <id> | install <id> | update <id> | submit <GitHub-repo-or-release-URL> | verify> [--catalog <URL-or-path>]".into()
}

fn list_games(source: &str) -> Result<String, String> {
    let entries = load_catalog(source)?;
    if entries.is_empty() {
        return Ok("The Store catalog is empty.".into());
    }
    format_entries(&entries)
}

fn search_games(source: &str, query: &str) -> Result<String, String> {
    let query = query.trim().to_ascii_lowercase();
    if query.is_empty() {
        return Err("search text cannot be empty".into());
    }
    let entries = load_catalog(source)?;
    let matches: Vec<_> = entries
        .into_iter()
        .filter(|entry| {
            matches_fields(
                &entry.id,
                &entry.name,
                &entry.description,
                &entry.tags,
                &query,
            )
        })
        .collect();
    if matches.is_empty() {
        Ok(format!("No Store games matched '{query}'."))
    } else {
        format_entries(&matches)
    }
}

fn show_game(source: &str, id: &str) -> Result<String, String> {
    let entry = find_game(source, id)?;
    let installed = crate::archive::installed_manifest(id)?;
    let mut lines = vec![
        format!("{} ({})", entry.name, entry.id),
        format!("Version: {}", entry.version),
        format!("Description: {}", entry.description),
        format!(
            "Tags: {}",
            if entry.tags.is_empty() {
                "(none)".to_string()
            } else {
                entry.tags.join(", ")
            }
        ),
        format!(
            "Status: {}",
            installed_status(installed.as_ref(), &entry.version)
        ),
    ];
    if let Some(url) = entry.preview_url {
        lines.push(format!("Preview: {url}"));
    }
    if let Some(url) = entry.source_url {
        lines.push(format!("Source: {url}"));
    }
    lines.push(format!("Package SHA-256: {}", entry.sha256));
    lines.push("Install with: gwtorectl store install ".to_string() + id);
    Ok(lines.join("\n"))
}

fn preview_game(source: &str, id: &str) -> Result<String, String> {
    let entry = find_game(source, id)?;
    let url = entry
        .preview_url
        .ok_or_else(|| format!("{} has no preview URL in the catalog", entry.name))?;
    Command::new("xdg-open")
        .arg(&url)
        .spawn()
        .map_err(|error| format!("open preview with xdg-open: {error}"))?;
    Ok(format!("opened {} preview: {url}", entry.name))
}

fn install_game(source: &str, id: &str, update: bool) -> Result<String, String> {
    crate::daemon::ensure_stopped()?;
    let entry = find_game(source, id)?;
    let installed = crate::archive::installed_manifest(id)?;
    match (update, installed.as_ref()) {
        (false, Some(current)) => {
            return Err(if current.version == entry.version {
                format!("{} {} is already installed", entry.name, entry.version)
            } else {
                format!(
                    "{} {} is installed; use `gwtorectl store update {id}` to update it",
                    entry.name, current.version
                )
            });
        }
        (true, None) => {
            return Err(format!(
                "{} is not installed; use install first",
                entry.name
            ))
        }
        _ => {}
    }

    let temporary = create_download_directory()?;
    let package_path = temporary.join("store-download.gwp");
    let result = (|| {
        download_package(&entry.download_url, &package_path)?;
        validate_catalog_package(&entry, &package_path)?;
        let report = if update {
            crate::archive::update_package(&package_path, Some(&entry.sha256))?
        } else {
            crate::archive::install_package(&package_path, Some(&entry.sha256))?
        };
        Ok(format!(
            "{} {} {} at {}\nRun `gwtorectl use {}` to select it for the next daemon start.",
            if update { "updated" } else { "installed" },
            report.manifest.name,
            report.manifest.version,
            report.path.display(),
            report.manifest.id
        ))
    })();
    let _ = fs::remove_dir_all(&temporary);
    result
}

fn submit_game(source_url: &str) -> Result<String, String> {
    let (repository_url, package_url) = resolve_github_package(source_url)?;
    let temporary = create_download_directory()?;
    let package_path = temporary.join("submission.gwp");
    let validated = (|| {
        download_package(&package_url, &package_path)?;
        crate::archive::validate_package(&package_path, None)
    })();
    let cleanup = fs::remove_dir_all(&temporary)
        .map_err(|error| format!("remove submission validation directory: {error}"));
    let report = match (validated, cleanup) {
        (Ok(report), Ok(())) => report,
        (Err(error), _) => return Err(error),
        (Ok(_), Err(error)) => return Err(error),
    };

    let title = format!(
        "[Store submission] {} {}",
        report.manifest.name, report.manifest.version
    );
    let body = format!(
        "## Validated wallpaper submission\n\n- **ID:** `{}`\n- **Name:** {}\n- **Version:** {}\n- **Repository:** {}\n- **Package:** {}\n- **SHA-256:** `{}`\n\nThe package passed local archive and manifest validation. Please review the source and package before adding it to `registry/catalog.json`.",
        report.manifest.id,
        report.manifest.name,
        report.manifest.version,
        repository_url,
        package_url,
        report.sha256,
    );
    let output = Command::new("gh")
        .args([
            "issue",
            "create",
            "--repo",
            REGISTRY_REPO,
            "--title",
            &title,
            "--body",
            &body,
        ])
        .output()
        .map_err(|error| format!("start GitHub CLI to submit for registry review: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "GitHub submission failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(format!(
        "validated {} {} ({}) and submitted it for registry review:\n{}",
        report.manifest.name,
        report.manifest.version,
        report.manifest.id,
        String::from_utf8_lossy(&output.stdout).trim()
    ))
}

fn resolve_github_package(input: &str) -> Result<(String, String), String> {
    let path = input.strip_prefix("https://github.com/").ok_or_else(|| {
        "submission URL must be an HTTPS GitHub repository or release URL".to_string()
    })?;
    if input
        .bytes()
        .any(|byte| byte.is_ascii_control() || byte.is_ascii_whitespace())
        || input.contains(['?', '#', '@'])
    {
        return Err("submission URL contains unsupported characters".into());
    }
    let segments: Vec<_> = path.split('/').collect();
    if segments.len() < 2
        || !valid_github_segment(segments[0])
        || !valid_github_segment(segments[1].trim_end_matches(".git"))
    {
        return Err("submission URL must identify a GitHub repository".into());
    }
    let owner = segments[0];
    let repo = segments[1].trim_end_matches(".git");
    let repository_url = format!("https://github.com/{owner}/{repo}");
    let package_url = match segments.as_slice() {
        [_, _, "releases", "download", tag, asset @ ..]
            if valid_github_segment(tag) && !asset.is_empty() =>
        {
            if !asset.iter().all(|part| valid_github_segment(part))
                || !asset
                    .last()
                    .is_some_and(|name| name.to_ascii_lowercase().ends_with(".gwp"))
            {
                return Err("GitHub release asset URL must point to a .gwp package".into());
            }
            input.to_string()
        }
        [_, _, "releases", "tag", tag] if valid_github_segment(tag) => {
            find_release_package(owner, repo, &format!("tags/{tag}"))?
        }
        [_, _] | [_, _, ""] => find_release_package(owner, repo, "latest")?,
        _ => return Err("use a GitHub repository, release page, or .gwp release asset URL".into()),
    };
    validate_https_url(&package_url, "GitHub release package URL")?;
    Ok((repository_url, package_url))
}

fn valid_github_segment(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

fn find_release_package(owner: &str, repo: &str, release: &str) -> Result<String, String> {
    let api_url = format!("https://api.github.com/repos/{owner}/{repo}/releases/{release}");
    let output = Command::new("curl")
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--max-redirs",
            "3",
            "--connect-timeout",
            "10",
            "--max-time",
            "30",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--header",
            "Accept: application/vnd.github+json",
            "--header",
            "X-GitHub-Api-Version: 2022-11-28",
            "--header",
            "User-Agent: gwtore",
            &api_url,
        ])
        .output()
        .map_err(|error| format!("start curl to resolve GitHub release: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "resolve GitHub release failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    if output.stdout.len() as u64 > MAX_CATALOG_BYTES {
        return Err("GitHub release response is too large".into());
    }
    let value: Value = serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("parse GitHub release response: {error}"))?;
    let assets = value
        .get("assets")
        .and_then(Value::as_array)
        .ok_or_else(|| "GitHub release response has no asset list".to_string())?;
    let packages: Vec<_> = assets
        .iter()
        .filter(|asset| {
            asset
                .get("name")
                .and_then(Value::as_str)
                .is_some_and(|name| name.to_ascii_lowercase().ends_with(".gwp"))
        })
        .filter_map(|asset| asset.get("browser_download_url").and_then(Value::as_str))
        .collect();
    match packages.as_slice() {
        [url] if url.starts_with("https://github.com/") => Ok((*url).to_string()),
        [url] => Err(format!("GitHub returned a non-GitHub release URL: {url}")),
        [] => Err("GitHub release has no .gwp package asset".into()),
        _ => Err("GitHub release has multiple .gwp assets; submit a direct asset URL".into()),
    }
}

fn validate_catalog_package(entry: &CatalogEntry, path: &Path) -> Result<(), String> {
    let report = crate::archive::validate_package(path, Some(&entry.sha256))?;
    if report.manifest.id != entry.id
        || report.manifest.name != entry.name
        || report.manifest.version != entry.version
    {
        return Err(format!(
            "catalog metadata for {} does not match the package manifest",
            entry.id
        ));
    }
    Ok(())
}

fn verify_catalog(source: &str) -> Result<String, String> {
    let entries = load_catalog(source)?;
    for entry in &entries {
        let temporary = create_download_directory()?;
        let package_path = temporary.join("catalog-check.gwp");
        let result = (|| {
            download_package(&entry.download_url, &package_path)?;
            validate_catalog_package(entry, &package_path)
        })();
        let cleanup = fs::remove_dir_all(&temporary)
            .map_err(|error| format!("remove catalog validation directory: {error}"));
        match (result, cleanup) {
            (Ok(()), Ok(())) => {}
            (Err(error), _) => return Err(error),
            (Ok(()), Err(error)) => return Err(error),
        }
    }
    Ok(format!(
        "validated Store catalog with {} entr{}",
        entries.len(),
        if entries.len() == 1 { "y" } else { "ies" }
    ))
}

fn find_game(source: &str, id: &str) -> Result<CatalogEntry, String> {
    load_catalog(source)?
        .into_iter()
        .find(|entry| entry.id == id)
        .ok_or_else(|| format!("{} is not listed in the Store catalog", id))
}

fn format_entries(entries: &[CatalogEntry]) -> Result<String, String> {
    let mut lines = Vec::with_capacity(entries.len() + 1);
    lines.push(format!("Store games ({}):", entries.len()));
    for entry in entries {
        let installed = crate::archive::installed_manifest(&entry.id)?;
        lines.push(format!(
            "{}  {}  {}  [{}]",
            entry.id,
            entry.name,
            entry.version,
            installed_status(installed.as_ref(), &entry.version)
        ));
    }
    Ok(lines.join("\n"))
}

fn installed_status(
    installed: Option<&crate::package::Manifest>,
    catalog_version: &str,
) -> &'static str {
    match installed {
        Some(manifest) if manifest.version == catalog_version => "installed",
        Some(_) => "update available",
        None => "available",
    }
}

fn load_catalog(source: &str) -> Result<Vec<CatalogEntry>, String> {
    let bytes = if source.starts_with("https://") {
        fetch_catalog(source)?
    } else {
        read_local_catalog(Path::new(source))?
    };
    parse_catalog(&bytes)
}

fn read_local_catalog(path: &Path) -> Result<Vec<u8>, String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("inspect Store catalog {}: {error}", path.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err("Store catalog must be a regular file, not a symlink".into());
    }
    if metadata.len() > MAX_CATALOG_BYTES {
        return Err(format!("Store catalog exceeds {MAX_CATALOG_BYTES} bytes"));
    }
    fs::read(path).map_err(|error| format!("read Store catalog {}: {error}", path.display()))
}

fn fetch_catalog(url: &str) -> Result<Vec<u8>, String> {
    validate_https_url(url, "catalog URL")?;
    let max_bytes = MAX_CATALOG_BYTES.to_string();
    let output = Command::new("curl")
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--max-redirs",
            "5",
            "--connect-timeout",
            "10",
            "--max-time",
            "30",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-filesize",
            max_bytes.as_str(),
            "--output",
            "-",
            url,
        ])
        .output()
        .map_err(|error| format!("start curl to fetch Store catalog: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "fetch Store catalog failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    if output.stdout.len() as u64 > MAX_CATALOG_BYTES {
        return Err(format!("Store catalog exceeds {MAX_CATALOG_BYTES} bytes"));
    }
    Ok(output.stdout)
}

fn parse_catalog(bytes: &[u8]) -> Result<Vec<CatalogEntry>, String> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|error| format!("parse Store catalog JSON: {error}"))?;
    if value.get("schema_version").and_then(Value::as_u64) != Some(1) {
        return Err("Store catalog schema_version must be 1".into());
    }
    let entries = value
        .get("wallpapers")
        .and_then(Value::as_array)
        .ok_or_else(|| "Store catalog wallpapers must be an array".to_string())?;
    if entries.len() > MAX_CATALOG_ENTRIES {
        return Err(format!(
            "Store catalog contains more than {MAX_CATALOG_ENTRIES} games"
        ));
    }

    let mut parsed = Vec::with_capacity(entries.len());
    let mut ids = HashSet::with_capacity(entries.len());
    for (index, entry) in entries.iter().enumerate() {
        let entry = parse_entry(entry, index)?;
        if !ids.insert(entry.id.clone()) {
            return Err(format!("Store catalog contains duplicate ID {}", entry.id));
        }
        parsed.push(entry);
    }
    parsed.sort_by(|left, right| {
        left.name
            .to_ascii_lowercase()
            .cmp(&right.name.to_ascii_lowercase())
    });
    Ok(parsed)
}

fn parse_entry(value: &Value, index: usize) -> Result<CatalogEntry, String> {
    let field = |name| {
        value
            .get(name)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .ok_or_else(|| format!("catalog wallpaper {index}.{name} must be a non-empty string"))
    };
    let id = field("id")?.to_string();
    crate::package::validate_id(&id)
        .map_err(|error| format!("catalog wallpaper {index} has invalid ID: {error}"))?;
    let name = field("name")?.to_string();
    if name.len() > 100 {
        return Err(format!("catalog wallpaper {index}.name exceeds 100 bytes"));
    }
    let version = field("version")?.to_string();
    crate::package::validate_version(&version)
        .map_err(|error| format!("catalog wallpaper {index} has invalid version: {error}"))?;
    let description = value
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_string();
    if description.len() > 2_000 {
        return Err(format!(
            "catalog wallpaper {index}.description exceeds 2000 bytes"
        ));
    }
    let tags = match value.get("tags") {
        Some(Value::Array(tags)) => tags
            .iter()
            .map(|tag| {
                tag.as_str()
                    .map(str::trim)
                    .filter(|tag| !tag.is_empty() && tag.len() <= 40)
                    .map(str::to_string)
                    .ok_or_else(|| format!("catalog wallpaper {index} has an invalid tag"))
            })
            .collect::<Result<Vec<_>, _>>()?,
        Some(_) => return Err(format!("catalog wallpaper {index}.tags must be an array")),
        None => Vec::new(),
    };
    let download_url = field("download_url")?.to_string();
    validate_https_url(&download_url, "package download URL")?;
    let sha256 = field("sha256")?.to_ascii_lowercase();
    if sha256.len() != 64 || !sha256.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(format!(
            "catalog wallpaper {index}.sha256 must be 64 hexadecimal characters"
        ));
    }
    let preview_url = optional_https_url(value, "preview_url", index)?;
    let source_url = optional_https_url(value, "source_url", index)?;

    Ok(CatalogEntry {
        id,
        name,
        version,
        description,
        tags,
        download_url,
        sha256,
        preview_url,
        source_url,
    })
}

fn optional_https_url(value: &Value, field: &str, index: usize) -> Result<Option<String>, String> {
    match value.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(url)) if url.trim().is_empty() => Ok(None),
        Some(Value::String(url)) => {
            let url = url.trim().to_string();
            validate_https_url(&url, field)?;
            Ok(Some(url))
        }
        Some(_) => Err(format!(
            "catalog wallpaper {index}.{field} must be a string"
        )),
    }
}

fn validate_https_url(url: &str, label: &str) -> Result<(), String> {
    let Some(authority_and_path) = url.strip_prefix("https://") else {
        return Err(format!("{label} must use HTTPS"));
    };
    let authority = authority_and_path
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    if authority.is_empty()
        || authority.contains('@')
        || authority.starts_with('.')
        || authority.ends_with('.')
        || url
            .bytes()
            .any(|byte| byte.is_ascii_control() || byte.is_ascii_whitespace())
    {
        return Err(format!("{label} is not a valid HTTPS URL"));
    }
    Ok(())
}

fn create_download_directory() -> Result<PathBuf, String> {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    for attempt in 0..8_u8 {
        let path = std::env::temp_dir().join(format!(
            "gwtore-store-{}-{timestamp}-{attempt}",
            std::process::id()
        ));
        match fs::DirBuilder::new().mode(0o700).create(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("create Store download directory: {error}")),
        }
    }
    Err("could not create a unique Store download directory".into())
}

fn download_package(url: &str, destination: &Path) -> Result<(), String> {
    validate_https_url(url, "package download URL")?;
    let max_bytes = MAX_PACKAGE_BYTES.to_string();
    let output = Command::new("curl")
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--max-redirs",
            "5",
            "--connect-timeout",
            "10",
            "--max-time",
            "120",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-filesize",
            max_bytes.as_str(),
            "--output",
        ])
        .arg(destination)
        .arg(url)
        .output()
        .map_err(|error| format!("start curl to download package: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "download package failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let metadata = fs::symlink_metadata(destination)
        .map_err(|error| format!("inspect downloaded package: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err("downloaded package is not a regular file".into());
    }
    if metadata.len() == 0 || metadata.len() > MAX_PACKAGE_BYTES {
        return Err(format!(
            "downloaded package size must be between 1 byte and {MAX_PACKAGE_BYTES} bytes"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        built_in_game, matches_query, resolve_github_package, valid_github_segment, StoreGame,
    };

    fn game() -> StoreGame {
        StoreGame {
            id: "org.example.daybreak".into(),
            name: "Daybreak Courier".into(),
            version: "1.2.0".into(),
            description: "A quiet delivery game".into(),
            tags: vec!["canvas".into(), "relaxing".into()],
            sha256: "a".repeat(64),
            preview_url: None,
            source_url: None,
            installed_version: None,
            built_in: false,
        }
    }

    #[test]
    fn validates_github_repository_segments() {
        assert!(valid_github_segment("some-project"));
        assert!(!valid_github_segment(".."));
        assert!(!valid_github_segment("with/slash"));
        assert!(!valid_github_segment("with space"));
    }

    #[test]
    fn accepts_direct_gwp_release_asset_url() {
        let input = "https://github.com/owner/game/releases/download/v1.0.0/game.gwp";
        let (repository, package) = resolve_github_package(input).unwrap();
        assert_eq!(repository, "https://github.com/owner/game");
        assert_eq!(package, input);
    }

    #[test]
    fn rejects_non_github_or_non_package_urls() {
        assert!(resolve_github_package("https://example.com/owner/game").is_err());
        assert!(resolve_github_package(
            "https://github.com/owner/game/releases/download/v1/game.zip"
        )
        .is_err());
    }

    #[test]
    fn store_search_matches_name_id_description_and_tags() {
        let game = game();
        for query in ["daybreak", "org.example", "delivery", "CANVAS"] {
            assert!(matches_query(&game, query), "query {query} should match");
        }
        assert!(!matches_query(&game, "not-listed"));
        assert!(matches_query(&game, "  "));
    }

    #[test]
    fn store_status_distinguishes_installed_and_update_available() {
        let mut game = game();
        assert_eq!(game.status(), "available");
        game.installed_version = Some("1.2.0".into());
        assert_eq!(game.status(), "installed");
        game.installed_version = Some("1.0.0".into());
        assert_eq!(game.status(), "update available");
    }

    #[test]
    fn bundled_flappy_is_available_as_an_installed_store_game() {
        let game = built_in_game().unwrap();
        assert!(game.built_in);
        assert_eq!(game.id, "com.example.flappy-desktop");
        assert_eq!(game.status(), "installed");
    }
}

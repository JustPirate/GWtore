use std::fs;
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub entry: String,
}

#[derive(Clone, Debug)]
pub struct RuntimeSource {
    pub root: PathBuf,
    pub manifest: Manifest,
}

pub fn runtime_source() -> Result<RuntimeSource, String> {
    if let Some(root) = std::env::var_os("GWTore_WALLPAPER_DIR") {
        return validate_project(&PathBuf::from(root));
    }
    if let Some(source) = crate::archive::selected_source()? {
        return Ok(source);
    }
    let builtin = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("wallpapers/flappy");
    validate_project(&builtin)
}

pub fn validate_project(path: &Path) -> Result<RuntimeSource, String> {
    let root = path
        .canonicalize()
        .map_err(|error| format!("resolve wallpaper project {}: {error}", path.display()))?;
    if !root.is_dir() {
        return Err(format!(
            "{} is not a wallpaper project directory",
            root.display()
        ));
    }
    let manifest_path = root.join("manifest.json");
    let metadata = fs::symlink_metadata(&manifest_path)
        .map_err(|error| format!("read {}: {error}", manifest_path.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err("manifest.json must be a regular file, not a symlink".to_string());
    }
    if metadata.len() > 64 * 1024 {
        return Err("manifest.json exceeds the 64 KiB limit".to_string());
    }
    let contents = fs::read(&manifest_path)
        .map_err(|error| format!("read {}: {error}", manifest_path.display()))?;
    let value: serde_json::Value = serde_json::from_slice(&contents)
        .map_err(|error| format!("parse manifest.json: {error}"))?;

    let schema_version = value
        .get("schema_version")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| "manifest.schema_version must be an integer".to_string())?;
    if schema_version != 1 {
        return Err(format!(
            "unsupported manifest schema version {schema_version}"
        ));
    }
    let id = required_string(&value, "id")?.to_string();
    validate_id(&id)?;
    let name = required_string(&value, "name")?.trim().to_string();
    if name.is_empty() || name.len() > 100 {
        return Err("manifest.name must contain 1 to 100 bytes".to_string());
    }
    let version = required_string(&value, "version")?.to_string();
    validate_version(&version)?;
    let entry = required_string(&value, "entry")?.to_string();
    let entry_path =
        validate_relative_path(&entry).map_err(|error| format!("manifest.entry {error}"))?;
    let extension = entry_path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("");
    if !extension.eq_ignore_ascii_case("html") && !extension.eq_ignore_ascii_case("htm") {
        return Err("manifest.entry must point to an HTML file".to_string());
    }
    let entry_path = root.join(entry_path);
    let entry_metadata = fs::symlink_metadata(&entry_path)
        .map_err(|error| format!("manifest entry {}: {error}", entry_path.display()))?;
    if entry_metadata.file_type().is_symlink() || !entry_metadata.is_file() {
        return Err("manifest.entry must point to a regular file, not a symlink".to_string());
    }
    let canonical_entry = entry_path
        .canonicalize()
        .map_err(|error| format!("resolve manifest.entry: {error}"))?;
    if !canonical_entry.starts_with(&root) {
        return Err("manifest.entry resolves outside the wallpaper directory".to_string());
    }
    if let Some(network) = value
        .get("permissions")
        .and_then(|permissions| permissions.get("network"))
        .and_then(serde_json::Value::as_bool)
    {
        if network {
            return Err(
                "network permission is not supported; bundle all game resources locally"
                    .to_string(),
            );
        }
    }

    Ok(RuntimeSource {
        root,
        manifest: Manifest {
            id,
            name,
            version,
            entry,
        },
    })
}

pub fn validate_id(id: &str) -> Result<(), String> {
    if id.len() > 128 {
        return Err("wallpaper IDs must be at most 128 bytes".to_string());
    }
    let segments: Vec<&str> = id.split('.').collect();
    if segments.len() < 2
        || segments.iter().any(|segment| {
            segment.is_empty()
                || !segment.as_bytes()[0].is_ascii_lowercase()
                || !segment
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
                || !segment
                    .as_bytes()
                    .last()
                    .is_some_and(u8::is_ascii_alphanumeric)
        })
    {
        return Err(
            "wallpaper ID must be lowercase reverse-domain text, such as org.example.game"
                .to_string(),
        );
    }
    Ok(())
}

pub fn validate_version(version: &str) -> Result<(), String> {
    let parts: Vec<&str> = version.split('.').collect();
    if version.len() > 64
        || parts.len() != 3
        || parts
            .iter()
            .any(|part| part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return Err("manifest.version must use numeric major.minor.patch form".to_string());
    }
    Ok(())
}

fn required_string<'a>(value: &'a serde_json::Value, key: &str) -> Result<&'a str, String> {
    value
        .get(key)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| format!("manifest.{key} must be a string"))
}

pub(crate) fn validate_relative_path(value: &str) -> Result<PathBuf, String> {
    if value.is_empty()
        || value.len() > 4096
        || !value.is_ascii()
        || value.contains('\\')
        || value.contains(':')
        || value
            .bytes()
            .any(|byte| !(byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte)))
    {
        return Err("must be a relative URL-safe path".to_string());
    }
    let path = Path::new(value);
    if value
        .split('/')
        .any(|component| component.is_empty() || component == "." || component == "..")
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err("cannot contain traversal or absolute path components".to_string());
    }
    Ok(path.to_path_buf())
}

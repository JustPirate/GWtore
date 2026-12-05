use serde_json::Value;
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Component, Path, PathBuf};
use webkit2gtk::{SecurityManagerExt, URISchemeRequestExt, URISchemeResponseExt, WebContextExt};

pub const WALLPAPER_ID: &str = "com.example.flappy-desktop";
pub const ENTRY_URI: &str = "wallpaper://com.example.flappy-desktop/index.html";
pub const MAX_STORAGE_BYTES: usize = 1024 * 1024;
const MAX_ASSET_BYTES: u64 = 32 * 1024 * 1024;

pub const CONTENT_SECURITY_POLICY: &str = concat!(
    "default-src 'self' wallpaper:; ",
    "script-src 'self' wallpaper: 'unsafe-inline' 'wasm-unsafe-eval'; ",
    "style-src 'self' wallpaper: 'unsafe-inline'; ",
    "img-src 'self' wallpaper: data: blob:; ",
    "media-src 'self' wallpaper: blob:; ",
    "font-src 'self' wallpaper: data:; ",
    "connect-src 'self' wallpaper:; ",
    "object-src 'none'; ",
    "frame-src 'none'; ",
    "worker-src 'self' wallpaper: blob:; ",
    "manifest-src 'self' wallpaper:; ",
    "base-uri 'none'; ",
    "form-action 'none'"
);

pub const BRIDGE_SCRIPT: &str = r#"(() => {
  if (window.Wallpaper) return;
  let state = "ambient";
  let config = Object.freeze({});
  let muted = true;
  let nextStorageId = 1;
  const stateListeners = new Set();
  const visibilityListeners = new Set();
  const configListeners = new Set();
  const muteListeners = new Set();
  const pendingStorage = new Map();
  const maxStorageBytes = 1024 * 1024;
  const encoder = new TextEncoder();
  let activePlayTargetCleanup = null;

  function subscribe(listeners, callback, initialValue) {
    if (typeof callback !== "function") throw new TypeError("callback must be a function");
    listeners.add(callback);
    if (initialValue !== undefined) callback(initialValue);
    return () => listeners.delete(callback);
  }

  function notify(listeners, ...args) {
    for (const callback of [...listeners]) {
      try { callback(...args); } catch (error) { console.error("Wallpaper callback failed", error); }
    }
  }

  function post(message) {
    window.webkit?.messageHandlers?.gwtore?.postMessage(JSON.stringify(message));
  }

  function storageKey(key) {
    if (typeof key !== "string" || encoder.encode(key).length > 512) {
      throw new TypeError("storage keys must be strings of at most 512 bytes");
    }
    return key;
  }

  function storageRequest(operation, key, value) {
    return new Promise((resolve, reject) => {
      const id = nextStorageId++;
      pendingStorage.set(id, { resolve, reject });
      post({ type: "storage", id, operation, key, value });
    });
  }

  const storage = Object.freeze({
    get(key) { return storageRequest("get", key); },
    set(key, value) { return storageRequest("set", key, value); },
    remove(key) { return storageRequest("remove", key); },
    clear() { return storageRequest("clear"); }
  });

  function registerPlayTarget(element) {
    if (!(element instanceof Element)) throw new TypeError("play target must be a DOM element");
    if (activePlayTargetCleanup) activePlayTargetCleanup();
    let closed = false;
    const update = () => {
      if (closed) return;
      const rect = element.getBoundingClientRect();
      if (!rect.width || !rect.height || getComputedStyle(element).visibility === "hidden") {
        post({ type: "play-target", hidden: true });
        return;
      }
      post({ type: "play-target", rect: {
        x: rect.left, y: rect.top, width: rect.width, height: rect.height
      }});
    };
    const observer = typeof ResizeObserver === "function" ? new ResizeObserver(update) : null;
    observer?.observe(element);
    addEventListener("resize", update);
    addEventListener("scroll", update, true);
    update();
    const cleanup = () => {
      if (closed) return;
      closed = true;
      observer?.disconnect();
      removeEventListener("resize", update);
      removeEventListener("scroll", update, true);
      post({ type: "play-target", clear: true });
      if (activePlayTargetCleanup === cleanup) activePlayTargetCleanup = null;
    };
    activePlayTargetCleanup = cleanup;
    return cleanup;
  }

  const api = {
    apiVersion: "1.0.0",
    get state() { return state; },
    get config() { return config; },
    get muted() { return muted; },
    onStateChange(callback) { return subscribe(stateListeners, callback); },
    onVisibilityChange(callback) {
      return subscribe(visibilityListeners, callback, document.visibilityState === "visible");
    },
    onConfigChange(callback) { return subscribe(configListeners, callback); },
    onMuteChange(callback) { return subscribe(muteListeners, callback, muted); },
    requestPlay() { post({ type: "command", command: "play" }); },
    reportGameOver(summary = {}) {
      const safeSummary = summary && typeof summary === "object" ? summary : {};
      post({ type: "command", command: "game-over", summary: safeSummary });
    },
    returnToAmbient() { post({ type: "command", command: "ambient" }); },
    registerPlayTarget,
    storage
  };

  Object.defineProperty(api, "__resolveStorage", {
    enumerable: false,
    value(id, success, value, error) {
      const pending = pendingStorage.get(id);
      if (!pending) return;
      pendingStorage.delete(id);
      if (success) pending.resolve(value);
      else pending.reject(new Error(String(error || "wallpaper storage failed")));
    }
  });
  Object.freeze(api);
  Object.defineProperty(window, "Wallpaper", {
    value: api, enumerable: false, writable: false, configurable: false
  });

  window.addEventListener("gwtore-statechange", (event) => {
    const next = event.detail?.state;
    if (typeof next !== "string" || next === state) return;
    const previous = state;
    state = next;
    notify(stateListeners, next, previous);
  });
  window.addEventListener("gwtore-configchange", (event) => {
    config = Object.freeze({ ...(event.detail?.config || {}) });
    notify(configListeners, config);
  });
  window.addEventListener("gwtore-mutechange", (event) => {
    const next = Boolean(event.detail?.muted);
    if (next === muted) return;
    muted = next;
    notify(muteListeners, muted);
  });
  document.addEventListener("visibilitychange", () => {
    notify(visibilityListeners, document.visibilityState === "visible");
  });
})();"#;

pub struct StorageStore {
    path: PathBuf,
    values: BTreeMap<String, Value>,
}

impl StorageStore {
    pub fn load() -> Result<Self, String> {
        Self::load_for(WALLPAPER_ID)
    }

    pub fn load_for(wallpaper_id: &str) -> Result<Self, String> {
        crate::package::validate_id(wallpaper_id)?;
        let data_root = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"))
            })
            .ok_or_else(|| {
                "XDG_DATA_HOME and HOME are unset; cannot locate wallpaper storage".to_string()
            })?;
        let path = data_root
            .join("gwtore")
            .join("wallpaper-storage")
            .join(format!("{wallpaper_id}.json"));

        let values = match fs::read(&path) {
            Ok(contents) => serde_json::from_slice::<BTreeMap<String, Value>>(&contents)
                .map_err(|error| format!("parse wallpaper storage {}: {error}", path.display()))?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
            Err(error) => {
                return Err(format!(
                    "read wallpaper storage {}: {error}",
                    path.display()
                ))
            }
        };
        let encoded = serde_json::to_vec(&values)
            .map_err(|error| format!("encode wallpaper storage: {error}"))?;
        if encoded.len() > MAX_STORAGE_BYTES {
            return Err(format!(
                "wallpaper storage exceeds the {MAX_STORAGE_BYTES}-byte limit"
            ));
        }

        Ok(Self { path, values })
    }

    pub fn handle(
        &mut self,
        operation: &str,
        key: Option<&str>,
        value: Option<&Value>,
    ) -> Result<Value, String> {
        match operation {
            "get" => {
                let key = valid_key(key)?;
                Ok(self.values.get(key).cloned().unwrap_or(Value::Null))
            }
            "set" => {
                let key = valid_key(key)?.to_string();
                let value = value
                    .ok_or_else(|| "storage.set requires a JSON value".to_string())?
                    .clone();
                let previous = self.values.insert(key.clone(), value.clone());
                if let Err(error) = self.persist() {
                    match previous {
                        Some(previous) => {
                            self.values.insert(key, previous);
                        }
                        None => {
                            self.values.remove(&key);
                        }
                    }
                    return Err(error);
                }
                Ok(value)
            }
            "remove" => {
                let key = valid_key(key)?.to_string();
                let previous = self.values.remove(&key);
                if previous.is_some() {
                    if let Err(error) = self.persist() {
                        if let Some(previous) = previous {
                            self.values.insert(key, previous);
                        }
                        return Err(error);
                    }
                }
                Ok(Value::Null)
            }
            "clear" => {
                let previous = std::mem::take(&mut self.values);
                if let Err(error) = self.persist() {
                    self.values = previous;
                    return Err(error);
                }
                Ok(Value::Null)
            }
            _ => Err(format!("unknown storage operation '{operation}'")),
        }
    }

    fn persist(&self) -> Result<(), String> {
        let contents = serde_json::to_vec(&self.values)
            .map_err(|error| format!("encode wallpaper storage: {error}"))?;
        if contents.len() > MAX_STORAGE_BYTES {
            return Err(format!(
                "wallpaper storage exceeds the {MAX_STORAGE_BYTES}-byte limit"
            ));
        }

        let parent = self
            .path
            .parent()
            .ok_or_else(|| "storage path has no parent directory".to_string())?;
        fs::create_dir_all(parent).map_err(|error| format!("create storage directory: {error}"))?;
        fs::set_permissions(parent, std::os::unix::fs::PermissionsExt::from_mode(0o700))
            .map_err(|error| format!("secure storage directory: {error}"))?;

        let temporary = self
            .path
            .with_extension(format!("json.{}.tmp", std::process::id()));
        let result = (|| -> Result<(), String> {
            let mut file = OpenOptions::new()
                .create(true)
                .truncate(true)
                .write(true)
                .mode(0o600)
                .open(&temporary)
                .map_err(|error| format!("open temporary storage file: {error}"))?;
            file.write_all(&contents)
                .map_err(|error| format!("write temporary storage file: {error}"))?;
            file.sync_all()
                .map_err(|error| format!("sync temporary storage file: {error}"))?;
            fs::rename(&temporary, &self.path)
                .map_err(|error| format!("replace wallpaper storage: {error}"))?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(temporary);
        }
        result
    }
}

fn valid_key(key: Option<&str>) -> Result<&str, String> {
    let key = key.ok_or_else(|| "storage operation requires a key".to_string())?;
    if key.as_bytes().len() > 512 {
        return Err("storage keys may be at most 512 bytes".to_string());
    }
    Ok(key)
}

pub fn reference_root() -> Result<PathBuf, String> {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("wallpapers/flappy")
        .canonicalize()
        .map_err(|error| format!("find reference wallpaper directory: {error}"))
}

pub fn entry_uri(wallpaper_id: &str, entry: &str) -> String {
    format!("wallpaper://{wallpaper_id}/{entry}")
}

pub fn register_scheme(context: &webkit2gtk::WebContext, root: PathBuf, wallpaper_id: String) {
    let security = context
        .security_manager()
        .expect("WebKit default context has no security manager");
    security.register_uri_scheme_as_secure("wallpaper");
    security.register_uri_scheme_as_local("wallpaper");
    context.register_uri_scheme("wallpaper", move |request| {
        serve_request(request, &root, &wallpaper_id)
    });
}

pub fn is_trusted_uri(uri: &str, wallpaper_id: &str) -> bool {
    let Ok(uri) = glib::Uri::parse(uri, glib::UriFlags::NONE) else {
        return false;
    };
    uri.scheme() == "wallpaper" && uri.host().as_deref() == Some(wallpaper_id)
}

fn serve_request(request: &webkit2gtk::URISchemeRequest, root: &Path, wallpaper_id: &str) {
    if request
        .http_method()
        .as_deref()
        .is_some_and(|method| method != "GET")
    {
        finish_not_found(request, "wallpaper resources are read-only");
        return;
    }

    let Some(uri_string) = request.uri() else {
        finish_not_found(request, "invalid wallpaper URI");
        return;
    };
    let Ok(uri) = glib::Uri::parse(uri_string.as_str(), glib::UriFlags::NONE) else {
        finish_not_found(request, "invalid wallpaper URI");
        return;
    };
    if uri.scheme() != "wallpaper"
        || uri.host().as_deref() != Some(wallpaper_id)
        || uri.userinfo().is_some()
        || uri.port() != -1
        || uri.query().is_some()
        || uri.fragment().is_some()
    {
        finish_not_found(request, "wallpaper URI is outside this package origin");
        return;
    }

    let path = uri.path();
    let relative = path.strip_prefix('/').unwrap_or(path.as_str());
    let relative = if relative.is_empty() {
        "index.html"
    } else {
        relative
    };
    if relative.len() > 4096
        || Path::new(relative)
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        finish_not_found(request, "invalid wallpaper asset path");
        return;
    }

    let candidate = root.join(relative);
    let Ok(asset) = candidate.canonicalize() else {
        finish_not_found(request, "wallpaper asset not found");
        return;
    };
    if !asset.starts_with(root) || !asset.is_file() {
        finish_not_found(request, "wallpaper asset not found");
        return;
    }
    let Ok(metadata) = asset.metadata() else {
        finish_not_found(request, "wallpaper asset not found");
        return;
    };
    if metadata.len() > MAX_ASSET_BYTES {
        finish_not_found(request, "wallpaper asset exceeds the response size limit");
        return;
    }
    let Ok(contents) = fs::read(&asset) else {
        finish_not_found(request, "wallpaper asset could not be read");
        return;
    };

    let length = contents.len() as i64;
    let bytes = glib::Bytes::from_owned(contents);
    let stream = gio::MemoryInputStream::from_bytes(&bytes);
    let response = webkit2gtk::URISchemeResponse::new(&stream, length);
    let headers = soup::MessageHeaders::new(soup::MessageHeadersType::Response);
    let content_type = mime_type(&asset);
    headers.append("Content-Type", content_type);
    headers.append("Content-Security-Policy", CONTENT_SECURITY_POLICY);
    headers.append("Cache-Control", "no-store");
    headers.append("Referrer-Policy", "no-referrer");
    headers.append("X-Content-Type-Options", "nosniff");
    // set_http_headers replaces response headers, so set the MIME type after it.
    response.set_http_headers(headers);
    response.set_content_type(content_type);
    request.finish_with_response(&response);
}

fn finish_not_found(request: &webkit2gtk::URISchemeRequest, message: &str) {
    let mut error = glib::Error::new(gio::IOErrorEnum::NotFound, message);
    request.finish_error(&mut error);
}

fn mime_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "js" | "mjs" => "text/javascript",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "avif" => "image/avif",
        "ogg" => "audio/ogg",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::{StorageStore, MAX_STORAGE_BYTES};
    use serde_json::{json, Value};
    use std::collections::BTreeMap;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn storage_persists_exact_limit_and_rejects_one_byte_over() {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "gwtore-storage-test-{}-{timestamp}",
            std::process::id()
        ));
        fs::create_dir(&directory).unwrap();
        let path = directory.join("storage.json");
        let mut store = StorageStore {
            path: path.clone(),
            values: BTreeMap::new(),
        };
        let empty_value = json!({"k": ""});
        let string_bytes = MAX_STORAGE_BYTES - serde_json::to_vec(&empty_value).unwrap().len();
        let limit_value = Value::String("x".repeat(string_bytes));

        assert!(store.handle("set", Some("k"), Some(&limit_value)).is_ok());
        assert_eq!(fs::metadata(&path).unwrap().len(), MAX_STORAGE_BYTES as u64);

        let oversized_value = Value::String("x".repeat(string_bytes + 1));
        assert!(store
            .handle("set", Some("k"), Some(&oversized_value))
            .is_err());
        assert_eq!(store.handle("get", Some("k"), None).unwrap(), limit_value);
        let persisted: BTreeMap<String, Value> =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(persisted.get("k"), Some(&limit_value));

        fs::remove_dir_all(directory).unwrap();
    }
}

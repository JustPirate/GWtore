use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::Command;

#[path = "gwtorectl/store.rs"]
mod store;
#[path = "gwtorectl/templates.rs"]
mod templates;

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(command) = args.next() else {
        usage();
    };
    let rest: Vec<String> = args.collect();
    let result = match command.as_str() {
        "status" | "play" | "ambient" | "toggle" | "retry" if rest.is_empty() => {
            send_runtime_command(&command)
        }
        "validate" if rest.len() == 1 => validate_project(&rest[0]),
        "init" if (1..=4).contains(&rest.len()) => init_project_command(&rest),
        "pack" if (1..=2).contains(&rest.len()) => pack_project(&rest[0], rest.get(1)),
        "install" if rest.len() == 1 || (rest.len() == 3 && rest[1] == "--sha256") => {
            install_package(&rest)
        }
        "use" if rest.len() == 1 => use_package(&rest[0]),
        "remove" if rest.len() == 1 => remove_package(&rest[0]),
        "store" => store::run_command(&rest),
        "dev" if rest.len() == 1 => run_dev(&rest[0]),
        _ => usage(),
    };

    match result {
        Ok(message) => println!("{message}"),
        Err(error) => {
            eprintln!("gwtorectl: {error}");
            std::process::exit(1);
        }
    }
}

fn send_runtime_command(command: &str) -> Result<String, String> {
    let path = gwtore::daemon::socket_path()?;
    let mut stream = UnixStream::connect(&path)
        .map_err(|error| format!("cannot connect to gwtored at {}: {error}", path.display()))?;
    writeln!(stream, "{command}").map_err(|error| format!("send command: {error}"))?;
    let mut response = String::new();
    BufReader::new(stream)
        .read_line(&mut response)
        .map_err(|error| format!("read response: {error}"))?;
    let response = response.trim().to_string();
    if response.starts_with("error:") {
        Err(response)
    } else {
        Ok(response)
    }
}

fn validate_project(path: &str) -> Result<String, String> {
    let source = gwtore::package::validate_project(&PathBuf::from(path))?;
    Ok(format!(
        "valid: {} {} ({}) → {}",
        source.manifest.name, source.manifest.version, source.manifest.id, source.manifest.entry
    ))
}

fn pack_project(path: &str, output: Option<&String>) -> Result<String, String> {
    let source = gwtore::package::validate_project(&PathBuf::from(path))?;
    let default_output = source.root.parent().unwrap_or(&source.root).join(format!(
        "{}-{}.gwp",
        source.manifest.id, source.manifest.version
    ));
    let output = output.map(PathBuf::from).unwrap_or(default_output);
    let report = gwtore::archive::pack_project(&source.root, &output)?;
    Ok(format!(
        "packed {} {} ({}) → {}\nSHA-256: {}",
        report.manifest.name,
        report.manifest.version,
        report.manifest.id,
        report.path.display(),
        report.sha256
    ))
}

fn install_package(args: &[String]) -> Result<String, String> {
    ensure_runtime_stopped()?;
    let expected_sha256 = (args.len() == 3).then(|| args[2].as_str());
    let report = gwtore::archive::install_package(&PathBuf::from(&args[0]), expected_sha256)?;
    Ok(format!(
        "installed {} {} ({}) at {}\nSHA-256: {}\nRun `gwtorectl use {}` to select it.",
        report.manifest.name,
        report.manifest.version,
        report.manifest.id,
        report.path.display(),
        report.sha256,
        report.manifest.id
    ))
}

fn use_package(id: &str) -> Result<String, String> {
    ensure_runtime_stopped()?;
    let manifest = gwtore::archive::activate_installed(id)?;
    Ok(format!(
        "selected {} {}; it will run the next time gwtored starts",
        manifest.name, manifest.version
    ))
}

fn remove_package(id: &str) -> Result<String, String> {
    ensure_runtime_stopped()?;
    let manifest = gwtore::archive::remove_installed(id)?;
    Ok(format!(
        "removed {} {} ({})",
        manifest.name, manifest.version, manifest.id
    ))
}

fn ensure_runtime_stopped() -> Result<(), String> {
    let path = gwtore::daemon::socket_path()?;
    match UnixStream::connect(&path) {
        Ok(_) => Err("stop gwtored before changing installed wallpapers".to_string()),
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
            ) =>
        {
            Ok(())
        }
        Err(error) => Err(format!(
            "check whether gwtored is running at {}: {error}",
            path.display()
        )),
    }
}

fn init_project_command(args: &[String]) -> Result<String, String> {
    let mut requested_id = None;
    let mut template = templates::StarterTemplate::Canvas;
    let mut template_seen = false;
    let mut index = 1;
    while index < args.len() {
        if args[index] == "--template" {
            if template_seen || index + 1 >= args.len() {
                return Err("--template must be followed by canvas, dom, or webgl".to_string());
            }
            template = templates::StarterTemplate::parse(&args[index + 1])?;
            template_seen = true;
            index += 2;
        } else if args[index].starts_with('-') {
            return Err(format!(
                "unknown init option '{}'; use --template",
                args[index]
            ));
        } else if requested_id.is_none() {
            requested_id = Some(args[index].as_str());
            index += 1;
        } else {
            return Err("init accepts one project ID and one --template option".to_string());
        }
    }
    init_project(&args[0], requested_id, template)
}

fn init_project(
    path: &str,
    requested_id: Option<&str>,
    template: templates::StarterTemplate,
) -> Result<String, String> {
    let root = PathBuf::from(path);
    fs::create_dir_all(&root)
        .map_err(|error| format!("create project directory {}: {error}", root.display()))?;
    for file in ["manifest.json", "index.html", "style.css", "game.js"] {
        if root.join(file).exists() {
            return Err(format!(
                "{} already exists; refusing to overwrite the project",
                root.join(file).display()
            ));
        }
    }

    let directory_name = root
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or("my-wallpaper");
    let slug = slugify(directory_name);
    let slug = if slug
        .chars()
        .next()
        .is_some_and(|character| !character.is_ascii_alphabetic())
    {
        format!("game-{slug}")
    } else {
        slug
    };
    let id = requested_id
        .map(str::to_string)
        .unwrap_or_else(|| format!("org.example.{slug}"));
    gwtore::package::validate_id(&id)?;
    let assets = templates::assets(template);
    let renderer = assets.renderer;
    let display_name = directory_name.replace('-', " ").replace('_', " ");
    let json_name = serde_json::to_string(&display_name)
        .map_err(|error| format!("encode project name: {error}"))?;

    let manifest = format!(
        r#"{{
  "schema_version": 1,
  "id": "{id}",
  "name": {json_name},
  "version": "0.1.0",
  "description": "A playable HTML wallpaper.",
  "entry": "index.html",
  "runtime": {{
    "min_api_version": "1.0",
    "renderer": "{renderer}",
    "ambient_fps": 8,
    "play_fps": 30
  }},
  "permissions": {{
    "audio": false,
    "local_storage": true,
    "network": false
  }}
}}
"#
    );
    write_new(&root.join("manifest.json"), manifest.as_bytes())?;
    write_new(&root.join("index.html"), assets.html)?;
    write_new(&root.join("style.css"), assets.css)?;
    write_new(&root.join("game.js"), assets.javascript)?;

    Ok(format!(
        "created {} ({id}) using the {} template; run `gwtorectl validate {}` then `gwtorectl dev {}`",
        root.display(),
        template.name(),
        root.display(),
        root.display()
    ))
}

fn run_dev(path: &str) -> Result<String, String> {
    let source = gwtore::package::validate_project(&PathBuf::from(path))?;
    ensure_runtime_stopped()?;

    let current_exe =
        std::env::current_exe().map_err(|error| format!("locate gwtorectl: {error}"))?;
    let bundled_daemon = current_exe
        .parent()
        .map(|parent| parent.join("gwtored"))
        .filter(|candidate| candidate.is_file());
    let status = if let Some(daemon) = bundled_daemon {
        Command::new(daemon)
            .env("GWTore_WALLPAPER_DIR", &source.root)
            .status()
            .map_err(|error| format!("start gwtored: {error}"))?
    } else {
        Command::new("cargo")
            .args(["run", "--bin", "gwtored"])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .env("GWTore_WALLPAPER_DIR", &source.root)
            .status()
            .map_err(|error| format!("start gwtored through cargo: {error}"))?
    };
    if status.success() {
        Ok(format!(
            "development runtime stopped for {}",
            source.manifest.id
        ))
    } else {
        Err(format!("gwtored exited with {status}"))
    }
}

fn write_new(path: &std::path::Path, contents: &[u8]) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| format!("create {}: {error}", path.display()))?;
    file.write_all(contents)
        .map_err(|error| format!("write {}: {error}", path.display()))
}

fn slugify(value: &str) -> String {
    let mut slug = String::new();
    let mut separator = false;
    for character in value.chars() {
        if character.is_ascii_alphanumeric() {
            if separator && !slug.is_empty() {
                slug.push('-');
            }
            slug.push(character.to_ascii_lowercase());
            separator = false;
        } else {
            separator = true;
        }
    }
    if slug.is_empty() {
        "my-wallpaper".to_string()
    } else {
        slug
    }
}

fn usage() -> ! {
    eprintln!(
        "Usage:\n  gwtorectl <status|play|ambient|toggle|retry>\n  gwtorectl init <directory> [reverse.domain.id] [--template canvas|dom|webgl]\n  gwtorectl validate <project-directory>\n  gwtorectl dev <project-directory>\n  gwtorectl pack <project-directory> [output.gwp]\n  gwtorectl install <package.gwp> [--sha256 <hex>]\n  gwtorectl use <wallpaper-id>\n  gwtorectl remove <wallpaper-id>\n  gwtorectl store <list|search|show|preview|install|update|submit|verify> [arguments] [--catalog <URL-or-path>]"
    );
    std::process::exit(2);
}

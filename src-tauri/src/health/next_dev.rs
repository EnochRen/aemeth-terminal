//! On a warm Turbopack cache, compiling a route handler before a page can
//! make every HMR subscription request a reload (vercel/next.js#100251).
//! Multiple commands in the same project can probe the same dev server.

use std::{
    fs,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use reqwest::Url;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DevServer {
    app_url: String,
    started_at: u64,
}

/// Restrict the workaround to App Router frontends. A pure API project
/// may never compile a page, and a homepage check can itself load the UI.
pub(super) fn output_dir(cwd: &Path, target: &str) -> Option<PathBuf> {
    if Url::parse(target).ok()?.path() == "/" {
        return None;
    }
    let has_layout = ["app", "src/app"].iter().any(|folder| {
        fs::read_dir(cwd.join(folder)).is_ok_and(|entries| {
            entries
                .flatten()
                .any(|file| file.path().file_stem().is_some_and(|stem| stem == "layout"))
        })
    });
    has_layout.then(|| cwd.join(".next/dev"))
}

fn loopback(url: &Url) -> bool {
    matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
}

fn same_server(server: &str, target: &str) -> bool {
    let (Ok(server), Ok(target)) = (Url::parse(server), Url::parse(target)) else {
        return false;
    };
    server.scheme() == target.scheme()
        && server.port_or_known_default() == target.port_or_known_default()
        && (server.host() == target.host() || (loopback(&server) && loopback(&target)))
}

pub(super) fn waiting_for_page(dir: &Path, target: &str, starting: bool) -> bool {
    // A companion service can outlive the first dev server that creates the cache.
    if !dir.join("cache/turbopack").is_dir() {
        return false;
    }
    // Next starts listening before it writes the lock. Avoid racing that
    // window, but a leftover cache alone must not disable ordinary checks.
    let Some(server) = fs::read(dir.join("lock"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<DevServer>(&bytes).ok())
    else {
        return starting;
    };
    if !same_server(&server.app_url, target) {
        return false;
    }

    // The build manifest is reset on startup. API-only compilations leave
    // rootMainFiles empty and pages containing only the /_app placeholder.
    // Read metadata and contents from one handle across atomic replacements.
    let Ok(file) = fs::File::open(dir.join("build-manifest.json")) else {
        return true;
    };
    let modified = file.metadata().and_then(|meta| meta.modified()).ok();
    let fresh = modified
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .is_some_and(|time| time.as_millis() >= u128::from(server.started_at));
    if !fresh {
        return true;
    }
    let Ok(manifest) =
        serde_json::from_reader::<_, serde_json::Value>(std::io::BufReader::new(file))
    else {
        return true;
    };
    let app_page = manifest["rootMainFiles"]
        .as_array()
        .is_some_and(|files| !files.is_empty());
    let pages_page = manifest["pages"].as_object().is_some_and(|pages| {
        pages
            .keys()
            .any(|key| !key.starts_with("/_") && !key.starts_with("/api/"))
    });
    !app_page && !pages_page
}

#[cfg(test)]
mod tests {
    use super::*;

    const TARGET: &str = "http://192.168.0.42:3000/api/checkHealth";

    #[test]
    fn only_matches_the_dev_origin_including_lan_hosts_and_loopback_aliases() {
        assert!(same_server("http://192.168.0.42:3000", TARGET));
        assert!(!same_server("http://192.168.0.43:3000", TARGET));
        assert!(!same_server("http://192.168.0.42:3001", TARGET));
        assert!(!same_server("https://192.168.0.42:3000", TARGET));
        assert!(same_server(
            "http://localhost:3000",
            "http://127.0.0.1:3000/api"
        ));
        assert!(same_server(
            "http://[::1]:3000",
            "http://localhost:3000/api"
        ));
    }

    #[test]
    fn skip_cold_caches_api_only_projects_and_homepage_checks() {
        let work = tempfile::tempdir().unwrap();
        let cwd = work.path();
        let dir = cwd.join(".next/dev");
        fs::create_dir_all(cwd.join("src/app/api")).unwrap();
        assert_eq!(output_dir(cwd, TARGET), None);
        fs::write(cwd.join("src/app/layout.tsx"), "").unwrap();
        assert_eq!(output_dir(cwd, "http://localhost:3000"), None);
        assert!(!waiting_for_page(&dir, TARGET, true));
        assert_eq!(output_dir(cwd, TARGET), Some(dir));
    }

    #[test]
    fn missing_server_info_only_delays_startup() {
        let work = tempfile::tempdir().unwrap();
        let dir = work.path();
        fs::create_dir_all(dir.join("cache/turbopack")).unwrap();
        assert!(waiting_for_page(dir, TARGET, true));
        assert!(!waiting_for_page(dir, TARGET, false));
        fs::write(dir.join("lock"), b"{").unwrap();
        assert!(waiting_for_page(dir, TARGET, true));
        assert!(!waiting_for_page(dir, TARGET, false));
    }

    #[test]
    fn only_a_page_compiled_by_this_server_releases_the_check() {
        let work = tempfile::tempdir().unwrap();
        let dir = work.path();
        fs::create_dir_all(dir.join("cache/turbopack")).unwrap();
        let lock = dir.join("lock");
        let manifest = dir.join("build-manifest.json");
        fs::write(
            &lock,
            r#"{"appUrl":"http://192.168.0.42:3000","startedAt":1}"#,
        )
        .unwrap();
        assert!(waiting_for_page(dir, TARGET, false));
        assert!(!waiting_for_page(dir, "http://localhost:4000/health", true));
        fs::write(&manifest, b"{").unwrap();
        assert!(waiting_for_page(dir, TARGET, false));
        fs::write(
            &manifest,
            r#"{"rootMainFiles":[],"pages":{"/_app":[],"/api/ping":[]}}"#,
        )
        .unwrap();
        assert!(waiting_for_page(dir, TARGET, false));
        fs::write(&manifest, r#"{"rootMainFiles":["static/chunks/main.js"]}"#).unwrap();
        assert!(!waiting_for_page(dir, TARGET, false));
        fs::write(
            &manifest,
            r#"{"pages":{"/dashboard":["pages/dashboard.js"]}}"#,
        )
        .unwrap();
        assert!(!waiting_for_page(dir, TARGET, false));
        fs::write(
            &lock,
            r#"{"appUrl":"http://192.168.0.42:3000","startedAt":4102444800000}"#,
        )
        .unwrap();
        assert!(waiting_for_page(dir, TARGET, false));
    }
}

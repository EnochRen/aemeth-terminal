//! The initial check and the periodic poll must use the same request policy.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use reqwest::blocking::Client;
use serde::Serialize;
use tauri::{AppHandle, Emitter};

mod next_dev;

pub const EVENT_HEALTH: &str = "aemeth://health";
pub const POLL_INTERVAL: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct HealthEvent<'a> {
    session_id: &'a str,
    app_id: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    healthy: Option<bool>,
}

pub struct HealthCheck {
    session_id: String,
    app_id: String,
    url: String,
    dev_dir: Option<PathBuf>,
    started: Instant,
    last: Mutex<Option<bool>>,
}

impl HealthCheck {
    pub fn new(session_id: &str, app_id: &str, url: &str, cwd: Option<&Path>) -> Self {
        Self {
            session_id: session_id.into(),
            app_id: app_id.into(),
            url: url.into(),
            dev_dir: cwd.and_then(|dir| next_dev::output_dir(dir, url)),
            started: Instant::now(),
            last: Mutex::new(None),
        }
    }

    pub fn poll(&self, app: &AppHandle, client: &Client) {
        // The startup worker and ticker can coincide. Never run two probes
        // concurrently or let a late startup result overwrite a newer one.
        let Some(mut last) = self.last.try_lock() else {
            return;
        };
        let healthy = self.probe(client);
        if *last != healthy {
            // A companion service can stay running across dev server restarts.
            // Clear its old badge until the new server has an HTTP result.
            *last = healthy;
            let session_id = self.session_id.as_str();
            let app_id = self.app_id.as_str();
            tracing::info!(session_id, app_id, ?healthy, "health status changed");
            let _ = app.emit(
                EVENT_HEALTH,
                HealthEvent {
                    session_id,
                    app_id,
                    healthy,
                },
            );
        }
    }

    /// A deferred check has no HTTP result. Do not report a failed request.
    fn probe(&self, client: &Client) -> Option<bool> {
        let session_id = self.session_id.as_str();
        let app_id = self.app_id.as_str();
        if self.dev_dir.as_deref().is_some_and(|dir| {
            next_dev::waiting_for_page(dir, &self.url, self.started.elapsed() < POLL_INTERVAL)
        }) {
            tracing::debug!(
                session_id,
                app_id,
                "waiting for first Next.js page before health check"
            );
            return None;
        }
        Some(match client.get(&self.url).send() {
            Ok(response) => {
                let status = response.status();
                if !status.is_success() {
                    tracing::warn!(session_id, app_id, %status, "health check returned an unhealthy status");
                }
                status.is_success()
            }
            Err(error) => {
                tracing::warn!(session_id, app_id, %error, "health check request failed");
                false
            }
        })
    }
}

pub fn client() -> reqwest::Result<Client> {
    Client::builder()
        .timeout(Duration::from_secs(5))
        .danger_accept_invalid_certs(true)
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        io::{BufRead, BufReader, Write},
        net::TcpListener,
    };

    #[test]
    fn both_probes_wait_for_a_page_then_resume_normal_http_checks() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", server.local_addr().unwrap());
        let url = format!("{origin}/api/health");
        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap();
        let work = tempfile::tempdir().unwrap();
        let cwd = work.path();
        let dir = cwd.join(".next/dev");
        fs::create_dir_all(dir.join("cache/turbopack")).unwrap();
        fs::create_dir(cwd.join("app")).unwrap();
        fs::write(cwd.join("app/layout.js"), "").unwrap();
        fs::write(
            dir.join("lock"),
            format!(r#"{{"appUrl":"{origin}","startedAt":1}}"#),
        )
        .unwrap();

        let mut check = HealthCheck::new("session", "app", &url, Some(cwd));
        assert_eq!(check.probe(&client), None);
        check.started -= POLL_INTERVAL;
        assert_eq!(check.probe(&client), None);
        server.set_nonblocking(true).unwrap();
        assert_eq!(
            server.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        server.set_nonblocking(false).unwrap();

        fs::write(
            dir.join("build-manifest.json"),
            r#"{"rootMainFiles":["main.js"]}"#,
        )
        .unwrap();
        let responder = std::thread::spawn(move || {
            for status in ["204 No Content", "503 Service Unavailable"] {
                let (mut stream, _) = server.accept().unwrap();
                let mut reader = BufReader::new(&stream);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                assert!(line.starts_with("GET /api/health "));
                while line != "\r\n" {
                    line.clear();
                    assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                }
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                )
                .unwrap();
            }
        });
        assert_eq!(check.probe(&client), Some(true));
        let ordinary = HealthCheck::new("other", "service", &url, None);
        assert_eq!(ordinary.probe(&client), Some(false));
        responder.join().unwrap();
    }
}

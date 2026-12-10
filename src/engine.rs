//! A toy inference engine that shows a plugin engine's own route.
//!
//! It runs no model: it publishes an `inference` service whose package format
//! is `pom-example`, writes one example package folder (`pom-model.json`) into
//! the node's first model folder at `host.configure`, "loads" it when the
//! operator deploys it, and serves one route of its own, `echo`, declared in
//! the release manifest's `engine_routes` and in the service's `routes`.
//! Clients reach it at `POST /v1/engines/base/echo`; the POM proxies the call
//! to `POST /pom/route/echo` on this plugin's loopback server, records it for the
//! operator and meters the `work` the answer reports.

use serde_json::{json, Value};
use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

/// The package format this engine runs, and the folder of its example package.
pub const FORMAT: &str = "pom-example";
pub const PACKAGE_FOLDER: &str = "pom-plugin-base-echo";
/// The descriptor the POM catalog looks for (`brand::package_filename()`).
const DESCRIPTOR: &str = "pom-model.json";
/// How many recent calls the screen shows.
const KEPT_CALLS: usize = 20;
/// The longest text the echo route repeats.
const MAX_TEXT: usize = 2000;

#[derive(Default)]
pub struct EngineState {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    /// The model the operator deployed, while it is loaded.
    loaded: Option<String>,
    /// Where the example package was written, or why it was not.
    package: Option<Result<PathBuf, String>>,
    calls: VecDeque<Value>,
    served: u64,
}

impl EngineState {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// `host.configure`: writes the example package into the first model folder.
    pub fn configure(&self, request: &Value) {
        let Some(dir) = request["model_dirs"]
            .as_array()
            .and_then(|dirs| dirs.iter().find_map(Value::as_str))
        else {
            return;
        };
        self.lock().package = Some(write_package(Path::new(dir)));
    }

    /// `host.services`: the engine as the cluster sees it.
    pub fn services(&self) -> Value {
        let inner = self.lock();
        let detail = match &inner.loaded {
            Some(model) => format!("Serving {model}: POST /v1/engines/base/echo"),
            None => "Deploy the pom-plugin-base-echo package to serve the echo route".into(),
        };
        json!({"services": [{
            "id": "base",
            "kind": "inference",
            "name": "Base example engine",
            "status": "ready",
            "version": env!("CARGO_PKG_VERSION"),
            "detail": detail,
            "architectures": [],
            "folder_formats": [FORMAT],
            "routes": [{"path": "echo"}],
        }]})
    }

    pub fn load(&self, request: &Value) -> Result<Value, String> {
        let params = request.get("params").unwrap_or(request);
        let path = params["model_path"]
            .as_str()
            .ok_or("model_path is missing")?;
        if !Path::new(path).join(DESCRIPTOR).is_file() {
            return Err(format!("this engine runs only {FORMAT} package folders"));
        }
        let label = params["model_label"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| PACKAGE_FOLDER.into());
        self.lock().loaded = Some(label);
        Ok(json!({"status": "accepted"}))
    }

    pub fn unload(&self) -> Value {
        self.lock().loaded = None;
        json!({"status": "accepted"})
    }

    pub fn status(&self) -> Value {
        let inner = self.lock();
        match &inner.loaded {
            Some(model) => {
                json!({"state": "ready", "detail": format!("{model} loaded"), "n_ctx": 0})
            }
            None => json!({"state": "idle", "detail": "no model loaded"}),
        }
    }

    pub fn is_loaded(&self) -> bool {
        self.lock().loaded.is_some()
    }

    /// What the plugin screen shows: the package, the loaded model, the recent calls.
    pub fn snapshot(&self) -> Value {
        let inner = self.lock();
        let package = match &inner.package {
            Some(Ok(path)) => json!({"status": "ready", "path": path.display().to_string()}),
            Some(Err(error)) => json!({"status": "error", "error": error}),
            None => json!({"status": "waiting"}),
        };
        json!({
            "package": package,
            "folder": PACKAGE_FOLDER,
            "loaded": inner.loaded,
            "route": "/v1/engines/base/echo",
            "served": inner.served,
            "calls": inner.calls.iter().cloned().collect::<Vec<_>>(),
        })
    }

    /// `POST /pom/route/echo`: repeats the text it was sent. Returns the HTTP
    /// status and the JSON answer, with the usage in `x_pom.usage`.
    pub fn echo(&self, headers: &[(String, String)], body: &[u8]) -> (&'static str, Value) {
        let started = Instant::now();
        if !self.is_loaded() {
            return (
                "503 Service Unavailable",
                error("the echo model is not loaded"),
            );
        }
        let Ok(input) = serde_json::from_slice::<Value>(body) else {
            return ("400 Bad Request", error("the body is not JSON"));
        };
        let Some(text) = input["text"].as_str() else {
            return (
                "422 Unprocessable Entity",
                error("send {\"model\", \"text\"}"),
            );
        };
        let text: String = text.chars().take(MAX_TEXT).collect();
        let header = |name: &str| {
            headers
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
        };
        let caller = json!({
            "role": header("x-pom-caller-role"),
            "key_id": header("x-pom-key-id"),
            "user_id": header("x-pom-user-id"),
            "gateway_node": header("x-pom-gateway-node"),
            "request_id": header("x-pom-request-id"),
        });
        let mut inner = self.lock();
        inner.served += 1;
        let answer = json!({
            "echo": text,
            "reversed": text.chars().rev().collect::<String>(),
            "chars": text.chars().count(),
            "model": inner.loaded,
            "call": inner.served,
            "caller": caller,
            "x_pom": {"usage": {"work": 1}},
        });
        inner.calls.push_front(json!({
            "at": crate::now_rfc3339(),
            "text": text,
            "caller": caller,
            "micros": started.elapsed().as_micros() as u64,
        }));
        inner.calls.truncate(KEPT_CALLS);
        ("200 OK", answer)
    }
}

fn error(message: &str) -> Value {
    json!({"error": {"message": message}})
}

/// Writes `<dir>/pom-plugin-base-echo/pom-model.json` once; an existing one is kept.
fn write_package(dir: &Path) -> Result<PathBuf, String> {
    let folder = dir.join(PACKAGE_FOLDER);
    let descriptor = folder.join(DESCRIPTOR);
    if descriptor.is_file() {
        return Ok(folder);
    }
    fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
    let body = json!({"format": FORMAT, "architecture": FORMAT, "total_layers": 1});
    fs::write(
        &descriptor,
        serde_json::to_vec_pretty(&body).unwrap_or_default(),
    )
    .map_err(|error| error.to_string())?;
    fs::write(
        folder.join("README.txt"),
        "Example model package of pom-plugin-base. It holds no weights: the plugin's \
         echo engine serves POST /v1/engines/base/echo once it is deployed.\n",
    )
    .map_err(|error| error.to_string())?;
    Ok(folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_package_is_written_once_and_loads() {
        let dir = std::env::temp_dir().join(format!("pom-base-engine-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let engine = EngineState::default();
        engine.configure(&json!({"model_dirs": [dir.display().to_string()]}));
        let folder = dir.join(PACKAGE_FOLDER);
        let descriptor: Value =
            serde_json::from_slice(&fs::read(folder.join(DESCRIPTOR)).unwrap()).unwrap();
        assert_eq!(descriptor["format"], FORMAT);
        assert_eq!(engine.snapshot()["package"]["status"], "ready");

        assert_eq!(engine.echo(&[], b"{}").0, "503 Service Unavailable");
        assert!(engine
            .load(&json!({"params": {"model_path": "/nowhere"}}))
            .is_err());
        engine
            .load(&json!({"params": {"model_path": folder.display().to_string(), "model_label": "echo"}}))
            .unwrap();
        assert_eq!(engine.status()["state"], "ready");

        let headers = vec![("X-Pom-Caller-Role".to_string(), "visitor".to_string())];
        let (status, answer) = engine.echo(&headers, br#"{"model":"echo","text":"abc"}"#);
        assert_eq!(status, "200 OK");
        assert_eq!(answer["echo"], "abc");
        assert_eq!(answer["reversed"], "cba");
        assert_eq!(answer["caller"]["role"], "visitor");
        assert_eq!(answer["x_pom"]["usage"]["work"], 1);
        assert_eq!(engine.snapshot()["calls"][0]["text"], "abc");
        assert_eq!(
            engine.echo(&headers, b"{\"model\":\"echo\"}").0,
            "422 Unprocessable Entity"
        );

        engine.unload();
        assert_eq!(engine.status()["state"], "idle");
        let services = engine.services();
        assert_eq!(services["services"][0]["routes"][0]["path"], "echo");
        let _ = fs::remove_dir_all(&dir);
    }
}

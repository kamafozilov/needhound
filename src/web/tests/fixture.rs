use std::{
    fs,
    net::{Ipv4Addr, TcpListener},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicI64, Ordering},
};

use super::{sources::fixture as pages, *};
use crate::{
    discover::Fetch,
    github::tests::{answering, logged, scheduled},
    web::{browsing::folder::Picker, runner},
};

pub(super) const START: i64 = 1_800_000_000;
pub(super) const SLOT: i64 = 6 * 3600;
pub(super) const SCHEDULE: &str = "/api/public/schedule";
pub(super) const TOPIC: &str = "webhook retries";

pub(super) type Calls = Arc<Mutex<Vec<String>>>;

pub(super) fn private() -> Result<tempfile::TempDir> {
    let dir = tempdir()?;
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700))?;
    Ok(dir)
}

pub(super) fn tide(dir: &Path) -> Result<PathBuf> {
    let root = dir.canonicalize()?.join("tide");
    fs::create_dir(&root)?;
    fs::write(root.join("README.md"), "Testing private-marker")?;
    fs::write(root.join("package.json"), "{}")?;
    fs::write(root.join(".gitignore"), "Cargo.toml\n# private-marker")?;
    Ok(root)
}

pub(super) struct Fixture {
    pub(super) service: Arc<App>,
    pub(super) app: Router,
    pub(super) live: Arc<crate::web::state::Live>,
    pub(super) session: String,
    pub(super) clock: Arc<AtomicI64>,
    pub(super) updated: Arc<AtomicBool>,
    pub(super) remote: Arc<AtomicBool>,
    pub(super) directory: PathBuf,
    calls: Calls,
}

impl Fixture {
    pub(super) fn new(db: Library) -> Result<Self> {
        Self::with(
            db,
            "complete",
            Box::new(|| panic!("unexpected folder dialog")),
            |_| {},
        )
    }

    pub(super) fn with(
        db: Library,
        mode: &str,
        picker: Picker,
        log: impl Fn(&str) + Clone + Send + Sync + 'static,
    ) -> Result<Self> {
        fs::set_permissions(db.directory(), fs::Permissions::from_mode(0o700))?;
        let calls = Calls::default();
        let clock = Arc::new(AtomicI64::new(START));
        let updated = Arc::new(AtomicBool::new(false));
        let remote = Arc::new(AtomicBool::new(false));
        let kept = calls.clone();
        let log = move |path: &str| {
            kept.lock().unwrap().push(path.to_owned());
            log(path);
        };
        let (first, changed) = (
            pages(mode.into(), log.clone()),
            pages("updated".into(), log.clone()),
        );
        let (new_pages, new_commit, time) = (updated.clone(), remote.clone(), clock.clone());
        let outside = Outside {
            select: Box::new(move |name| {
                if new_commit.load(Ordering::SeqCst) {
                    Ok(scheduled("changed".into(), log.clone()))
                } else {
                    logged(name, log.clone())
                }
            }),
            fetch: Box::new(move |endpoint, path| {
                if new_pages.load(Ordering::SeqCst) {
                    changed(endpoint, path)
                } else {
                    first(endpoint, path)
                }
            }),
            picker,
            clock: Box::new(move || time.load(Ordering::SeqCst)),
        };
        let service = start(PORT, db, outside)?;
        let app = router(&service);
        Ok(Self {
            directory: service.directory.clone(),
            session: token(&app),
            app,
            live: service.live.clone(),
            service,
            clock,
            updated,
            remote,
            calls,
        })
    }

    pub(super) fn request(&self, method: &str, path: &str) -> request::Builder {
        Request::builder()
            .method(method)
            .uri(path)
            .header("host", HOST)
            .header("origin", ORIGIN)
            .header("content-type", "application/json")
            .header(SESSION, &self.session)
    }

    pub(super) fn call(&self, method: &str, path: &str, body: Value, status: StatusCode) -> Value {
        let text = send(
            &self.app,
            self.request(method, path),
            &body.to_string(),
            status,
        );
        serde_json::from_str(&text).unwrap_or(Value::Null)
    }

    pub(super) fn refuse(&self, method: &str, path: &str, body: Value, code: &str) -> Value {
        let status = match code {
            "session" => 403,
            "not_found" | "repository_not_public" => 404,
            "dialog_timeout" => 408,
            "stale" | "expired" | "used" | "already_reviewed" | "run_open" | "nothing_new" => 409,
            "too_large" => 413,
            "busy" | "dialog_open" | "pending_review" | "sharing_blocked" | "disconnected" => 423,
            "github_limit" => 429,
            "github_unavailable" | "github_invalid" => 502,
            "no_dialog" => 503,
            "local" | "disk_full" => 500,
            _ => 422,
        };
        let answer = self.call(method, path, body, StatusCode::from_u16(status).unwrap());
        assert_eq!(answer["error"]["code"], code, "{method} {path}: {answer}");
        assert!(answer["error"]["message"].as_str().unwrap().ends_with('.'));
        answer["error"].clone()
    }

    pub(super) fn get(&self, path: &str) -> Value {
        let text = send(
            &self.app,
            get(path).header(SESSION, &self.session),
            "",
            StatusCode::OK,
        );
        serde_json::from_str(&text).unwrap()
    }

    pub(super) fn state(&self) -> Value {
        self.get(SCHEDULE)
    }

    pub(super) fn target(&self, kind: &str) -> Value {
        self.state()["targets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["kind"] == kind && t["source"] != "folder")
            .unwrap()
            .clone()
    }

    pub(super) fn listed(&self, id: &str) -> Value {
        self.state()["targets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["target"] == id)
            .unwrap()
            .clone()
    }

    pub(super) fn calls(&self) -> usize {
        self.calls.lock().unwrap().len()
    }

    pub(super) fn review_search(&self) -> Value {
        self.call(
            "PUT",
            "/api/public/discover",
            json!({"topic":TOPIC,"retry":false}),
            StatusCode::OK,
        )
    }

    pub(super) fn search(&self) {
        self.call(
            "POST",
            "/api/public/discover",
            self.review_search(),
            StatusCode::NO_CONTENT,
        );
    }

    pub(super) fn select(&self) -> Value {
        self.call(
            "PUT",
            "/api/public/github",
            json!({"repository":"example/tide"}),
            StatusCode::OK,
        )
    }

    pub(super) fn plan(&self) -> Value {
        let plan = self.call("POST", "/api/public/github", self.select(), StatusCode::OK);
        json!({"nonce":plan["nonce"], "repository":plan["github"]["repository"],
            "commit":plan["github"]["commit"], "files":["README.md"]})
    }

    pub(super) fn read(&self) -> String {
        let preview = self.call(
            "POST",
            "/api/public/github/files",
            self.plan(),
            StatusCode::OK,
        );
        preview["project_id"].as_str().unwrap().to_owned()
    }

    pub(super) fn choose(&self, root: &Path) -> Value {
        self.call("PUT", "/api/folder", json!({"path":root}), StatusCode::OK)
    }

    pub(super) fn preview(&self, root: &Path, files: &[&str]) -> Value {
        let body = json!({"nonce":self.choose(root)["nonce"], "files":files});
        self.call("POST", "/api/folder", body, StatusCode::OK)
    }

    pub(super) fn folder(&self, root: &Path, files: &[&str]) -> String {
        self.preview(root, files)["project_id"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    pub(super) fn offer(&self, kind: &str, target: &str, version: i64) -> Value {
        self.call(
            "PUT",
            &format!("{SCHEDULE}/review"),
            json!({"kind":kind,"target":target,"version":version,"hours":6}),
            StatusCode::OK,
        )
    }

    pub(super) fn no_offer(&self, kind: &str, target: &str, version: i64, code: &str) {
        self.refuse(
            "PUT",
            &format!("{SCHEDULE}/review"),
            json!({"kind":kind,"target":target,"version":version,"hours":6}),
            code,
        );
    }

    pub(super) fn enable(&self, offer: &Value) {
        self.call(
            "POST",
            &format!("{SCHEDULE}/review"),
            json!({"kind":offer["kind"],"target":offer["target"],"nonce":offer["nonce"]}),
            StatusCode::OK,
        );
    }

    pub(super) fn not_enabled(&self, offer: &Value, code: &str) {
        self.refuse(
            "POST",
            &format!("{SCHEDULE}/review"),
            json!({"kind":offer["kind"],"target":offer["target"],"nonce":offer["nonce"]}),
            code,
        );
    }

    pub(super) fn runner(&self, active: bool) -> Value {
        self.call(
            "PUT",
            &format!("{SCHEDULE}/runner"),
            json!({"active":active}),
            StatusCode::OK,
        )
    }
}

#[test]
#[ignore = "loopback fixture for the browser scripts. Run it with tests/fixture.py"]
fn serve() -> Result<()> {
    use std::io::Write;
    let Ok(home) = std::env::var("NEEDHOUND_FIXTURE") else {
        return Ok(());
    };
    let home = PathBuf::from(home).canonicalize()?;
    let db = private_library(&home.join(".needhound"))?;
    let text = {
        let home = home.clone();
        move |name: &str| fs::read_to_string(home.join(name)).unwrap_or_default()
    };
    let log = {
        let home = home.clone();
        move |request: &str| {
            let mut file = fs::File::options()
                .append(true)
                .create(true)
                .open(home.join("requests"))
                .unwrap();
            writeln!(file, "{request}").unwrap();
            while fs::read_to_string(home.join("hold"))
                .is_ok_and(|part| request.contains(part.trim()))
            {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
    };
    let (mode, commit, github) = (text.clone(), text.clone(), text.clone());
    let (offset, skipped) = (text.clone(), text);
    let skip = move || {
        let seconds = skipped("offset").trim().parse().unwrap_or(0);
        crate::web::approvals::SKIPPED.store(seconds, Ordering::SeqCst);
    };
    let each = skip.clone();
    std::thread::spawn(move || {
        loop {
            skip();
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    });
    let fetch_log = log.clone();
    let fetch: Box<Fetch> = Box::new(move |endpoint, path| {
        let mode = match mode("mode").trim() {
            "" => "complete".to_owned(),
            mode => mode.to_owned(),
        };
        pages(mode, fetch_log.clone())(endpoint, path)
    });
    let outside = Outside {
        select: Box::new(move |name| {
            if commit("commit").trim() == "changed" {
                Ok(scheduled("changed".into(), log.clone()))
            } else {
                answering(name, github("github").trim().to_owned(), log.clone())
            }
        }),
        fetch,
        picker: Box::new(move || {
            let mut picker = tokio::process::Command::new("/bin/sh");
            picker
                .current_dir(&home)
                .env("PATH", "/usr/bin:/bin")
                .args([
                    "-c",
                    r#"echo opened >> dialogs
while test -f hold; do sleep 0.05; done
if test -f broken; then exit 3; fi
if test -f folder; then cat folder; else echo; fi"#,
                ]);
            picker
        }),
        clock: Box::new(move || {
            runner::now() + offset("offset").trim().parse::<i64>().unwrap_or(0)
        }),
    };
    let port = std::env::var("NEEDHOUND_FIXTURE_PORT").map_or(Ok(0), |port| port.parse())?;
    let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
    socket.set_nonblocking(true)?;
    let port = socket.local_addr()?.port();
    let (app, live) = open(port, db, outside)?;
    // A request never sees an older clock than the check that sent it.
    let app = app.layer(axum::middleware::map_request(
        move |request: Request<Body>| {
            each();
            std::future::ready(request)
        },
    ));
    println!("\nhttp://127.0.0.1:{port}/");
    Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let listener = tokio::net::TcpListener::from_std(socket)?;
            let _serving = live.serving();
            tokio::select! {
                result = axum::serve(listener, app).into_future() => Ok(result?),
                () = live.quit() => Ok(()),
            }
        })
}

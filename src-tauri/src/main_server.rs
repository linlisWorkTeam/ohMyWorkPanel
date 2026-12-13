use axum::http::{header, HeaderValue, Request};
use axum::middleware::{self, Next};
use axum::response::Response;
use std::collections::{HashMap, HashSet};
use std::env;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast;
use tower_http::cors::CorsLayer;
use tower_http::services::{ServeDir, ServeFile};

use ohmyworkpanel_lib::db;
use ohmyworkpanel_lib::event_sender::EventSender;
use ohmyworkpanel_lib::logger;
use ohmyworkpanel_lib::scheduler::SchedulerState;
use ohmyworkpanel_lib::web;

/// Prevent browsers from caching index.html (stale shell → old JS without login page).
async fn html_no_cache(req: Request<axum::body::Body>, next: Next) -> Response {
    let path = req.uri().path().to_string();
    let mut res = next.run(req).await;
    let content_type = res
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let is_html = path == "/" || path.ends_with(".html") || content_type.contains("text/html");
    if is_html {
        res.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store, no-cache, must-revalidate"),
        );
        res.headers_mut()
            .insert(header::PRAGMA, HeaderValue::from_static("no-cache"));
    }
    res
}

fn main() {
    // Remove bootstrap material before Tokio starts threads or any child can inherit it.
    fn take(key: &str) -> Option<std::ffi::OsString> {
        let value = env::var_os(key);
        env::remove_var(key);
        value
    }
    serve(
        take("OHMYWORKPANEL_ADMIN_PASSWORD"),
        take("OHMYWORKPANEL_ADMIN_PASSWORD_FILE"),
    );
}

#[tokio::main]
async fn serve(password: Option<std::ffi::OsString>, file: Option<std::ffi::OsString>) {
    // Data directory: OHMYWORKPANEL_DATA_DIR > XDG/platform default
    let data_dir: PathBuf = if let Ok(dir) = env::var("OHMYWORKPANEL_DATA_DIR") {
        PathBuf::from(dir)
    } else if cfg!(target_os = "windows") {
        env::var("APPDATA")
            .map(|p| PathBuf::from(p).join("ohmyworkpanel"))
            .unwrap_or_else(|_| PathBuf::from("data"))
    } else {
        let home = env::var("HOME").unwrap_or_else(|_| "/root".into());
        PathBuf::from(home).join(".local/share/ohmyworkpanel")
    };
    let db_path = data_dir.join("ohmyworkpanel.sqlite3");

    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent).expect("create db data dir");
    }

    {
        ohmyworkpanel_lib::accounts::web_setup::initialize(&db_path, password, file)
            .expect("init database");
        ohmyworkpanel_lib::goals::service::recover_on_startup(&db_path)
            .expect("recover active goals");
        let conn = db::open_db(&db_path).expect("open database for Web signing key");
        ohmyworkpanel_lib::auth::initialize_web_signing_key(&conn)
            .expect("initialize Web signing key");
    }
    println!("DB: {}", db_path.display());

    // 启动时幂等重放已导入的 Agent 配置（开箱即用：缺失配置自动补写）。
    if let Err(e) = ohmyworkpanel_lib::agent_config::auto_apply_on_startup(&db_path) {
        eprintln!("Agent config auto-apply: {e}");
    }
    ohmyworkpanel_lib::reload_cli_adapter_manifests();

    let (tx, _) = broadcast::channel::<String>(256);

    // Create scheduler state with Web event sender
    let sched = SchedulerState {
        db_path: db_path.clone(),
        event_sender: EventSender::Web(tx.clone()),
        cancellations: Arc::new(Mutex::new(HashMap::new())),
        scheduling_groups: Arc::new(Mutex::new(HashSet::new())),
        live_sessions: Arc::new(Mutex::new(HashMap::new())),
    };

    let state = Arc::new(web::AppState {
        db_path: db_path.clone(),
        tx: tx.clone(),
        sched: sched.clone(),
        presence: Arc::new(ohmyworkpanel_lib::presence::PresenceRegistry::default()),
    });

    // Start background scheduler for agent runs
    web::start_scheduler_background(sched.clone());
    // Goal 自动推进：无 auto_advance 目标时为空转。
    tokio::spawn(ohmyworkpanel_lib::goals::autopilot_loop::run_forever(
        db_path.clone(),
        sched.clone(),
        std::time::Duration::from_secs(10),
    ));
    ohmyworkpanel_lib::keepalive::start_keepalive_loop(sched);
    ohmyworkpanel_lib::metrics::start_perf_loop(db_path.clone());

    // Codex Responses shim on :18888 — owned by this process (or reuse if already bound).
    let _codex_proxy = ohmyworkpanel_lib::codex_proxy::start_embedded().await;
    println!(
        "Codex proxy: port={} managed_sidecar={}",
        _codex_proxy.port(),
        _codex_proxy.managed_child()
    );

    let dist_dir = env::var("OHMYWORKPANEL_WEB_DIST").unwrap_or_else(|_| "../dist".to_string());
    println!("Static: {}", dist_dir);

    let index = format!("{}/index.html", dist_dir.trim_end_matches('/'));
    let app = web::build_router(state)
        .layer(CorsLayer::permissive())
        // SPA: unknown paths (e.g. /invite/{token}) serve index.html with 200
        // (not_found_service would force status 404 and break deep links)
        .fallback_service(ServeDir::new(&dist_dir).fallback(ServeFile::new(index)))
        .layer(middleware::from_fn(html_no_cache));

    let port = env::var("OHMYWORKPANEL_PORT").unwrap_or_else(|_| "8080".into());
    let host = if env::var("OHMYWORKPANEL_LOOPBACK_ONLY").as_deref() == Ok("1") {
        "127.0.0.1"
    } else {
        "0.0.0.0"
    };
    let addr = format!("{host}:{port}");
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .unwrap_or_else(|e| panic!("bind to {addr}: {e}"));
    let addr = listener.local_addr().expect("bound server address");
    println!("ohMyWorkPanel Web Server -> http://{addr}");
    // Log server start
    if let Ok(conn) = db::open_db(&db_path) {
        logger::info(
            &conn,
            "server",
            "ohMyWorkPanel Web Server started",
            Some(&format!("{{\"addr\":\"{}\"}}", addr)),
        );
    }
    axum::serve(listener, app).await.expect("serve");
}

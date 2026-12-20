mod auth;
mod backend;
mod model;
mod store;
mod sys;
mod web;

use anyhow::Result;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::net::TcpListener;
use web::{router, AppState};

#[tokio::main]
async fn main() -> Result<()> {
    let data_dir = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("data"));
    let store = store::Store::new(data_dir)?;
    let cfg = store.load_config()?;
    let listen_host = backend::resolve_listen_host(&cfg).unwrap_or_else(|_| "127.0.0.1".into());
    if let Err(err) = backend::ensure_web_firewall(&cfg, &listen_host) {
        eprintln!("web firewall: {err}");
    }

    let state = AppState {
        store,
        sessions: auth::Sessions::default(),
        flash: Arc::new(Mutex::new(None)),
    };
    let app = router(state);

    let local: SocketAddr = format!("127.0.0.1:{}", cfg.web_port).parse()?;
    let mesh: SocketAddr = format!("{}:{}", listen_host, cfg.web_port).parse()?;

    println!("local  http://127.0.0.1:{}", cfg.web_port);
    if listen_host != "127.0.0.1" {
        println!("mesh   http://{}:{}", listen_host, cfg.web_port);
    }

    let local_listener = TcpListener::bind(local).await?;
    let app_local = app.clone();
    tokio::spawn(async move {
        axum::serve(
            local_listener,
            app_local.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .ok();
    });

    if mesh != local {
        let mesh_listener = TcpListener::bind(mesh).await?;
        axum::serve(
            mesh_listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await?;
    } else {
        std::future::pending::<()>().await;
    }
    Ok(())
}

use crate::auth::{self, Sessions};
use crate::backend;
use crate::model::Route;
use crate::store::Store;
use axum::extract::{Form, Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct AppState {
    pub store: Store,
    pub sessions: Sessions,
    pub flash: Arc<Mutex<Option<String>>>,
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/setup", get(setup_page).post(setup_submit))
        .route("/login", get(login_page).post(login_submit))
        .route("/logout", post(logout))
        .route("/routes", post(add_route))
        .route("/routes/{name}/apply", post(apply_route))
        .route("/routes/{name}/remove", post(remove_route))
        .route("/routes/{name}/delete", post(delete_route))
        .with_state(state)
}

fn cookie_token(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    raw.split(';').find_map(|part| {
        let part = part.trim();
        part.strip_prefix("mf_session=")
            .map(|v| v.to_string())
    })
}

fn is_loopback(addr: SocketAddr) -> bool {
    addr.ip().is_loopback()
}

fn logged_in(state: &AppState, headers: &HeaderMap) -> bool {
    cookie_token(headers)
        .map(|t| state.sessions.contains(&t))
        .unwrap_or(false)
}

async fn index(
    State(state): State<AppState>,
    headers: HeaderMap,
    addr: axum::extract::ConnectInfo<SocketAddr>,
) -> Response {
    if !auth::password_is_set(&state.store).unwrap_or(false) {
        if is_loopback(addr.0) {
            return Redirect::to("/setup").into_response();
        }
        return Html(page("未初始化", "<p>请先在这台电脑本机打开 http://127.0.0.1:8780 设置密码。</p>")).into_response();
    }
    if !logged_in(&state, &headers) {
        return Redirect::to("/login").into_response();
    }
    match render_home(&state) {
        Ok(html) => Html(html).into_response(),
        Err(err) => Html(page("错误", &format!("<p>{}</p>", html_escape(&err.to_string())))).into_response(),
    }
}

async fn setup_page(
    State(state): State<AppState>,
    addr: axum::extract::ConnectInfo<SocketAddr>,
) -> Response {
    if !is_loopback(addr.0) {
        return (StatusCode::FORBIDDEN, "只能在本机设置密码").into_response();
    }
    if auth::password_is_set(&state.store).unwrap_or(false) {
        return Redirect::to("/login").into_response();
    }
    Html(page(
        "设置密码",
        r#"<form method="post" action="/setup">
        <label>新密码 <input type="password" name="password" minlength="6" required></label>
        <button type="submit">保存</button>
        </form>"#,
    ))
    .into_response()
}

#[derive(Deserialize)]
struct PasswordForm {
    password: String,
}

async fn setup_submit(
    State(state): State<AppState>,
    addr: axum::extract::ConnectInfo<SocketAddr>,
    Form(form): Form<PasswordForm>,
) -> Response {
    if !is_loopback(addr.0) {
        return (StatusCode::FORBIDDEN, "只能在本机设置密码").into_response();
    }
    if let Err(err) = auth::set_password(&state.store, &form.password) {
        return Html(page("设置密码", &format!("<p>{}</p>", html_escape(&err.to_string())))).into_response();
    }
    Redirect::to("/login").into_response()
}

async fn login_page(State(state): State<AppState>) -> Response {
    if !auth::password_is_set(&state.store).unwrap_or(false) {
        return Redirect::to("/setup").into_response();
    }
    Html(page(
        "登录",
        r#"<form method="post" action="/login">
        <label>密码 <input type="password" name="password" required></label>
        <button type="submit">登录</button>
        </form>"#,
    ))
    .into_response()
}

async fn login_submit(State(state): State<AppState>, Form(form): Form<PasswordForm>) -> Response {
    match auth::check_password(&state.store, &form.password) {
        Ok(true) => {
            let token = state.sessions.insert();
            let mut resp = Redirect::to("/").into_response();
            resp.headers_mut().insert(
                header::SET_COOKIE,
                format!("mf_session={token}; HttpOnly; SameSite=Strict; Path=/")
                    .parse()
                    .unwrap(),
            );
            resp
        }
        _ => Html(page("登录", "<p>密码不正确</p><p><a href=\"/login\">返回</a></p>")).into_response(),
    }
}

async fn logout(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(token) = cookie_token(&headers) {
        state.sessions.remove(&token);
    }
    let mut resp = Redirect::to("/login").into_response();
    resp.headers_mut().insert(
        header::SET_COOKIE,
        "mf_session=; Max-Age=0; Path=/".parse().unwrap(),
    );
    resp
}

#[derive(Deserialize)]
struct RouteForm {
    name: String,
    target_host: String,
    target_port: u16,
    listen_port: Option<u16>,
}

async fn add_route(State(state): State<AppState>, headers: HeaderMap, Form(form): Form<RouteForm>) -> Response {
    if !logged_in(&state, &headers) {
        return Redirect::to("/login").into_response();
    }
    let result = (|| -> anyhow::Result<()> {
        let mut cfg = state.store.load_config()?;
        let listen_port = form.listen_port.unwrap_or_else(|| cfg.next_listen_port());
        let route = Route {
            name: form.name.trim().to_string(),
            listen_host: String::new(),
            listen_port,
            target_host: form.target_host.trim().to_string(),
            target_port: form.target_port,
            enabled: true,
        };
        cfg.validate_new_route(&route, None).map_err(anyhow::Error::msg)?;
        cfg.routes.push(route);
        state.store.save_config(&cfg)?;
        Ok(())
    })();
    set_flash(&state, result.map(|_| "已添加机器，确认后请点应用。".into()));
    Redirect::to("/").into_response()
}

async fn apply_route(State(state): State<AppState>, headers: HeaderMap, Path(name): Path<String>) -> Response {
    if !logged_in(&state, &headers) {
        return Redirect::to("/login").into_response();
    }
    let result = (|| -> anyhow::Result<String> {
        let cfg = state.store.load_config()?;
        let route = cfg
            .routes
            .iter()
            .find(|r| r.name == name)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("找不到机器"))?;
        backend::apply_route(&cfg, &route)
    })();
    set_flash(&state, result);
    Redirect::to("/").into_response()
}

async fn remove_route(State(state): State<AppState>, headers: HeaderMap, Path(name): Path<String>) -> Response {
    if !logged_in(&state, &headers) {
        return Redirect::to("/login").into_response();
    }
    let result = (|| -> anyhow::Result<String> {
        let cfg = state.store.load_config()?;
        let route = cfg
            .routes
            .iter()
            .find(|r| r.name == name)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("找不到机器"))?;
        backend::remove_route(&cfg, &route)
    })();
    set_flash(&state, result);
    Redirect::to("/").into_response()
}

async fn delete_route(State(state): State<AppState>, headers: HeaderMap, Path(name): Path<String>) -> Response {
    if !logged_in(&state, &headers) {
        return Redirect::to("/login").into_response();
    }
    let result = (|| -> anyhow::Result<String> {
        let mut cfg = state.store.load_config()?;
        if let Some(route) = cfg.routes.iter().find(|r| r.name == name).cloned() {
            let _ = backend::remove_route(&cfg, &route);
        }
        cfg.routes.retain(|r| r.name != name);
        state.store.save_config(&cfg)?;
        Ok("已删除机器".into())
    })();
    set_flash(&state, result);
    Redirect::to("/").into_response()
}

fn set_flash(state: &AppState, result: anyhow::Result<String>) {
    let msg = match result {
        Ok(v) => v,
        Err(err) => err.to_string(),
    };
    *state.flash.lock().unwrap() = Some(msg);
}

fn render_home(state: &AppState) -> anyhow::Result<String> {
    let cfg = state.store.load_config()?;
    let report = backend::doctor(&cfg)?;
    let flash = state.flash.lock().unwrap().take().unwrap_or_default();
    let mut body = String::new();
    if !flash.is_empty() {
        body.push_str(&format!("<p class=\"flash\">{}</p>", html_escape(&flash)));
    }
    body.push_str(&format!(
        "<p>监听地址：{}　管理端口：{}　管理员权限：{}</p>",
        html_escape(&report.listen_host),
        cfg.web_port,
        if report.admin { "是" } else { "否，应用/拆除会失败" }
    ));
    if let Some(warn) = &report.firewall_warning {
        body.push_str(&format!("<p class=\"warn\">{}</p>", html_escape(warn)));
    }
    body.push_str("<table><tr><th>机器</th><th>入口</th><th>目标</th><th>规则</th><th>监听</th><th>上游</th><th>防火墙</th><th>操作</th></tr>");
    for route in &report.routes {
        body.push_str(&format!(
            "<tr><td>{}</td><td>{}</td><td>{}:{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>
            <form method=\"post\" action=\"/routes/{}/apply\"><button>应用</button></form>
            <form method=\"post\" action=\"/routes/{}/remove\"><button>拆除转发</button></form>
            <form method=\"post\" action=\"/routes/{}/delete\"><button>删除</button></form>
            <div class=\"hint\">配对：在目标机器本机执行<br><code>orca pair --mobile --address {}</code><br>不要把配对码发到聊天或仓库。</div>
            </td></tr>",
            html_escape(&route.name),
            html_escape(&route.advertised),
            html_escape(&route.target_host),
            route.target_port,
            yn(route.rule_present),
            yn(route.socket_listening),
            yn(route.upstream_reachable),
            yn(route.firewall_present),
            urlencoding(&route.name),
            urlencoding(&route.name),
            urlencoding(&route.name),
            html_escape(&route.advertised),
        ));
    }
    body.push_str("</table>");
    let next_port = cfg.next_listen_port();
    body.push_str(&format!(
        r#"<h2>添加机器</h2>
        <form method="post" action="/routes">
        <label>名称 <input name="name" required></label>
        <label>目标地址 <input name="target_host" required></label>
        <label>目标端口 <input name="target_port" type="number" value="6768" required></label>
        <label>监听端口 <input name="listen_port" type="number" value="{next_port}" required></label>
        <button type="submit">添加</button>
        </form>
        <form method="post" action="/logout"><button type="submit">退出</button></form>"#
    ));
    Ok(page("转发管理", &body))
}

fn yn(v: bool) -> &'static str {
    if v { "是" } else { "否" }
}

fn page(title: &str, body: &str) -> String {
    format!(
        "<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>{}</title>
        <style>
        body{{font-family:Segoe UI,sans-serif;margin:24px;line-height:1.45}}
        table{{border-collapse:collapse;width:100%;margin:16px 0}}
        th,td{{border:1px solid #ccc;padding:8px;vertical-align:top}}
        label{{display:block;margin:8px 0}}
        input{{padding:6px;width:min(360px,100%)}}
        button{{margin:4px 4px 4px 0;padding:6px 10px}}
        .flash{{background:#eef6ff;padding:8px}}
        .warn{{background:#fff4d6;padding:8px}}
        .hint{{font-size:12px;color:#444;margin-top:8px}}
        form{{display:inline}}
        </style></head><body><h1>{}</h1>{}</body></html>",
        html_escape(title),
        html_escape(title),
        body
    )
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn urlencoding(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' => c.to_string(),
            _ => format!("%{:02X}", c as u32),
        })
        .collect()
}

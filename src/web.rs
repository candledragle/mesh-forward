use crate::auth::{self, Sessions};
use crate::backend::{self, RouteStatus};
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
    pub flash: Arc<Mutex<Option<(bool, String)>>>,
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/assets/app.css", get(app_css))
        .route("/setup", get(setup_page).post(setup_submit))
        .route("/login", get(login_page).post(login_submit))
        .route("/logout", post(logout))
        .route("/routes", post(add_route))
        .route("/routes/{name}/target", post(update_target))
        .route("/routes/{name}/apply", post(apply_route))
        .route("/routes/{name}/remove", post(remove_route))
        .route("/routes/{name}/delete", post(delete_route))
        .with_state(state)
}

async fn app_css() -> Response {
    (
        [
            (header::CONTENT_TYPE, "text/css; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=600"),
        ],
        include_str!("../assets/app.css"),
    )
        .into_response()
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
        let web_port = state
            .store
            .load_config()
            .map(|cfg| cfg.web_port)
            .unwrap_or(8780);
        let body = format!(
            r#"<div class="notice">
            <p>管理密码尚未设置，暂时无法从远程访问。</p>
            <p>请在这台电脑本机打开 <code>http://127.0.0.1:{web_port}</code> 完成首次密码设置。</p>
            </div>"#
        );
        return Html(layout(
            "未初始化",
            &auth_page("未初始化", "请先在电脑本机设置管理密码", &body),
        ))
        .into_response();
    }
    if !logged_in(&state, &headers) {
        return Redirect::to("/login").into_response();
    }
    match render_home(&state) {
        Ok(html) => Html(html).into_response(),
        Err(err) => Html(layout(
            "出错了",
            &auth_page(
                "出错了",
                "读取转发状态时发生错误",
                &format!(
                    r#"<p class="error-text">{}</p><p class="notice"><a href="/">返回管理台</a></p>"#,
                    html_escape(&err.to_string())
                ),
            ),
        ))
        .into_response(),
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
    Html(layout(
        "设置密码",
        &auth_page(
            "设置管理密码",
            "首次使用，请设置至少 6 位的管理密码",
            &setup_form(None),
        ),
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
        return Html(layout(
            "设置密码",
            &auth_page(
                "设置管理密码",
                "首次使用，请设置至少 6 位的管理密码",
                &setup_form(Some(&err.to_string())),
            ),
        ))
        .into_response();
    }
    Redirect::to("/login").into_response()
}

async fn login_page(State(state): State<AppState>) -> Response {
    if !auth::password_is_set(&state.store).unwrap_or(false) {
        return Redirect::to("/setup").into_response();
    }
    Html(layout(
        "登录",
        &auth_page("登录管理台", "输入管理密码以继续", &login_form(None)),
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
        _ => Html(layout(
            "登录",
            &auth_page(
                "登录管理台",
                "输入管理密码以继续",
                &login_form(Some("密码不正确，请重试。")),
            ),
        ))
        .into_response(),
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

#[derive(Deserialize)]
struct TargetForm {
    target_host: String,
}

async fn update_target(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(name): Path<String>,
    Form(form): Form<TargetForm>,
) -> Response {
    if !logged_in(&state, &headers) {
        return Redirect::to("/login").into_response();
    }
    let result = (|| -> anyhow::Result<String> {
        let target_host = form.target_host.trim().to_string();
        crate::model::AppConfig::validate_target_host(&target_host).map_err(anyhow::Error::msg)?;
        let mut cfg = state.store.load_config()?;
        let route = cfg
            .routes
            .iter_mut()
            .find(|r| r.name == name)
            .ok_or_else(|| anyhow::anyhow!("找不到机器"))?;
        route.target_host = target_host;
        state.store.save_config(&cfg)?;
        Ok("已保存新的目标地址，确认后请点应用。".into())
    })();
    set_flash(&state, result);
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
    let ok = result.is_ok();
    let msg = match result {
        Ok(v) => v,
        Err(err) => err.to_string(),
    };
    *state.flash.lock().unwrap() = Some((ok, msg));
}

fn render_home(state: &AppState) -> anyhow::Result<String> {
    let cfg = state.store.load_config()?;
    let report = backend::doctor(&cfg)?;
    let flash = state.flash.lock().unwrap().take();

    let mut main = String::new();

    if let Some((ok, msg)) = flash {
        let (class, icon) = if ok { ("ok", "✓") } else { ("err", "✕") };
        main.push_str(&format!(
            r#"<div class="flash {class}"><span class="flash-icon">{icon}</span><span>{msg}</span></div>"#,
            class = class,
            icon = icon,
            msg = html_escape(&msg),
        ));
    }

    if let Some(warn) = &report.firewall_warning {
        main.push_str(&format!(
            r#"<div class="flash warn"><span class="flash-icon">!</span><span>{}</span></div>"#,
            html_escape(warn),
        ));
    }

    let mut routes_html = String::new();
    if report.routes.is_empty() {
        routes_html.push_str(
            r#"<div class="empty">还没有添加机器，在下方填写目标地址和监听端口即可创建第一条转发。</div>"#,
        );
    } else {
        routes_html.push_str(r#"<div class="routes">"#);
        for route in &report.routes {
            routes_html.push_str(&render_route(route));
        }
        routes_html.push_str("</div>");
    }

    let next_port = cfg.next_listen_port();
    main.push_str(&format!(
        r#"<section class="card">
  <div class="card-head"><h2>转发机器</h2><span class="card-sub">共 {count} 台</span></div>
  {routes}
</section>
<section class="card">
  <div class="card-head"><h2>添加机器</h2><span class="card-sub">把本机组网地址的监听端口转发到目标机器</span></div>
  <form method="post" action="/routes">
    <div class="form-grid">
      <div class="field"><label for="name">名称</label><input id="name" name="name" required placeholder="例如 office-mac"></div>
      <div class="field"><label for="target_host">目标地址</label><input id="target_host" name="target_host" required placeholder="例如 192.168.1.24"></div>
      <div class="field"><label for="target_port">目标端口</label><input id="target_port" name="target_port" type="number" value="6768" min="1" max="65535" required></div>
      <div class="field"><label for="listen_port">监听端口</label><input id="listen_port" name="listen_port" type="number" value="{next_port}" min="1" max="65535" required></div>
    </div>
    <div class="form-actions">
      <button class="btn btn-primary" type="submit">添加机器</button>
      <span class="note">添加后需在机器卡片上点击「应用」，才会真正建立转发与防火墙规则。</span>
    </div>
  </form>
</section>"#,
        count = report.routes.len(),
        routes = routes_html,
        next_port = next_port,
    ));

    let listen_label = if report.listen_host.is_empty() {
        "未找到监听地址".to_string()
    } else {
        format!("监听 {}:{}", report.listen_host, cfg.web_port)
    };
    let listen_class = if report.listen_host.is_empty() { "bad" } else { "ok" };
    let mesh_label = match &report.mesh_ip {
        Some(ip) => format!("组网 IP {}", ip),
        None => format!("组网 IP 未找到（{}）", cfg.mesh_interface),
    };
    let mesh_class = if report.mesh_ip.is_some() { "ok" } else { "bad" };
    let helper_chip = if report.iphlpsvc.eq_ignore_ascii_case("Running") {
        r#"<span class="chip ok"><i class="dot"></i>IP Helper 运行中</span>"#
    } else {
        r#"<span class="chip bad"><i class="dot"></i>IP Helper 异常</span>"#
    };
    let admin_chip = if report.admin {
        r#"<span class="chip ok"><i class="dot"></i>管理员权限</span>"#
    } else {
        r#"<span class="chip bad"><i class="dot"></i>非管理员 · 应用/拆除会失败</span>"#
    };

    let topbar = format!(
        r#"<header class="topbar">
  <div class="topbar-inner">
    <div class="brand">
      <h1>Mesh Forward</h1>
      <p>组网端口转发管理台</p>
    </div>
    <div class="topbar-right">
      <div class="chips">
        <span class="chip {listen_class}"><i class="dot"></i>{listen}</span>
        <span class="chip {mesh_class}"><i class="dot"></i>{mesh}</span>
        {helper}
        {admin}
      </div>
      <form method="post" action="/logout"><button class="btn btn-top" type="submit">退出</button></form>
    </div>
  </div>
</header>"#,
        listen_class = listen_class,
        listen = html_escape(&listen_label),
        mesh_class = mesh_class,
        mesh = html_escape(&mesh_label),
        helper = helper_chip,
        admin = admin_chip,
    );

    Ok(layout(
        "转发管理",
        &format!(r#"{topbar}<main class="container">{main}</main>"#),
    ))
}

fn render_route(route: &RouteStatus) -> String {
    let badge = if route.enabled {
        r#"<span class="badge ok">已启用</span>"#
    } else {
        r#"<span class="badge off">已停用</span>"#
    };
    let checks = [
        ("转发规则", route.rule_present),
        ("端口监听", route.socket_listening),
        ("上游可达", route.upstream_reachable),
        ("防火墙", route.firewall_present),
    ];
    let mut checks_html = String::new();
    for (label, ok) in checks {
        let (cls, text) = if ok { ("ok", "✓ 正常") } else { ("bad", "✕ 未就绪") };
        checks_html.push_str(&format!(
            r#"<div class="check"><span>{label}</span><span class="pill {cls}">{text}</span></div>"#
        ));
    }
    let name = html_escape(&route.name);
    let encoded = urlencoding(&route.name);
    let advertised = html_escape(&route.advertised);
    let target = html_escape(&format!("{}:{}", route.target_host, route.target_port));
    format!(
        r#"<article class="route">
  <div class="route-head">
    <div class="route-name">{name}{badge}</div>
    <div class="route-flow">
      <span class="endpoint">{advertised}</span>
      <span class="arrow">→</span>
      <span class="endpoint">{target}</span>
    </div>
  </div>
  <div class="checks">{checks}</div>
  <form class="route-edit" method="post" action="/routes/{encoded}/target">
    <div class="field">
      <label for="target-{encoded}">目标地址</label>
      <input id="target-{encoded}" name="target_host" value="{target_host}" required>
    </div>
    <button class="btn btn-ghost" type="submit">保存地址</button>
    <span class="note">只保存配置。点「应用」后，转发才会改到新地址。</span>
  </form>
  <div class="route-actions">
    <form method="post" action="/routes/{encoded}/apply"><button class="btn btn-primary" type="submit">应用</button></form>
    <form method="post" action="/routes/{encoded}/remove"><button class="btn btn-ghost" type="submit">拆除转发</button></form>
    <form method="post" action="/routes/{encoded}/delete"><button class="btn btn-danger" type="submit">删除</button></form>
  </div>
  <div class="hint">
    <span>配对：在目标机器本机执行以下命令，配对码等同于密码，勿发到聊天或仓库。</span>
    <code>orca pair --mobile --address {advertised}</code>
  </div>
</article>"#,
        name = name,
        badge = badge,
        advertised = advertised,
        target = target,
        target_host = html_escape(&route.target_host),
        checks = checks_html,
        encoded = encoded,
    )
}

fn setup_form(error: Option<&str>) -> String {
    let mut html = String::new();
    if let Some(err) = error {
        html.push_str(&format!(
            r#"<p class="error-text">{}</p>"#,
            html_escape(err)
        ));
    }
    html.push_str(
        r#"<form method="post" action="/setup">
  <div class="field">
    <label for="password">新密码</label>
    <input id="password" type="password" name="password" minlength="6" autocomplete="new-password" placeholder="至少 6 位" required autofocus>
  </div>
  <button class="btn btn-primary btn-block" type="submit">保存密码</button>
</form>"#,
    );
    html
}

fn login_form(error: Option<&str>) -> String {
    let mut html = String::new();
    if let Some(err) = error {
        html.push_str(&format!(
            r#"<p class="error-text">{}</p>"#,
            html_escape(err)
        ));
    }
    html.push_str(
        r#"<form method="post" action="/login">
  <div class="field">
    <label for="password">管理密码</label>
    <input id="password" type="password" name="password" autocomplete="current-password" required autofocus>
  </div>
  <button class="btn btn-primary btn-block" type="submit">登录</button>
</form>"#,
    );
    html
}

fn layout(title: &str, body: &str) -> String {
    format!(
        "<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>{title}</title><link rel=\"stylesheet\" href=\"/assets/app.css\"></head><body>{body}</body></html>",
        title = html_escape(title),
        body = body,
    )
}

fn auth_page(title: &str, subtitle: &str, body: &str) -> String {
    format!(
        r#"<div class="auth-wrap">
  <div class="auth-card">
    <div class="auth-brand">
      <div class="auth-logo">MF</div>
      <div><h1>{title}</h1><p class="sub">{subtitle}</p></div>
    </div>
    {body}
    <p class="auth-foot">Mesh Forward · 组网端口转发管理台</p>
  </div>
</div>"#,
        title = html_escape(title),
        subtitle = html_escape(subtitle),
        body = body,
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

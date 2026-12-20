use crate::model::{AppConfig, Route};
use crate::sys::{self, detect_iface_ipv4};
use anyhow::{anyhow, Result};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct RouteStatus {
    pub name: String,
    pub listen_host: String,
    pub listen_port: u16,
    pub target_host: String,
    pub target_port: u16,
    pub enabled: bool,
    pub advertised: String,
    pub rule_present: bool,
    pub socket_listening: bool,
    pub upstream_reachable: bool,
    pub firewall_present: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct DoctorReport {
    pub admin: bool,
    pub mesh_ip: Option<String>,
    pub listen_host: String,
    pub iphlpsvc: String,
    pub firewall_domain: String,
    pub firewall_private: String,
    pub firewall_public: String,
    pub firewall_warning: Option<String>,
    pub routes: Vec<RouteStatus>,
}

pub fn resolve_listen_host(cfg: &AppConfig) -> Result<String> {
    if !cfg.listen_host.trim().is_empty() {
        return Ok(cfg.listen_host.trim().to_string());
    }
    detect_iface_ipv4(&cfg.mesh_interface)
        .ok_or_else(|| anyhow!("找不到网卡 {} 的 IPv4 地址", cfg.mesh_interface))
}

pub fn effective_route_host(cfg: &AppConfig, route: &Route) -> Result<String> {
    if !route.listen_host.trim().is_empty() {
        Ok(route.listen_host.trim().to_string())
    } else {
        resolve_listen_host(cfg)
    }
}

pub fn list_portproxy() -> Vec<(String, u16, String, u16)> {
    let out = sys::run_allow_fail("netsh", &["interface", "portproxy", "show", "v4tov4"]);
    let mut rows = Vec::new();
    for line in out.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 4
            && parts[0].parse::<std::net::Ipv4Addr>().is_ok()
            && parts[2].parse::<std::net::Ipv4Addr>().is_ok()
        {
            if let (Ok(lp), Ok(tp)) = (parts[1].parse::<u16>(), parts[3].parse::<u16>()) {
                rows.push((parts[0].to_string(), lp, parts[2].to_string(), tp));
            }
        }
    }
    rows
}

pub fn firewall_rule_name(cfg: &AppConfig, port: u16) -> String {
    format!("{} {}", cfg.firewall_prefix, port)
}

pub fn firewall_present(cfg: &AppConfig, port: u16) -> bool {
    let name = firewall_rule_name(cfg, port);
    let out = sys::run_allow_fail(
        "netsh",
        &["advfirewall", "firewall", "show", "rule", &format!("name={name}")],
    );
    if out.contains(&name) {
        return true;
    }
    let existing = sys::run_allow_fail(
        "powershell",
        &[
            "-NoProfile",
            "-Command",
            &format!(
                "Get-NetFirewallPortFilter | Where-Object {{ $_.LocalPort -eq '{port}' }} | ForEach-Object {{ ($_ | Get-NetFirewallRule).Enabled }}"
            ),
        ],
    );
    existing.lines().any(|line| line.trim().eq_ignore_ascii_case("True"))
}

pub fn route_status(cfg: &AppConfig, route: &Route) -> Result<RouteStatus> {
    let listen_host = effective_route_host(cfg, route)?;
    let proxies = list_portproxy();
    let rule_present = proxies.iter().any(|(lh, lp, th, tp)| {
        lh == &listen_host
            && *lp == route.listen_port
            && th == &route.target_host
            && *tp == route.target_port
    });
    Ok(RouteStatus {
        name: route.name.clone(),
        listen_host: listen_host.clone(),
        listen_port: route.listen_port,
        target_host: route.target_host.clone(),
        target_port: route.target_port,
        enabled: route.enabled,
        advertised: format!("{}:{}", listen_host, route.listen_port),
        rule_present,
        socket_listening: sys::is_listening(&listen_host, route.listen_port),
        upstream_reachable: sys::tcp_open(&route.target_host, route.target_port, 800),
        firewall_present: firewall_present(cfg, route.listen_port),
    })
}

pub fn doctor(cfg: &AppConfig) -> Result<DoctorReport> {
    let mesh_ip = detect_iface_ipv4(&cfg.mesh_interface);
    let listen_host = resolve_listen_host(cfg).unwrap_or_default();
    let iphlpsvc = sys::run_allow_fail("sc", &["query", "iphlpsvc"]);
    let profiles = sys::run_allow_fail(
        "powershell",
        &[
            "-NoProfile",
            "-Command",
            "Get-NetFirewallProfile | ForEach-Object { $_.Name + '=' + $_.Enabled }",
        ],
    );
    let domain = profile_value(&profiles, "Domain");
    let private = profile_value(&profiles, "Private");
    let public = profile_value(&profiles, "Public");
    let mut warnings = Vec::new();
    if cfg.allowed_sources_value().is_err() {
        warnings.push("尚未填写 allowed_sources，应用转发前请先在 data\\config.toml 中填写来源网段。".to_string());
    }
    if private.eq_ignore_ascii_case("False") || public.eq_ignore_ascii_case("False") {
        warnings.push("Private/Public 防火墙当前关闭，来源限制规则这时不会真正生效。".into());
    }
    let firewall_warning = if warnings.is_empty() {
        None
    } else {
        Some(warnings.join(" "))
    };
    let mut routes = Vec::new();
    for route in &cfg.routes {
        routes.push(route_status(cfg, route)?);
    }
    Ok(DoctorReport {
        admin: sys::is_admin(),
        mesh_ip,
        listen_host,
        iphlpsvc: if iphlpsvc.contains("RUNNING") {
            "Running".into()
        } else {
            iphlpsvc
        },
        firewall_domain: domain,
        firewall_private: private,
        firewall_public: public,
        firewall_warning,
        routes,
    })
}

fn profile_value(text: &str, name: &str) -> String {
    text.lines()
        .find(|l| l.starts_with(&format!("{name}=")))
        .map(|l| l.split('=').nth(1).unwrap_or("").trim().to_string())
        .unwrap_or_else(|| "unknown".into())
}

pub fn apply_route(cfg: &AppConfig, route: &Route) -> Result<String> {
    if !sys::is_admin() {
        return Err(anyhow!("需要以管理员身份运行，才能改转发和防火墙"));
    }
    let listen_host = effective_route_host(cfg, route)?;
    if !route.enabled {
        return remove_route(cfg, route);
    }
    cfg.allowed_sources_value().map_err(anyhow::Error::msg)?;
    let proxies = list_portproxy();
    if let Some((lh, lp, th, tp)) = proxies.iter().find(|(_, lp, _, _)| *lp == route.listen_port) {
        let same = lh == &listen_host && th == &route.target_host && *tp == route.target_port;
        if !same && lh != &listen_host {
            return Err(anyhow!(
                "端口 {} 已有其他转发 {}:{} -> {}:{}，拒绝覆盖",
                lp,
                lh,
                lp,
                th,
                tp
            ));
        }
        if !same {
            // Same listen address, but the saved target changed. Replace the old forward.
            sys::run(
                "netsh",
                &[
                    "interface",
                    "portproxy",
                    "delete",
                    "v4tov4",
                    &format!("listenaddress={listen_host}"),
                    &format!("listenport={}", route.listen_port),
                ],
            )?;
            add_portproxy(&listen_host, route)?;
        }
    } else {
        add_portproxy(&listen_host, route)?;
    }
    if !sys::is_listening(&listen_host, route.listen_port) {
        // Rule exists but socket missing: delete and add again.
        let _ = sys::run(
            "netsh",
            &[
                "interface",
                "portproxy",
                "delete",
                "v4tov4",
                &format!("listenaddress={listen_host}"),
                &format!("listenport={}", route.listen_port),
            ],
        );
        sys::run(
            "netsh",
            &[
                "interface",
                "portproxy",
                "add",
                "v4tov4",
                &format!("listenaddress={listen_host}"),
                &format!("listenport={}", route.listen_port),
                &format!("connectaddress={}", route.target_host),
                &format!("connectport={}", route.target_port),
            ],
        )?;
    }
    ensure_firewall(cfg, &listen_host, route.listen_port)?;
    Ok(format!(
        "已应用 {} -> {}:{}",
        format!("{}:{}", listen_host, route.listen_port),
        route.target_host,
        route.target_port
    ))
}

fn add_portproxy(listen_host: &str, route: &Route) -> Result<()> {
    sys::run(
        "netsh",
        &[
            "interface",
            "portproxy",
            "add",
            "v4tov4",
            &format!("listenaddress={listen_host}"),
            &format!("listenport={}", route.listen_port),
            &format!("connectaddress={}", route.target_host),
            &format!("connectport={}", route.target_port),
        ],
    )?;
    Ok(())
}

pub fn remove_route(cfg: &AppConfig, route: &Route) -> Result<String> {
    if !sys::is_admin() {
        return Err(anyhow!("需要以管理员身份运行，才能改转发和防火墙"));
    }
    let listen_host = effective_route_host(cfg, route)?;
    let _ = sys::run(
        "netsh",
        &[
            "interface",
            "portproxy",
            "delete",
            "v4tov4",
            &format!("listenaddress={listen_host}"),
            &format!("listenport={}", route.listen_port),
        ],
    );
    let name = firewall_rule_name(cfg, route.listen_port);
    let _ = sys::run(
        "netsh",
        &[
            "advfirewall",
            "firewall",
            "delete",
            "rule",
            &format!("name={name}"),
        ],
    );
    Ok(format!("已拆除 {}:{}", listen_host, route.listen_port))
}

fn ensure_firewall(cfg: &AppConfig, listen_host: &str, port: u16) -> Result<()> {
    let name = firewall_rule_name(cfg, port);
    if firewall_present(cfg, port) {
        return Ok(());
    }
    let allowed_sources = cfg.allowed_sources_value().map_err(anyhow::Error::msg)?;
    sys::run(
        "netsh",
        &[
            "advfirewall",
            "firewall",
            "add",
            "rule",
            &format!("name={name}"),
            "dir=in",
            "action=allow",
            "protocol=TCP",
            &format!("localip={listen_host}"),
            &format!("localport={port}"),
            &format!("remoteip={allowed_sources}"),
        ],
    )?;
    Ok(())
}

pub fn ensure_web_firewall(cfg: &AppConfig, listen_host: &str) -> Result<()> {
    if !sys::is_admin() {
        return Ok(());
    }
    let name = format!("{} web {}", cfg.firewall_prefix, cfg.web_port);
    let out = sys::run_allow_fail(
        "netsh",
        &["advfirewall", "firewall", "show", "rule", &format!("name={name}")],
    );
    if out.contains(&name) {
        return Ok(());
    }
    let allowed_sources = match cfg.allowed_sources_value() {
        Ok(value) => value,
        Err(_) => return Ok(()),
    };
    sys::run(
        "netsh",
        &[
            "advfirewall",
            "firewall",
            "add",
            "rule",
            &format!("name={name}"),
            "dir=in",
            "action=allow",
            "protocol=TCP",
            &format!("localip={listen_host}"),
            &format!("localport={}", cfg.web_port),
            &format!("remoteip={allowed_sources}"),
        ],
    )?;
    Ok(())
}

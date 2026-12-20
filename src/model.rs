use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default = "default_mesh_interface")]
    pub mesh_interface: String,
    #[serde(default)]
    pub listen_host: String,
    #[serde(default = "default_web_port")]
    pub web_port: u16,
    #[serde(default = "default_allowed_sources")]
    pub allowed_sources: String,
    #[serde(default = "default_reserved_ports")]
    pub reserved_ports: Vec<u16>,
    #[serde(default = "default_firewall_prefix")]
    pub firewall_prefix: String,
    #[serde(default)]
    pub routes: Vec<Route>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Route {
    pub name: String,
    #[serde(default)]
    pub listen_host: String,
    pub listen_port: u16,
    pub target_host: String,
    pub target_port: u16,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AuthFile {
    pub password_hash: String,
}

fn default_mesh_interface() -> String {
    "OrayBoxVpnEnt".into()
}
fn default_web_port() -> u16 {
    8780
}
fn default_allowed_sources() -> String {
    String::new()
}
fn default_reserved_ports() -> Vec<u16> {
    vec![6768]
}
fn default_firewall_prefix() -> String {
    "MeshForward".into()
}
fn default_true() -> bool {
    true
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            mesh_interface: default_mesh_interface(),
            listen_host: String::new(),
            web_port: default_web_port(),
            allowed_sources: default_allowed_sources(),
            reserved_ports: default_reserved_ports(),
            firewall_prefix: default_firewall_prefix(),
            routes: Vec::new(),
        }
    }
}

impl AppConfig {
    pub fn validate_new_route(&self, route: &Route, ignore_name: Option<&str>) -> Result<(), String> {
        if route.name.trim().is_empty() {
            return Err("机器名称不能为空".into());
        }
        if self.reserved_ports.contains(&route.listen_port) || route.listen_port == self.web_port {
            return Err(format!("端口 {} 已保留", route.listen_port));
        }
        if self.routes.iter().any(|r| {
            r.listen_port == route.listen_port && ignore_name.map(|n| n != r.name).unwrap_or(true)
        }) {
            return Err(format!("端口 {} 已被其他机器占用", route.listen_port));
        }
        if self.routes.iter().any(|r| {
            r.name.eq_ignore_ascii_case(&route.name) && ignore_name.map(|n| n != r.name).unwrap_or(true)
        }) {
            return Err("机器名称已存在".into());
        }
        Ok(())
    }

    pub fn validate_target_host(target_host: &str) -> Result<(), String> {
        let value = target_host.trim();
        if value.is_empty() {
            return Err("目标地址不能为空".into());
        }
        if value.parse::<std::net::Ipv4Addr>().is_err() {
            return Err("目标地址必须是 IPv4 地址".into());
        }
        Ok(())
    }

    pub fn allowed_sources_value(&self) -> Result<&str, String> {
        let value = self.allowed_sources.trim();
        if value.is_empty() {
            Err("请先在 data\\config.toml 填写 allowed_sources".into())
        } else {
            Ok(value)
        }
    }

    pub fn next_listen_port(&self) -> u16 {
        let mut port = 6769;
        loop {
            let used = self.reserved_ports.contains(&port)
                || port == self.web_port
                || self.routes.iter().any(|r| r.listen_port == port);
            if !used {
                return port;
            }
            port = port.saturating_add(1);
            if port == u16::MAX {
                return 6769;
            }
        }
    }
}

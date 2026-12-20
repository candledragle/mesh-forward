use anyhow::{anyhow, Result};
use std::net::{TcpStream, ToSocketAddrs};
use std::process::Command;
use std::time::Duration;

pub fn run(cmd: &str, args: &[&str]) -> Result<String> {
    let output = Command::new(cmd).args(args).output()?;
    let stdout = decode_windows(&output.stdout);
    let stderr = decode_windows(&output.stderr);
    if !output.status.success() {
        return Err(anyhow!(
            "{} {:?} failed: {} {}",
            cmd,
            args,
            stdout.trim(),
            stderr.trim()
        ));
    }
    Ok(stdout)
}

pub fn run_allow_fail(cmd: &str, args: &[&str]) -> String {
    match Command::new(cmd).args(args).output() {
        Ok(output) => {
            let mut text = decode_windows(&output.stdout);
            if !output.stderr.is_empty() {
                text.push_str(&decode_windows(&output.stderr));
            }
            text
        }
        Err(err) => err.to_string(),
    }
}

fn decode_windows(bytes: &[u8]) -> String {
    if let Ok(text) = String::from_utf8(bytes.to_vec()) {
        return text;
    }
    encoding_fallback(bytes)
}

fn encoding_fallback(bytes: &[u8]) -> String {
    bytes.iter().map(|b| *b as char).collect()
}

pub fn detect_iface_ipv4(alias: &str) -> Option<String> {
    let script = format!(
        "(Get-NetIPAddress -AddressFamily IPv4 -InterfaceAlias '{}' -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty IPAddress)",
        alias.replace('\'', "''")
    );
    let out = run_allow_fail(
        "powershell",
        &["-NoProfile", "-Command", &script],
    );
    let ip = out.trim();
    if ip.parse::<std::net::Ipv4Addr>().is_ok() {
        Some(ip.to_string())
    } else {
        None
    }
}

pub fn is_admin() -> bool {
    let out = run_allow_fail(
        "powershell",
        &[
            "-NoProfile",
            "-Command",
            "([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)",
        ],
    );
    out.trim().eq_ignore_ascii_case("True")
}

pub fn tcp_open(host: &str, port: u16, timeout_ms: u64) -> bool {
    let addr = format!("{host}:{port}");
    let Ok(mut addrs) = addr.to_socket_addrs() else {
        return false;
    };
    let Some(sock) = addrs.next() else {
        return false;
    };
    TcpStream::connect_timeout(&sock, Duration::from_millis(timeout_ms)).is_ok()
}

pub fn is_listening(host: &str, port: u16) -> bool {
    let out = run_allow_fail("netstat", &["-ano"]);
    let needle = format!("{host}:{port}");
    out.lines().any(|line| {
        let upper = line.to_uppercase();
        upper.contains("LISTENING") && line.contains(&needle)
    })
}


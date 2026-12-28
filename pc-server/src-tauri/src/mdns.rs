use anyhow::Result;
use mdns_sd::{ServiceDaemon, ServiceInfo};
use std::collections::HashMap;
use std::net::IpAddr;

pub const MDNS_SERVICE_TYPE: &str = "_virtualtablet._tcp.local.";

pub struct MdnsAdvertiser {
    daemon: ServiceDaemon,
    fullname: String,
}

impl MdnsAdvertiser {
    pub fn start(
        server_name: &str,
        server_id: &str,
        fingerprint: &str,
        port: u16,
        lan_ips: &[IpAddr],
    ) -> Result<Self> {
        let daemon = ServiceDaemon::new()?;
        let instance_name = format!(
            "{}-{}",
            sanitize_instance(server_name),
            &server_id[..8.min(server_id.len())]
        );
        let host_label = format!("{}.local.", sanitize_instance(server_name));

        let mut props = HashMap::new();
        props.insert("server_id".to_string(), server_id.to_string());
        props.insert("fp".to_string(), fingerprint.to_string());
        props.insert("app".to_string(), "OpenTabletLink".to_string());
        props.insert("ver".to_string(), "1.0.0".to_string());

        let ip_list: Vec<IpAddr> = lan_ips.iter().copied().filter(|ip| ip.is_ipv4()).collect();
        let info = ServiceInfo::new(
            MDNS_SERVICE_TYPE,
            &instance_name,
            &host_label,
            ip_list.as_slice(),
            port,
            Some(props),
        )?;
        let fullname = info.get_fullname().to_string();
        daemon.register(info)?;
        tracing::info!(
            service = MDNS_SERVICE_TYPE,
            instance = %instance_name,
            port = port,
            ips = ?ip_list,
            "mdns: advertising service"
        );
        Ok(Self { daemon, fullname })
    }

    pub fn shutdown(&self) {
        let _ = self.daemon.unregister(&self.fullname);
        let _ = self.daemon.shutdown();
    }
}

impl Drop for MdnsAdvertiser {
    fn drop(&mut self) {
        self.shutdown();
    }
}

pub fn discover_lan_ipv4s() -> Vec<IpAddr> {
    let mut ips = Vec::new();
    if let Ok(ifaces) = local_ip_address::list_afinet_netifas() {
        for (_name, ip) in ifaces {
            if let IpAddr::V4(v4) = ip {
                // Skip loopback (127.x) and link-local APIPA (169.254.x)
                if !v4.is_loopback() && !v4.is_link_local() && !v4.is_unspecified() {
                    if !ips.contains(&ip) {
                        ips.push(ip);
                    }
                }
            }
        }
    }
    // Prefer standard RFC1918 LAN addresses first (192.168.*, 10.*, 172.16-31.*)
    ips.sort_by_key(|ip| match ip {
        IpAddr::V4(v4) if v4.octets()[0] == 192 && v4.octets()[1] == 168 => 0,
        IpAddr::V4(v4) if v4.octets()[0] == 10 => 1,
        IpAddr::V4(v4) if v4.octets()[0] == 172 && (16..=31).contains(&v4.octets()[1]) => 2,
        _ => 3,
    });
    ips
}

fn sanitize_instance(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('-');
    if trimmed.is_empty() {
        "OpenTabletLink-PC".to_string()
    } else {
        trimmed.chars().take(32).collect()
    }
}

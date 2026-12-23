//! The proxy this computer is set to reach the network through, for what is
//! downloaded to go by it, as in the user's browser.
//!
//! One given by a script isn't known: running it takes a browser.

/// Where the environment names one, the closest first. It is the user's own
/// choice, for programs: before the system's.
const NAMED: [&str; 6] = [
    "HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy", "HTTP_PROXY", "http_proxy",
];

/// The address of the proxy, when there is one.
pub fn address() -> Option<String> {
    NAMED
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|address| !address.trim().is_empty()))
        .or_else(system)
}

#[cfg(windows)]
fn system() -> Option<String> {
    let settings = windows_registry::CURRENT_USER
        .open(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings")
        .ok()?;
    let used = settings.get_u32("ProxyEnable").is_ok_and(|used| used != 0);
    used.then(|| settings.get_string("ProxyServer").ok()).flatten().and_then(|kept| of_windows(&kept))
}

#[cfg(target_os = "macos")]
fn system() -> Option<String> {
    let told = std::process::Command::new("/usr/sbin/scutil")
        .arg("--proxy")
        .stdin(std::process::Stdio::null())
        .output()
        .ok()?;
    of_mac(&String::from_utf8_lossy(&told.stdout))
}

#[cfg(not(any(windows, target_os = "macos")))]
fn system() -> Option<String> {
    None
}

/// As Windows keeps it: an address for everything, or one for each protocol.
#[cfg_attr(not(windows), allow(dead_code))]
fn of_windows(kept: &str) -> Option<String> {
    let of = |protocol: &str| {
        kept.split([';', ' ']).find_map(|one| one.trim().strip_prefix(protocol)?.strip_prefix('='))
    };
    let address = if kept.contains('=') { of("https").or_else(|| of("http"))? } else { kept };
    let address = address.trim();
    if address.is_empty() {
        None
    } else if address.contains("://") {
        Some(address.into())
    } else {
        Some(format!("http://{address}"))
    }
}

/// As `scutil --proxy` tells it, a line for each thing.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn of_mac(told: &str) -> Option<String> {
    let value = |name: &str| {
        told.lines()
            .filter_map(|line| line.split_once(" : "))
            .find(|(of, _)| of.trim() == name)
            .map(|(_, value)| value.trim())
    };
    ["HTTPS", "HTTP"].iter().find_map(|protocol| {
        if value(&format!("{protocol}Enable")) != Some("1") {
            return None;
        }
        let host = value(&format!("{protocol}Proxy")).filter(|host| !host.is_empty())?;
        let port = value(&format!("{protocol}Port")).unwrap_or("80");
        Some(format!("http://{host}:{port}"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_has_one_for_everything_or_one_for_each_protocol() {
        let is = |kept: &str, address: Option<&str>| assert_eq!(of_windows(kept).as_deref(), address, "{kept}");
        is("proxy.office:8080", Some("http://proxy.office:8080"));
        is("http=a:1;https=b:2;ftp=c:3", Some("http://b:2"));
        is("http=a:1", Some("http://a:1"));
        is("https=http://b:2", Some("http://b:2"));
        is("socks=d:4", None);
        is("", None);
    }

    #[test]
    fn a_mac_s_is_read_only_when_it_is_on() {
        let told = |on: &str| {
            format!("<dictionary> {{\n  ExceptionsList : <array> {{\n    0 : *.local\n  }}\n  HTTPEnable : 0\n  HTTPSEnable : {on}\n  HTTPSPort : 3128\n  HTTPSProxy : proxy.office\n}}\n")
        };
        assert_eq!(of_mac(&told("1")).as_deref(), Some("http://proxy.office:3128"));
        assert_eq!(of_mac(&told("0")), None);
        assert_eq!(of_mac("<dictionary> {\n}\n"), None);
    }
}

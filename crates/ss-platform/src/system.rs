//! The name of the operating system, for the log.

/// `Windows 10 Pro (19045)`, `Ubuntu 24.04 LTS`.
#[cfg(windows)]
pub fn system_name() -> String {
    let name = sysinfo::System::long_os_version().unwrap_or_else(|_| "Windows".to_owned());
    match sysinfo::System::kernel_version() {
        Ok(build) if !name.contains(&build) => format!("{name} ({build})"),
        _ => name,
    }
}

/// See the Windows one.
#[cfg(not(windows))]
pub fn system_name() -> String {
    // Inside a Flatpak `/etc` is the one of the runtime.
    let flatpak = ss_sources::flatpak::is_inside();
    let file = if flatpak {
        "/run/host/os-release"
    } else {
        "/etc/os-release"
    };
    let name = std::fs::read_to_string(file)
        .ok()
        .and_then(|text| {
            let line = text
                .lines()
                .find_map(|line| line.strip_prefix("PRETTY_NAME="))?;
            Some(line.trim_matches('"').to_owned())
        })
        .unwrap_or_else(|| std::env::consts::OS.to_owned());
    if flatpak {
        format!("{name}, Flatpak")
    } else {
        name
    }
}

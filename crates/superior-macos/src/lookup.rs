use superior_core::lookup::run_online_lookup_with;
use superior_core::models::LookupSnapshot;

#[cfg(target_os = "macos")]
fn curl_get(url: &str) -> Option<String> {
    let out = std::process::Command::new("/usr/bin/curl")
        .args(["-fsSL", "--max-time", "6", "--max-filesize", "524288", url])
        .output()
        .ok()?;
    if out.status.success() {
        String::from_utf8(out.stdout).ok()
    } else {
        None
    }
}

#[cfg(target_os = "macos")]
pub fn run_online_lookup(raw_query: &str) -> LookupSnapshot {
    run_online_lookup_with(raw_query, curl_get)
}

#[cfg(not(target_os = "macos"))]
pub fn run_online_lookup(raw_query: &str) -> LookupSnapshot {
    run_online_lookup_with(raw_query, |_| None)
}

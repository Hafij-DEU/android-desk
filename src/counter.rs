//! Counts this device once a day, so the developer knows how many devices use the app. It sends the
//! app's name, its version, the system and a code. The code is a hash of the app, the month and the
//! device's own machine number: the same all month, also after a reinstall, and another one next month.
//! The machine number never leaves the device. No name, file or account is sent. The "Count this device"
//! setting turns it off.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub const SETTING: &str = "Count this device";
pub const SETTING_HINT: &str = "Once a day, tells the developer that one more device uses this app. It sends the version, the system and a code that changes every month, no name and no files.";
const SERVER: &str = "https://app-counter.hafijbd.workers.dev";
/// A new device waits this long, so that the setting can be turned off before anything is sent.
const FIRST_WAIT: u64 = 24 * 3600;

/// Looks a few seconds from now and then every hour, in a thread that ends with the app. `file` keeps the
/// day of the last count; `on` reads the setting.
pub fn start(app: &'static str, version: String, file: PathBuf, on: impl Fn() -> bool + Send + 'static) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(10));
        loop {
            if on() {
                let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                // Offline: the next look tries again.
                let _ = tick(app, &version, &file, SERVER, machine(), now);
            }
            std::thread::sleep(Duration::from_secs(3600));
        }
    });
}

fn keep(file: &Path, data: &Value) -> Result<(), String> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(file, data.to_string()).map_err(|e| e.to_string())
}

/// Sends when this device was not counted today. Answers "sent", or why it did not send.
fn tick(app: &str, version: &str, file: &Path, server: &str, machine: Option<String>, now: u64) -> Result<&'static str, String> {
    let mut data = std::fs::read(file).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).filter(Value::is_object).unwrap_or_else(|| json!({}));
    let Some(since) = data["since"].as_u64() else {
        data["since"] = json!(now);
        keep(file, &data)?;
        return Ok("new");
    };
    // A clock that was ahead once does not keep the device waiting for ever.
    if now >= since && now - since < FIRST_WAIT {
        return Ok("new");
    }
    let day = date(now);
    if data["day"] == json!(day) {
        return Ok("today");
    }
    let machine = machine.ok_or("no machine number")?;
    let os = if cfg!(windows) { "windows" } else { "linux" };
    let body = json!({ "app": app, "version": version, "os": os, "code": code(app, &day, &machine) }).to_string();
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(20))).build().into();
    let answer = agent.post(format!("{server}/v1/count")).header("content-type", "application/json").send(body.as_bytes()).map_err(|e| e.to_string())?;
    if answer.status().as_u16() != 204 {
        return Err(format!("the counter answered {}", answer.status()));
    }
    data["day"] = json!(day);
    keep(file, &data)?;
    Ok("sent")
}

fn code(app: &str, day: &str, machine: &str) -> String {
    let month: String = day.chars().take(7).collect();
    Sha256::digest(format!("{app}|{month}|{machine}")).iter().map(|b| format!("{b:02x}")).collect()
}

/// "2026-12-24" of a Unix time, UTC.
fn date(now: u64) -> String {
    // Howard Hinnant's days-to-civil
    let z = (now / 86_400) as i64 + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    format!("{:04}-{m:02}-{d:02}", yoe + era * 400 + i64::from(m <= 2))
}

/// The number the system itself gives this computer.
#[cfg(windows)]
fn machine() -> Option<String> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new("reg")
        .args(["query", r"HKLM\SOFTWARE\Microsoft\Cryptography", "/v", "MachineGuid"])
        .creation_flags(0x0800_0000) // no console window
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).split_whitespace().last().filter(|s| s.len() == 36).map(String::from)
}

#[cfg(not(windows))]
fn machine() -> Option<String> {
    let read = |p: &str| std::fs::read_to_string(p).ok().map(|s| s.trim().to_string()).filter(|s| s.len() == 32);
    read("/etc/machine-id").or_else(|| read("/var/lib/dbus/machine-id"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn days_and_codes() {
        for (t, d) in [(0, "1970-01-01"), (951_782_400, "2000-02-29"), (1_798_761_599, "2026-12-31"), (1_798_761_600, "2027-01-01")] {
            assert_eq!(date(t), d);
        }
        assert_eq!(code("a", "2026-12-01", "m"), code("a", "2026-12-31", "m"));
        assert_ne!(code("a", "2026-12-31", "m"), code("a", "2027-01-01", "m"));
        assert_ne!(code("a", "2026-12-01", "m"), code("b", "2026-12-01", "m"));
    }

    #[test]
    fn once_a_day_after_the_first_day() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let server = format!("http://{}", l.local_addr().expect("an address"));
        let got = std::thread::spawn(move || {
            let mut out = Vec::new();
            for status in ["500 No", "204 No Content", "204 No Content"] {
                let (mut s, _) = l.accept().expect("a request");
                let mut b = Vec::new();
                while !b.ends_with(b"}") {
                    let mut part = [0; 2048];
                    let n = s.read(&mut part).expect("a body");
                    b.extend_from_slice(&part[..n]);
                }
                write!(s, "HTTP/1.1 {status}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n").expect("an answer");
                out.push(String::from_utf8(b).expect("text"));
            }
            out
        });
        let file = std::env::temp_dir().join(format!("count-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let at = |h: u64| tick("test-app", "1.0", &file, &server, Some("secret-number".into()), 1_798_600_000 + h * 3600);
        assert_eq!(at(0), Ok("new"));
        assert_eq!(at(23), Ok("new"));
        assert!(at(25).is_err());
        assert_eq!(at(26), Ok("sent"));
        assert_eq!(at(27), Ok("today"));
        assert_eq!(at(60), Ok("sent"));
        let sent = got.join().expect("the server");
        assert!(sent.iter().all(|s| s.starts_with("POST /v1/count ") && !s.contains("secret-number")));
        let _ = std::fs::remove_file(&file);
    }

    /// Needs the internet: cargo test -- --ignored
    #[test]
    #[ignore]
    fn reaches_the_server() {
        let file = std::env::temp_dir().join(format!("count-live-{}.json", std::process::id()));
        std::fs::write(&file, r#"{"since":1}"#).expect("a file");
        let answer = tick("no-such-app", "1.0", &file, SERVER, Some("test".into()), 1_798_600_000);
        let _ = std::fs::remove_file(&file);
        // Refused, because it is no app of ours: the way there works.
        assert!(answer.expect_err("refused").contains("400"));
    }
}

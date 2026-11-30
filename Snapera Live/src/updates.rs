//! Checking for a newer Snapera Live: asks GitHub for the latest release
//! (one small request, once at start and when asked in Settings), only
//! while "Check for updates" is on. Nothing is downloaded or installed:
//! a newer one is pointed out, with a button to its page.

use std::sync::Mutex;

/// Where the releases are.
const LATEST: &str = "https://api.github.com/repos/brockburling/Snapera-Live/releases/latest";
pub const RELEASES_PAGE: &str = "https://github.com/brockburling/Snapera-Live/releases/latest";

#[derive(Clone, Debug, Default, PartialEq)]
pub enum State {
    #[default]
    NotChecked,
    Checking,
    UpToDate,
    /// A newer version, and its page.
    Newer(String, String),
    Failed(String),
}

static STATE: Mutex<State> = Mutex::new(State::NotChecked);

pub fn state() -> State {
    STATE.lock().map(|s| s.clone()).unwrap_or_default()
}

fn set(state: State) {
    if let Ok(mut s) = STATE.lock() {
        *s = state;
    }
}

/// Asks, on a thread of its own (not while already asking).
pub fn check() {
    if state() == State::Checking {
        return;
    }
    set(State::Checking);
    let spawned = std::thread::Builder::new().name("updates".into()).spawn(|| set(ask()));
    if spawned.is_err() {
        set(State::Failed("couldn't start the check".into()));
    }
}

fn ask() -> State {
    let agent = ureq::AgentBuilder::new().timeout(std::time::Duration::from_secs(15)).build();
    let answer = agent.get(LATEST).set("User-Agent", "Snapera-Live").set("Accept", "application/vnd.github+json").call();
    let text = match answer {
        Ok(response) => response.into_string().unwrap_or_default(),
        // No release published yet.
        Err(ureq::Error::Status(404, _)) => return State::UpToDate,
        Err(ureq::Error::Status(code, _)) => return State::Failed(format!("GitHub answered {code}")),
        Err(_) => return State::Failed("couldn't reach GitHub: check the internet connection".into()),
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
        return State::Failed("GitHub's answer couldn't be read".into());
    };
    let tag = json["tag_name"].as_str().unwrap_or_default();
    let page = json["html_url"].as_str().filter(|u| u.starts_with("https://github.com/")).unwrap_or(RELEASES_PAGE);
    if newer(tag, crate::VERSION) { State::Newer(tag.trim_start_matches('v').to_owned(), page.to_owned()) } else { State::UpToDate }
}

/// Whether version `a` ("v1.2.0", "1.2") is newer than `b`.
pub fn newer(a: &str, b: &str) -> bool {
    let parts = |v: &str| -> Vec<u64> {
        v.trim().trim_start_matches(['v', 'V']).split('.').map(|p| p.chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0)).collect()
    };
    let (mut a, mut b) = (parts(a), parts(b));
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a > b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number() {
        assert!(newer("v1.2.0", "1.1.9"));
        assert!(newer("1.10.0", "1.9.3"));
        assert!(newer("v2", "1.99.99"));
        assert!(!newer("v1.2.0", "1.2.0"));
        assert!(!newer("1.2", "1.2.1"));
        assert!(!newer("", "1.0.0"));
        assert!(!newer("nonsense", "1.0.0"));
    }
}

//! One-shot GitHub release check over `CefURLRequest`.
//!
//! Travelling over CEF keeps Chromium's proxy and TLS-trust configuration
//! applied to the request without introducing an extra HTTP/TLS stack.

use cef::rc::Rc;
use cef::{wrap_task, *};
use parking_lot::Mutex;
use serde::Deserialize;
use std::sync::Arc;

use crate::ReleaseInfo;

const ALLOWED_RELEASE_URL_PREFIX: &str = "https://github.com/phoval/jellium-desktop/";

pub type UpdateCheckCallback = Box<dyn FnOnce(Option<ReleaseInfo>) + Send + Sync>;

struct CheckState {
    _owner: crossbeam_channel::Sender<std::convert::Infallible>,
    url: String,
    body: Vec<u8>,
    callback: Option<UpdateCheckCallback>,
    active: Option<Urlrequest>,
    cancelled: bool,
    session: Arc<crate::runtime::Session>,
}

pub(crate) struct UpdateCheck {
    state: Arc<Mutex<CheckState>>,
}

impl UpdateCheck {
    /// Starts a single GET against `url` on the CEF UI thread and delivers the
    /// parsed [`ReleaseInfo`] (or `None` on any network/status/parse failure).
    pub(crate) fn start(
        session: Arc<crate::runtime::Session>,
        url: &str,
        on_done: UpdateCheckCallback,
    ) -> UpdateCheck {
        let (owner, disconnected) = crossbeam_channel::unbounded();
        let state = Arc::new(Mutex::new(CheckState {
            _owner: owner,
            url: url.to_owned(),
            body: Vec::new(),
            callback: Some(on_done),
            active: None,
            cancelled: false,
            session: Arc::clone(&session),
        }));
        let accepted = session
            .dispatch(|| {
                session.track_producer(disconnected);
                let mut task = StartTask::new(Arc::clone(&state));
                crate::ui_task::post_ui(&mut task).is_ok()
            })
            .unwrap_or(false);
        if !accepted {
            state.lock().cancelled = true;
            let callback = state.lock().callback.take();
            if let Some(callback) = callback {
                session.dispatch(|| callback(None));
            }
        }
        UpdateCheck { state }
    }

    /// Aborts the in-flight request on TID_UI; `on_done` never fires afterwards.
    pub(crate) fn cancel_on_ui(self) {
        {
            let mut state = self.state.lock();
            state.cancelled = true;
            state.callback = None;
        }
        cancel_on_ui(&self.state);
    }
}

fn start_on_ui(state: &Arc<Mutex<CheckState>>) {
    let url = {
        let st = state.lock();
        if st.cancelled || !st.session.is_active() {
            return;
        }
        st.url.clone()
    };
    let client = JfnUpdateCheckClient::new(Arc::clone(state));
    let request = make_request(&url, client);
    let mut st = state.lock();
    if st.cancelled || !st.session.is_active() {
        if let Some(r) = request {
            r.cancel();
        }
        return;
    }
    match request {
        Some(r) => st.active = Some(r),
        None => {
            jfn_logging::log(
                jfn_logging::Category::Cef,
                jfn_logging::Level::Warn,
                "update check: CefURLRequest::Create returned null",
            );
            if let Some(f) = st.callback.take() {
                drop(st);
                f(None);
            }
        }
    }
}

fn cancel_on_ui(state: &Arc<Mutex<CheckState>>) {
    let request = state.lock().active.take();
    if let Some(r) = request {
        r.cancel();
    }
}

wrap_task! {
    struct StartTask {
        state: Arc<Mutex<CheckState>>,
    }
    impl Task {
        fn execute(&self) {
            let session = Arc::clone(&self.state.lock().session);
            session.dispatch(|| start_on_ui(&self.state));
        }
    }
}

fn on_complete(state: &Arc<Mutex<CheckState>>, request: &Urlrequest) {
    if !state.lock().session.is_active() {
        cancel_on_ui(state);
        return;
    }
    let (release, cb) = {
        let mut st = state.lock();
        let mut parsed = None;
        let status = request.request_status();
        if status.as_ref() == &sys::cef_urlrequest_status_t::UR_SUCCESS
            && let Some(resp) = request.response()
            && resp.status() == 200
        {
            parsed = parse_github_release(&st.body);
        }
        st.active = None;
        let cb = st.callback.take();
        (parsed, cb)
    };
    if let Some(f) = cb {
        f(release);
    }
}

fn make_request(url: &str, client: UrlrequestClient) -> Option<Urlrequest> {
    let req: Request = request_create()?;
    req.set_url(Some(&CefString::from(url)));
    req.set_method(Some(&CefString::from("GET")));
    req.set_header_by_name(
        Some(&CefString::from("Accept")),
        Some(&CefString::from("application/vnd.github+json")),
        1,
    );
    req.set_header_by_name(
        Some(&CefString::from("X-GitHub-Api-Version")),
        Some(&CefString::from("2022-11-28")),
        1,
    );
    let user_agent = format!("jellium-desktop/{}", crate::APP_VERSION);
    req.set_header_by_name(
        Some(&CefString::from("User-Agent")),
        Some(&CefString::from(user_agent.as_str())),
        1,
    );
    let mut req_arg = req;
    let mut client_arg = client;
    urlrequest_create(Some(&mut req_arg), Some(&mut client_arg), None)
}

cef::wrap_urlrequest_client! {
    struct JfnUpdateCheckClient {
        state: Arc<Mutex<CheckState>>,
    }

    impl UrlrequestClient {
        fn on_request_complete(&self, request: Option<&mut Urlrequest>) {
            let Some(req) = request else { return };
            let session = Arc::clone(&self.state.lock().session);
            session.dispatch(|| on_complete(&self.state, req));
        }
        fn on_download_data(
            &self,
            _request: Option<&mut Urlrequest>,
            data: *const u8,
            data_length: usize,
        ) {
            let mut st = self.state.lock();
            if !st.cancelled && !data.is_null() && data_length > 0 {
                let slice = unsafe { std::slice::from_raw_parts(data, data_length) };
                st.body.extend_from_slice(slice);
            }
        }
    }
}

#[derive(Deserialize)]
struct GithubLatestRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

pub(crate) fn parse_github_release(body: &[u8]) -> Option<ReleaseInfo> {
    let release: GithubLatestRelease = serde_json::from_slice(body).ok()?;
    if release.draft || release.prerelease {
        return None;
    }
    let tag = release.tag_name.trim();
    let version = tag.strip_prefix(['v', 'V']).unwrap_or(tag);
    if version.is_empty() {
        return None;
    }
    let url = release.html_url.trim();
    if !url.starts_with(ALLOWED_RELEASE_URL_PREFIX) {
        return None;
    }
    let name = release
        .name
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let notes = release
        .body
        .map(|s| s.replace("\r\n", "\n").trim().to_owned())
        .filter(|s| !s.is_empty());
    Some(ReleaseInfo {
        version: version.to_owned(),
        tag: tag.to_owned(),
        url: url.to_owned(),
        name,
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::parse_github_release;
    use crate::ReleaseInfo;

    #[test]
    fn parses_stable_github_release() {
        let json = br###"{
            "tag_name": "v0.2.0",
            "html_url": "https://github.com/phoval/jellium-desktop/releases/tag/v0.2.0",
            "name": "Jellium Desktop 0.2.0",
            "body": "## What's Changed\r\n- Fix playback\r\n",
            "draft": false,
            "prerelease": false
        }"###;
        assert_eq!(
            parse_github_release(json),
            Some(ReleaseInfo {
                version: "0.2.0".to_owned(),
                tag: "v0.2.0".to_owned(),
                url: "https://github.com/phoval/jellium-desktop/releases/tag/v0.2.0".to_owned(),
                name: Some("Jellium Desktop 0.2.0".to_owned()),
                notes: Some("## What's Changed\n- Fix playback".to_owned()),
            })
        );
    }

    #[test]
    fn omits_blank_release_notes() {
        let json = br#"{
            "tag_name": "v0.2.0",
            "html_url": "https://github.com/phoval/jellium-desktop/releases/tag/v0.2.0",
            "body": "   \r\n  "
        }"#;
        assert_eq!(parse_github_release(json).and_then(|r| r.notes), None);
    }

    #[test]
    fn rejects_draft_and_prerelease() {
        let draft = br#"{
            "tag_name": "v0.2.0",
            "html_url": "https://github.com/phoval/jellium-desktop/releases/tag/v0.2.0",
            "draft": true
        }"#;
        let prerelease = br#"{
            "tag_name": "v0.2.0-rc.1",
            "html_url": "https://github.com/phoval/jellium-desktop/releases/tag/v0.2.0-rc.1",
            "prerelease": true
        }"#;
        assert_eq!(parse_github_release(draft), None);
        assert_eq!(parse_github_release(prerelease), None);
    }

    #[test]
    fn rejects_unexpected_release_url_and_empty_tag() {
        let wrong_host = br#"{
            "tag_name": "v0.2.0",
            "html_url": "https://evil.example/jellium"
        }"#;
        let bad_scheme = br#"{
            "tag_name": "v0.2.0",
            "html_url": "file:///C:/Windows/System32/calc.exe"
        }"#;
        let empty_tag = br#"{
            "tag_name": "v",
            "html_url": "https://github.com/phoval/jellium-desktop/releases/tag/v0.2.0"
        }"#;
        assert_eq!(parse_github_release(wrong_host), None);
        assert_eq!(parse_github_release(bad_scheme), None);
        assert_eq!(parse_github_release(empty_tag), None);
        assert_eq!(parse_github_release(b"not json"), None);
    }
}

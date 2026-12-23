//! The user's E-Hentai forums account, which ExHentai needs. It is a few
//! cookies: two that name the account, which the user gives us, and one that
//! ExHentai answers with. They are sent to ExHentai and nowhere else.
//!
//! Signing in or out starts a new session. A gallery opened in an earlier
//! one gets nothing more, so an account never sees what another one loaded.

use super::broker::Guard;
use super::source::plain_https;
use super::transport::{Request, Response};
use super::{Error, ErrorKind, Result};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard};
use url::Url;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Cookies {
    member_id: String,
    pass_hash: String,
    /// ExHentai's own. None until it has answered once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    igneous: Option<String>,
}

#[derive(Default)]
struct State {
    cookies: Option<Cookies>,
    session: u64,
}

/// Can be used from any thread.
#[derive(Default)]
pub struct Account {
    /// None keeps the account in memory only.
    file: Option<PathBuf>,
    state: Mutex<State>,
}

/// Whether a cookie holds something the site could have meant. Anything else
/// must not end up in a header.
fn usable(value: &str) -> bool {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"-_.%".contains(&byte);
    !["", "0", "deleted", "mystery"].contains(&value) && value.bytes().all(plain)
}

/// Whether these can be the values of the forum's two cookies.
pub fn is_account(member_id: &str, pass_hash: &str) -> bool {
    member_id.bytes().all(|byte| byte.is_ascii_digit()) && usable(member_id) && usable(pass_hash)
}

impl Account {
    /// A file that is missing or damaged means nobody is signed in.
    pub fn open(file: Option<PathBuf>) -> Account {
        let stored = file.as_ref().and_then(|file| std::fs::read(file).ok());
        let cookies: Option<Cookies> = stored.and_then(|text| serde_json::from_slice(&text).ok());
        let cookies = cookies.filter(|cookies| usable(&cookies.member_id) && usable(&cookies.pass_hash));
        let state = State { cookies, session: 0 };
        Account { file, state: Mutex::new(state) }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn signed_in(&self) -> bool {
        self.lock().cookies.is_some()
    }

    /// Takes the values of the forum's `ipb_member_id` and `ipb_pass_hash`
    /// cookies. They are not checked with the site: opening a gallery does.
    pub fn sign_in(&self, member_id: &str, pass_hash: &str) -> Result<()> {
        let (member_id, pass_hash) = (member_id.trim(), pass_hash.trim());
        if !is_account(member_id, pass_hash) {
            return Err(Error::new(ErrorKind::SignInRequired, "these are not the forum's cookies"));
        }
        let cookies = Cookies { member_id: member_id.into(), pass_hash: pass_hash.into(), igneous: None };
        self.change(Some(cookies));
        Ok(())
    }

    /// Forgets the account on this computer.
    pub fn sign_out(&self) {
        self.change(None);
    }

    fn change(&self, cookies: Option<Cookies>) {
        let mut state = self.lock();
        state.session += 1;
        state.cookies = cookies;
        self.store(&state);
    }

    /// An account that can't be stored lasts until the app quits.
    fn store(&self, state: &State) {
        let Some(file) = &self.file else {
            return;
        };
        let stored = match &state.cookies {
            Some(cookies) => write_private(file, &serde_json::to_vec_pretty(cookies).unwrap_or_default()),
            None => std::fs::remove_file(file).or_else(|error| match error.kind() {
                std::io::ErrorKind::NotFound => Ok(()),
                _ => Err(error),
            }),
        };
        if let Err(error) = stored {
            eprintln!("Pixvitta: the account could not be stored: {error}");
        }
    }

    /// What a gallery uses the account through, for as long as the session
    /// lasts.
    pub fn access(self: &Arc<Account>) -> Result<Access> {
        let state = self.lock();
        let cookies = state.cookies.as_ref().ok_or_else(|| required("nobody is signed in"))?;
        Ok(Access { account: self.clone(), session: state.session, member_id: cookies.member_id.clone() })
    }
}

/// Only the user can read the file, from the moment it exists.
fn write_private(file: &PathBuf, text: &[u8]) -> std::io::Result<()> {
    if let Some(directory) = file.parent() {
        std::fs::create_dir_all(directory)?;
    }
    let temporary = file.with_extension(format!("{}.tmp", std::process::id()));
    let _ = std::fs::remove_file(&temporary);
    let mut output = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&temporary)?;
    output.write_all(text)?;
    output.sync_all()?;
    std::fs::rename(&temporary, file)
}

pub fn required(message: impl Into<String>) -> Error {
    Error::new(ErrorKind::SignInRequired, message)
}

/// Whether the account's cookies may go to an address.
fn is_ex_hentai(url: &str) -> bool {
    let host = |url: Url| url.host_str().is_some_and(|host| host == "exhentai.org" || host.ends_with(".exhentai.org"));
    Url::parse(url).is_ok_and(|url| plain_https(&url) && host(url))
}

/// One session of the account.
#[derive(Clone)]
pub struct Access {
    account: Arc<Account>,
    session: u64,
    member_id: String,
}

impl Access {
    /// Tells what one account loaded from what others did.
    pub fn account_name(&self) -> &str {
        &self.member_id
    }

    /// Tells the work of one session of one account from that of others.
    pub fn name(&self) -> String {
        format!("{}:{}", self.member_id, self.session)
    }

    pub fn check(&self) -> Result<()> {
        match self.account.lock().session == self.session {
            true => Ok(()),
            false => Err(required("the gallery belongs to an earlier sign-in")),
        }
    }

    pub fn guard(&self) -> Guard {
        let access = self.clone();
        Rc::new(move || access.check())
    }

    /// Adds the account's cookies to a request for ExHentai, and nothing to
    /// one for elsewhere.
    pub fn sign(&self, request: Request) -> Request {
        let state = self.account.lock();
        let ours = state.session == self.session && is_ex_hentai(&request.url);
        let Some(cookies) = state.cookies.as_ref().filter(|_| ours) else {
            return request;
        };
        let mut header = format!("ipb_member_id={}; ipb_pass_hash={}", cookies.member_id, cookies.pass_hash);
        if let Some(igneous) = &cookies.igneous {
            header += &format!("; igneous={igneous}");
        }
        request.header("cookie", header)
    }

    /// Keeps the cookie ExHentai gives an account it lets in.
    pub fn note(&self, response: &Response) {
        let set = response.headers.iter().filter(|header| header.0 == "set-cookie");
        let igneous = set.filter_map(|header| {
            let (name, value) = header.1.split(';').next()?.split_once('=')?;
            (name.trim() == "igneous" && usable(value.trim())).then(|| value.trim().to_string())
        });
        let Some(igneous) = igneous.into_iter().next_back() else {
            return;
        };
        let mut state = self.account.lock();
        if state.session != self.session {
            return;
        }
        let Some(cookies) = &mut state.cookies else {
            return;
        };
        if cookies.igneous.as_ref() != Some(&igneous) {
            cookies.igneous = Some(igneous);
            self.account.store(&state);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web::fake::Scratch;
    use std::os::unix::fs::PermissionsExt;

    fn cookie(access: &Access, url: &str) -> Option<String> {
        let request = access.sign(Request::get(url, "*/*"));
        request.headers.into_iter().find(|header| header.0 == "cookie").map(|header| header.1)
    }

    fn answer(cookie: &str) -> Response {
        use futures_util::StreamExt;
        let body = futures_util::stream::empty().boxed_local();
        Response { status: 200, headers: vec![("set-cookie".into(), cookie.into())], body }
    }

    #[test]
    fn an_account_lasts_in_a_file_only_the_user_can_read() {
        let scratch = Scratch::new("account-file");
        let file = scratch.0.join("exhentai.json");
        let account = Arc::new(Account::open(Some(file.clone())));
        assert!(account.access().is_err());
        account.sign_in(" 42 ", "abcdef").unwrap();
        account.access().unwrap().note(&answer("igneous=0123ab; path=/; domain=.exhentai.org"));
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);

        let account = Arc::new(Account::open(Some(file.clone())));
        let expected = "ipb_member_id=42; ipb_pass_hash=abcdef; igneous=0123ab";
        assert_eq!(cookie(&account.access().unwrap(), "https://exhentai.org/").as_deref(), Some(expected));
        account.sign_out();
        assert!(!account.signed_in() && !file.exists());
    }

    #[test]
    fn cookies_go_to_ex_hentai_only() {
        let account = Arc::new(Account::default());
        account.sign_in("42", "abcdef").unwrap();
        let access = account.access().unwrap();
        for url in ["https://exhentai.org/g/1/2/", "https://s.exhentai.org/api.php"] {
            assert!(cookie(&access, url).is_some(), "{url}");
        }
        for url in [
            "http://exhentai.org/",
            "https://e-hentai.org/",
            "https://exhentai.org.evil.test/",
            "https://notexhentai.org/",
            "https://a.hath.network/1.jpg",
        ] {
            assert_eq!(cookie(&access, url), None, "{url}");
        }
    }

    #[test]
    fn what_is_not_an_account_is_refused() {
        let account = Arc::new(Account::default());
        for (member_id, pass_hash) in [("", "abc"), ("42", ""), ("0", "abc"), ("me", "abc"), ("42", "a; b=c"), ("42", "a\r\nb")] {
            assert!(account.sign_in(member_id, pass_hash).is_err(), "{member_id} {pass_hash}");
        }
        account.sign_in("42", "abcdef").unwrap();
        let access = account.access().unwrap();
        access.note(&answer("igneous=mystery; path=/"));
        assert!(!cookie(&access, "https://exhentai.org/").unwrap().contains("igneous"));
    }

    #[test]
    fn a_new_sign_in_ends_the_session_before_it() {
        let account = Arc::new(Account::default());
        account.sign_in("42", "abcdef").unwrap();
        let first = account.access().unwrap();
        account.sign_in("43", "fedcba").unwrap();
        let second = account.access().unwrap();
        assert_eq!(first.check().unwrap_err().kind, ErrorKind::SignInRequired);
        assert_eq!(cookie(&first, "https://exhentai.org/"), None);
        first.note(&answer("igneous=0123ab"));
        assert!(!cookie(&second, "https://exhentai.org/").unwrap().contains("igneous"));
        assert_ne!(first.name(), second.name());
        second.check().unwrap();
    }
}

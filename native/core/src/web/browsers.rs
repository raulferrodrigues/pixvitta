//! Finds the account for ExHentai in the user's browsers on Linux, where the
//! app has no page of its own to sign in on. The way yt-dlp's
//! `--cookies-from-browser` does it.
//!
//! Firefox and the browsers made from Chromium keep cookies in an SQLite
//! database per profile. Chromium's encrypts them, with a fixed password or
//! with one that is in the desktop's keyring. Only the two cookies of the
//! forums are read, from a copy, as a browser that runs is writing to its
//! own.

use super::account::is_account;
use aws_lc_rs::cipher::{DecryptionContext, PaddedBlockDecryptingKey, UnboundCipherKey, AES_128};
use aws_lc_rs::iv::FixedLength;
use aws_lc_rs::pbkdf2;
use rusqlite::Connection;
use sha2::{Digest, Sha256};
use std::ffi::CStr;
use std::num::NonZeroU32;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Family {
    Firefox,
    Chromium,
}

/// The browsers, and the folders their profiles can be in: in the home
/// folder, or in the one for configurations if they start with "config/".
const BROWSERS: &[(&CStr, Family, &[&str])] = &[
    (
        c"Firefox",
        Family::Firefox,
        &[
            ".mozilla/firefox",
            "config/mozilla/firefox",
            "snap/firefox/common/.mozilla/firefox",
            ".var/app/org.mozilla.firefox/.mozilla/firefox",
            ".var/app/org.mozilla.firefox/config/mozilla/firefox",
        ],
    ),
    (
        c"Chrome",
        Family::Chromium,
        &["config/google-chrome", ".var/app/com.google.Chrome/config/google-chrome"],
    ),
    (
        c"Chromium",
        Family::Chromium,
        &["config/chromium", "snap/chromium/common/chromium", ".var/app/org.chromium.Chromium/config/chromium"],
    ),
    (
        c"Brave",
        Family::Chromium,
        &[
            "config/BraveSoftware/Brave-Browser",
            "snap/brave/current/.config/BraveSoftware/Brave-Browser",
            ".var/app/com.brave.Browser/config/BraveSoftware/Brave-Browser",
        ],
    ),
    (
        c"Edge",
        Family::Chromium,
        &["config/microsoft-edge", ".var/app/com.microsoft.Edge/config/microsoft-edge"],
    ),
    (c"Vivaldi", Family::Chromium, &["config/vivaldi", ".var/app/com.vivaldi.Vivaldi/config/vivaldi"]),
    (
        c"Opera",
        Family::Chromium,
        &["config/opera", "snap/opera/current/.config/opera", ".var/app/com.opera.Opera/config/opera"],
    ),
];

/// The forums set the cookies for all of e-hentai.org.
const HOSTS: &str = "('.e-hentai.org', 'forums.e-hentai.org', 'e-hentai.org', '.exhentai.org', 'exhentai.org')";

#[derive(Debug, PartialEq, Eq)]
pub enum ImportError {
    /// Nobody is signed in to the forums in the browser.
    NotSignedIn,
    /// The cookies need a password from the desktop's keyring that wasn't
    /// among the ones given.
    Locked,
    /// The browser's files can't be read.
    Unreadable,
}

/// A browser that has been used on this computer.
#[derive(Debug)]
pub struct Browser {
    pub name: &'static CStr,
    family: Family,
    /// The cookies of each profile.
    databases: Vec<PathBuf>,
}

/// The browsers of the user this app runs as.
pub fn find() -> Vec<Browser> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|path| path.is_absolute());
    find_in(&home, &config.unwrap_or_else(|| home.join(".config")))
}

fn find_in(home: &Path, config: &Path) -> Vec<Browser> {
    let browsers = BROWSERS.iter().map(|(name, family, places)| {
        let folders = places.iter().map(|place| match place.strip_prefix("config/") {
            Some(rest) => config.join(rest),
            None => home.join(place),
        });
        let databases = folders.flat_map(|folder| databases_in(&folder, *family)).collect();
        Browser { name, family: *family, databases }
    });
    browsers.filter(|browser| !browser.databases.is_empty()).collect()
}

fn databases_in(folder: &Path, family: Family) -> Vec<PathBuf> {
    let names: &[&str] = match family {
        Family::Firefox => &["cookies.sqlite"],
        Family::Chromium => &["Cookies", "Network/Cookies"],
    };
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut profiles: Vec<_> = entries.map(|entry| entry.path()).collect();
    // Opera has had its only profile right in the folder.
    profiles.push(folder.to_path_buf());
    profiles.sort();
    let databases = profiles.iter().flat_map(|profile| names.iter().map(|name| profile.join(name)));
    databases.filter(|database| database.is_file()).collect()
}

impl Browser {
    /// The values of `ipb_member_id` and `ipb_pass_hash`, from the first
    /// profile that is signed in. `passwords` are from the keyring.
    pub fn account(&self, passwords: &[&[u8]]) -> Result<(String, String), ImportError> {
        // A password can help with `Locked`, whatever is wrong with the others.
        let mut failed = ImportError::NotSignedIn;
        for database in &self.databases {
            match self.account_in(database, passwords) {
                Ok(account) => return Ok(account),
                Err(ImportError::NotSignedIn) => {}
                Err(error) if failed != ImportError::Locked => failed = error,
                Err(_) => {}
            }
        }
        Err(failed)
    }

    fn account_in(&self, database: &Path, passwords: &[&[u8]]) -> Result<(String, String), ImportError> {
        let cookies = self.read(database).map_err(|error| {
            eprintln!("Pixvitta: the cookies of {:?} can't be read: {error}", self.name);
            ImportError::Unreadable
        })?;
        let mut locked = false;
        let mut open = |cookie: &Cookie| {
            let value = cookie.value(passwords);
            locked |= value.is_none();
            value
        };
        for member in cookies.iter().filter(|cookie| cookie.name == "ipb_member_id") {
            let same_host = cookies.iter().filter(|cookie| cookie.host == member.host && cookie.name == "ipb_pass_hash");
            for hash in same_host {
                let (Some(member), Some(hash)) = (open(member), open(hash)) else {
                    continue;
                };
                if is_account(&member, &hash) {
                    return Ok((member, hash));
                }
            }
        }
        Err(if locked { ImportError::Locked } else { ImportError::NotSignedIn })
    }

    fn read(&self, database: &Path) -> Result<Vec<Cookie>, Box<dyn std::error::Error>> {
        let copy = Copy::of(database)?;
        let connection = Connection::open(copy.0.join("cookies"))?;
        let (table, host, value, encrypted, used) = match self.family {
            Family::Firefox => ("moz_cookies", "host", "value", "x''", "lastAccessed"),
            Family::Chromium => ("cookies", "host_key", "value", "encrypted_value", "last_access_utc"),
        };
        let mut query = connection.prepare(&format!(
            "SELECT name, {host}, CAST({value} AS BLOB), {encrypted} FROM {table}
             WHERE name IN ('ipb_member_id', 'ipb_pass_hash') AND {host} IN {HOSTS}
             ORDER BY {host} LIKE '%e-hentai.org' DESC, {used} DESC"
        ))?;
        let cookies = query.query_map([], |row| {
            Ok(Cookie { name: row.get(0)?, host: row.get(1)?, plain: row.get(2)?, encrypted: row.get(3)? })
        })?;
        Ok(cookies.collect::<Result<_, _>>()?)
    }
}

struct Cookie {
    name: String,
    host: String,
    /// Empty if it is encrypted.
    plain: Vec<u8>,
    encrypted: Vec<u8>,
}

impl Cookie {
    /// None if no password opens it.
    fn value(&self, passwords: &[&[u8]]) -> Option<String> {
        let decrypted = || match self.encrypted.split_at_checked(3)? {
            (b"v10", data) => [b"peanuts".as_slice(), b""].iter().find_map(|password| self.decrypt(data, password)),
            // Without a keyring some versions use an empty password.
            (b"v11", data) => passwords.iter().chain([&b"".as_slice()]).find_map(|password| self.decrypt(data, password)),
            _ => None,
        };
        let value = if self.encrypted.is_empty() { self.plain.clone() } else { decrypted()? };
        String::from_utf8(value).ok()
    }

    fn decrypt(&self, data: &[u8], password: &[u8]) -> Option<Vec<u8>> {
        let mut key = [0; 16];
        pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA1, NonZeroU32::MIN, b"saltysalt", password, &mut key);
        let key = PaddedBlockDecryptingKey::cbc_pkcs7(UnboundCipherKey::new(&AES_128, &key).ok()?).ok()?;
        let mut data = data.to_vec();
        let start = DecryptionContext::Iv128(FixedLength::from([b' '; 16]));
        let plain = key.decrypt(&mut data, start).ok()?;
        // Newer versions put the host's hash before the value. A wrong
        // password can pass for the right one, but not make plain text.
        let host = Sha256::digest(self.host.as_bytes());
        let value = plain.strip_prefix(host.as_slice()).unwrap_or(plain);
        (!value.is_empty() && value.iter().all(u8::is_ascii_graphic)).then(|| value.to_vec())
    }
}

/// A copy of a database in a folder only the user can read, which is deleted
/// with it.
struct Copy(PathBuf);

impl Copy {
    fn of(database: &Path) -> std::io::Result<Copy> {
        static COPIES: AtomicU32 = AtomicU32::new(0);
        let name = format!("pixvitta-cookies-{}-{}", std::process::id(), COPIES.fetch_add(1, Ordering::Relaxed));
        let folder = std::env::temp_dir().join(name);
        // Fails if something is there, so nobody else's folder is used.
        std::fs::DirBuilder::new().mode(0o700).create(&folder)?;
        let copy = Copy(folder);
        std::fs::copy(database, copy.0.join("cookies"))?;
        // What the browser has written since it last tidied up.
        let mut log = database.as_os_str().to_os_string();
        log.push("-wal");
        match std::fs::copy(log, copy.0.join("cookies-wal")) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(copy),
        }
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web::fake::Scratch;
    use aws_lc_rs::cipher::{EncryptionContext, PaddedBlockEncryptingKey};

    fn firefox(folder: &Path, cookies: &[(&str, &str, &str)]) -> Connection {
        std::fs::create_dir_all(folder).unwrap();
        let connection = Connection::open(folder.join("cookies.sqlite")).unwrap();
        connection.pragma_update(None, "journal_mode", "wal").unwrap();
        connection.execute("CREATE TABLE moz_cookies (name, host, value, lastAccessed)", []).unwrap();
        for (index, (name, host, value)) in cookies.iter().enumerate() {
            let row = rusqlite::params![name, host, value, index as i64];
            connection.execute("INSERT INTO moz_cookies VALUES (?1, ?2, ?3, ?4)", row).unwrap();
        }
        connection
    }

    fn encrypt(version: &str, password: &[u8], value: &[u8]) -> Vec<u8> {
        let mut key = [0; 16];
        pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA1, NonZeroU32::MIN, b"saltysalt", password, &mut key);
        let key = PaddedBlockEncryptingKey::cbc_pkcs7(UnboundCipherKey::new(&AES_128, &key).unwrap()).unwrap();
        let mut data = value.to_vec();
        let start = EncryptionContext::Iv128(FixedLength::from([b' '; 16]));
        key.less_safe_encrypt(&mut data, start).unwrap();
        [version.as_bytes(), &data].concat()
    }

    fn chromium(folder: &Path, cookies: &[(&str, Vec<u8>)]) {
        std::fs::create_dir_all(folder).unwrap();
        let connection = Connection::open(folder.join("Cookies")).unwrap();
        let table = "CREATE TABLE cookies (name, host_key, value, encrypted_value, last_access_utc)";
        connection.execute(table, []).unwrap();
        for (name, value) in cookies {
            let row = rusqlite::params![name, value];
            connection.execute("INSERT INTO cookies VALUES (?1, '.e-hentai.org', '', ?2, 1)", row).unwrap();
        }
    }

    fn only(home: &Path) -> Browser {
        let mut browsers = find_in(home, &home.join(".config"));
        assert_eq!(browsers.len(), 1);
        browsers.remove(0)
    }

    #[test]
    fn firefox_gives_the_account_of_the_profile_that_has_one() {
        let home = Scratch::new("browsers-firefox");
        let profiles = home.0.join(".mozilla/firefox");
        let other = firefox(&profiles.join("a.default"), &[("ipb_member_id", ".e-hentai.org", "0")]);
        let browser = only(&home.0);
        assert_eq!(browser.name, c"Firefox");
        assert_eq!(browser.account(&[]), Err(ImportError::NotSignedIn));
        // Still open, so the rows are in the log only.
        let signed_in = firefox(
            &profiles.join("b.work"),
            &[
                ("ipb_member_id", ".exhentai.org", "7"),
                ("ipb_pass_hash", ".exhentai.org", "0ld"),
                ("ipb_member_id", ".e-hentai.org", "41"),
                ("ipb_member_id", ".e-hentai.org", "42"),
                ("ipb_pass_hash", ".e-hentai.org", "abcdef"),
                ("ipb_member_id", ".e-hentai.org.evil.test", "13"),
                ("igneous", ".exhentai.org", "0123ab"),
            ],
        );
        assert_eq!(only(&home.0).account(&[]), Ok(("42".into(), "abcdef".into())));
        drop((other, signed_in));
    }

    #[test]
    fn chromium_cookies_open_with_the_fixed_password_or_the_keyrings() {
        let hash = Sha256::digest(b".e-hentai.org");
        let with_host = |value: &str| [hash.as_slice(), value.as_bytes()].concat();
        let expected = Ok(("42".to_string(), "abcdef".to_string()));

        let fixed = Scratch::new("browsers-fixed");
        let cookies = [
            ("ipb_member_id", encrypt("v10", b"peanuts", b"42")),
            ("ipb_pass_hash", encrypt("v10", b"peanuts", b"abcdef")),
        ];
        chromium(&fixed.0.join("snap/chromium/common/chromium/Default"), &cookies);
        assert_eq!(only(&fixed.0).account(&[]), expected);

        let keyring = Scratch::new("browsers-keyring");
        let cookies = [
            ("ipb_member_id", encrypt("v11", b"secret", &with_host("42"))),
            ("ipb_pass_hash", encrypt("v11", b"secret", &with_host("abcdef"))),
        ];
        chromium(&keyring.0.join(".config/google-chrome/Profile 1/Network"), &cookies);
        let broken = keyring.0.join(".config/google-chrome/Profile 2");
        std::fs::create_dir_all(&broken).unwrap();
        std::fs::write(broken.join("Cookies"), "not a database").unwrap();
        let browser = only(&keyring.0);
        assert_eq!(browser.name, c"Chrome");
        assert_eq!(browser.account(&[]), Err(ImportError::Locked));
        assert_eq!(browser.account(&[b"another browser's"]), Err(ImportError::Locked));
        assert_eq!(browser.account(&[b"another browser's", b"secret"]), expected);
    }

    #[test]
    fn a_broken_database_is_an_error() {
        let home = Scratch::new("browsers-broken");
        let profile = home.0.join(".config/chromium/Default");
        std::fs::create_dir_all(&profile).unwrap();
        std::fs::write(profile.join("Cookies"), "not a database").unwrap();
        assert_eq!(only(&home.0).account(&[]), Err(ImportError::Unreadable));
    }
}

// Back Up and Restore (Settings > App): your whole setup in one file, locked with a password you choose,
// to keep or to carry to another PC.
//
// In it: the app's saved data from the page (favourites, stats, settings, playlists on this PC,
// history: web.json), your keys (config.json), the alerts' sounds, pictures and collage pictures,
// plugins, loudness measurements, the native app's state (the Stream Suite's setup and its sign-ins
// among it), and your sign-ins (SoundCloud, Spotify, Last.fm, the Stream Deck's key). Not in it:
// what's downloaded or cached (yt-dlp, Spotify's cache), which comes back by itself; the sign-ins
// made in the app's own browser windows, which Windows keeps to this PC; and this install's own id.
//
// The file is a .zip locked whole (seal::lock): without the password, nothing in it is readable.
// Backups from before were plain .zips, without sign-ins: they're still restored.
//
// Restoring only writes those same files back into the data folder: anything else in the .zip
// (or any path that tries to leave the folder) is left alone. Sign-ins only come from a locked one.

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const MARKER: &str = "omnipulse-backup.json";
const WEB: &str = "web.json";
/// What goes in, under the data folder: files, and folders (everything in them)
const FILES: [&str; 3] = ["config.json", "settings.json", "loudness.json"];
const DIRS: [&str; 5] = ["alert-sounds", "alert-images", "alert-collage", "plugins", "state"];
/// Sign-ins: in a locked backup only
const SIGN_INS: [&str; 7] = ["tokens.json", "librespot/credentials.json", "lastfm.json", "spotify_tokens.json", "spotify_account.txt", "remote.json", "ratings-key.txt"];
/// This install's own, never carried (another PC is another install)
const OWN: [&str; 2] = ["state/install-id", "state/crash-seen"];
const MAX_FILE: u64 = 64 * 1024 * 1024;
/// A password: at least this long
pub const MIN_PASSWORD: usize = 8;

fn wanted(rel: &str, locked: bool) -> bool {
    let rel = rel.replace('\\', "/");
    if rel.split('/').any(|p| p == ".." || p.is_empty()) || OWN.contains(&rel.as_str()) {
        return false;
    }
    FILES.contains(&rel.as_str()) || (locked && SIGN_INS.contains(&rel.as_str())) || DIRS.iter().any(|d| rel.starts_with(&format!("{d}/")))
}

/// Whether the file at `src` is a locked backup (its password's asked before it's restored)
pub fn is_locked(src: &str) -> bool {
    let mut head = [0u8; 32];
    std::fs::File::open(src).and_then(|mut f| f.read(&mut head)).map(|n| crate::seal::is_locked(&head[..n])).unwrap_or(false)
}

fn walk(dir: &Path, base: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(list) = std::fs::read_dir(dir) else { return };
    for e in list.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, base, out);
        } else if let Ok(rel) = p.strip_prefix(base) {
            out.push((rel.to_string_lossy().replace('\\', "/"), p));
        }
    }
}

/// A plain .zip as before, without sign-ins (the web app's Back Up)
pub fn create_plain(dest: &str, web: &str) -> Result<usize, String> {
    make(dest, web, None).map(|(n, _)| n)
}

/// Writes a backup to dest, locked with `password`; web is the page's saved data, as JSON. Returns how many
/// files, and whether your sign-ins went in.
pub fn create(dest: &str, web: &str, password: &str) -> Result<(usize, bool), String> {
    if password.chars().count() < MIN_PASSWORD {
        return Err(format!("The password needs at least {MIN_PASSWORD} characters."));
    }
    make(dest, web, Some(password))
}

fn make(dest: &str, web: &str, password: Option<&str>) -> Result<(usize, bool), String> {
    let lock = password.is_some();
    serde_json::from_str::<Value>(web).map_err(|e| format!("the app's data isn't readable: {e}"))?;
    let base = crate::data_dir()?;
    let mut files: Vec<(String, PathBuf)> = FILES.iter().chain(SIGN_INS.iter().filter(|_| lock)).map(|f| (f.to_string(), base.join(f))).filter(|(_, p)| p.is_file()).collect();
    for d in DIRS {
        walk(&base.join(d), &base, &mut files);
    }
    files.retain(|(rel, p)| wanted(rel, lock) && std::fs::metadata(p).map(|m| m.len() <= MAX_FILE).unwrap_or(false));
    let signed_in = files.iter().any(|(rel, _)| SIGN_INS.contains(&rel.as_str()));
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let marker = json!({ "app": "OmniPulse", "version": 1, "made_at": crate::now_secs(), "files": files.len() });
    let mut put = |name: &str, bytes: &[u8]| -> Result<(), String> {
        zip.start_file(name, opts).map_err(|e| e.to_string())?;
        zip.write_all(bytes).map_err(|e| e.to_string())
    };
    put(MARKER, marker.to_string().as_bytes())?;
    put(WEB, web.as_bytes())?;
    for (rel, p) in &files {
        let bytes = std::fs::read(p).map_err(|e| format!("{rel}: {e}"))?;
        put(&format!("data/{rel}"), &bytes)?;
    }
    let plain = zip.finish().map_err(|e| e.to_string())?.into_inner();
    let out = match password { Some(pw) => crate::seal::lock(&plain, pw)?, None => plain };
    let tmp = PathBuf::from(format!("{dest}.part"));
    std::fs::write(&tmp, out).map_err(|e| format!("Couldn't write the backup there: {e}"))?;
    std::fs::rename(&tmp, dest).or_else(|_| std::fs::copy(&tmp, dest).map(|_| ()).and_then(|_| std::fs::remove_file(&tmp))).map_err(|e| e.to_string())?;
    Ok((files.len(), signed_in))
}

/// Puts a backup's files back in the data folder (a locked one opened with `password`); returns the page's
/// saved data from it (JSON)
pub fn restore(src: &str, password: &str) -> Result<String, String> {
    let bytes = std::fs::read(src).map_err(|e| format!("Couldn't open it: {e}"))?;
    let locked = crate::seal::is_locked(&bytes);
    if locked && password.is_empty() {
        return Err("This backup is locked with a password.".into());
    }
    let bytes = if locked { crate::seal::unlock(&bytes, password)? } else { bytes };
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|_| "That isn't an OmniPulse backup.".to_string())?;
    let marker: Value = {
        let mut s = String::new();
        zip.by_name(MARKER).map_err(|_| "That isn't an OmniPulse backup.".to_string())?.read_to_string(&mut s).map_err(|e| e.to_string())?;
        serde_json::from_str(&s).map_err(|_| "That backup is damaged.".to_string())?
    };
    if marker["app"] != "OmniPulse" || marker["version"].as_u64().unwrap_or(0) > 1 {
        return Err("That backup is from a newer OmniPulse, or isn't one.".into());
    }
    let mut web = String::new();
    zip.by_name(WEB).map_err(|_| "That backup is missing the app's data.".to_string())?.read_to_string(&mut web).map_err(|e| e.to_string())?;
    serde_json::from_str::<Value>(&web).map_err(|_| "That backup's data is damaged.".to_string())?;
    let base = crate::data_dir()?;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = f.name().strip_prefix("data/").map(String::from) else { continue };
        if f.is_dir() || !wanted(&rel, locked) || f.enclosed_name().is_none() || f.size() > MAX_FILE {
            continue;
        }
        let dest = base.join(&rel);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut bytes = Vec::new();
        f.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        std::fs::write(&dest, bytes).map_err(|e| format!("{rel}: {e}"))?;
    }
    Ok(web)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backs_up_and_restores_only_what_it_should() {
        let _turn = crate::TEST_ENV.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = std::env::temp_dir().join(format!("omnipulse-backup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("OmniPulse").join("alert-sounds")).unwrap();
        std::env::set_var("APPDATA", &tmp);
        let base = crate::data_dir().unwrap();
        std::fs::write(base.join("config.json"), r#"{"lastfm_api_key":"k"}"#).unwrap();
        std::fs::write(base.join("alert-sounds").join("follow.wav"), b"RIFF").unwrap();
        std::fs::write(base.join("tokens.json"), r#"{"access_token":"secret"}"#).unwrap();
        std::fs::create_dir_all(base.join("librespot")).unwrap();
        std::fs::write(base.join("librespot").join("credentials.json"), r#"{"username":"me"}"#).unwrap();
        std::fs::create_dir_all(base.join("state")).unwrap();
        std::fs::write(base.join("state").join("install-id"), "this-pc").unwrap();
        let zip_path = tmp.join("b.opbackup");
        let p = zip_path.to_str().unwrap();
        assert!(create(p, "{}", "short").is_err());
        assert_eq!(create(p, r#"{"sc.prefs":"{}"}"#, "a long password").unwrap(), (4, true));
        // (locked: none of it readable in the file)
        let raw = std::fs::read(&zip_path).unwrap();
        assert!(is_locked(p) && !raw.windows(6).any(|w| w == b"secret") && !raw.windows(8).any(|w| w == b"sc.prefs"));

        // gone, then back from the backup, sign-ins too; this PC's own id never in it
        std::fs::remove_file(base.join("config.json")).unwrap();
        std::fs::remove_dir_all(base.join("alert-sounds")).unwrap();
        std::fs::remove_file(base.join("tokens.json")).unwrap();
        std::fs::remove_dir_all(base.join("librespot")).unwrap();
        std::fs::write(base.join("state").join("install-id"), "other-pc").unwrap();
        assert_eq!(restore(p, "wrong password").err().as_deref(), Some("That password is wrong."));
        assert!(!base.join("config.json").exists());
        let web = restore(p, "a long password").unwrap();
        assert!(web.contains("sc.prefs"));
        assert!(base.join("config.json").exists() && base.join("alert-sounds").join("follow.wav").exists());
        assert_eq!(std::fs::read_to_string(base.join("tokens.json")).unwrap(), r#"{"access_token":"secret"}"#);
        assert!(base.join("librespot").join("credentials.json").exists());
        assert_eq!(std::fs::read_to_string(base.join("state").join("install-id")).unwrap(), "other-pc");

        // (an old plain .zip: restored without a password, and never its sign-ins)
        let old = tmp.join("old.zip");
        {
            let mut z = zip::ZipWriter::new(std::fs::File::create(&old).unwrap());
            let o = zip::write::SimpleFileOptions::default();
            z.start_file(MARKER, o).unwrap();
            z.write_all(br#"{"app":"OmniPulse","version":1}"#).unwrap();
            z.start_file(WEB, o).unwrap();
            z.write_all(b"{}").unwrap();
            z.start_file("data/tokens.json", o).unwrap();
            z.write_all(b"planted").unwrap();
            z.start_file("data/config.json", o).unwrap();
            z.write_all(b"{}").unwrap();
            z.finish().unwrap();
        }
        assert!(!is_locked(old.to_str().unwrap()));
        restore(old.to_str().unwrap(), "").unwrap();
        assert_ne!(std::fs::read_to_string(base.join("tokens.json")).unwrap(), "planted");
        assert!(!wanted("../evil.json", true) && !wanted("alert-sounds/../../x", true) && !wanted("tokens.json", false) && wanted("tokens.json", true));
        assert!(restore(base.join("config.json").to_str().unwrap(), "").is_err());
        let _ = std::fs::remove_dir_all(&tmp);
    }
}

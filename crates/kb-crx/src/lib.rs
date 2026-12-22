use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Cursor};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;
use url::Url;
use zip::ZipArchive;

const CHROME_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.6723.117 Safari/537.36";
const MAX_CRX_DOWNLOAD_BYTES: u64 = 100 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledExtension {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub path: PathBuf,
    pub enabled: bool,
}

fn is_valid_ext_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'a'..=b'p'))
}

/// Extracts a 32-character Chrome Web Store extension ID (`'a'..='p'`) from new or legacy CWS URLs.
pub fn extract_cws_extension_id(raw_url: &str) -> Option<String> {
    let parsed = Url::parse(raw_url.trim()).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }

    let host = parsed.host_str()?;
    let segments: Vec<&str> = parsed
        .path_segments()?
        .filter(|seg| !seg.is_empty())
        .collect();

    let candidate = match host {
        "chromewebstore.google.com" => {
            if segments.first().copied() != Some("detail") {
                return None;
            }
            if segments.len() >= 3 && is_valid_ext_id(segments[2]) {
                Some(segments[2])
            } else if segments.len() >= 2 && is_valid_ext_id(segments[1]) {
                Some(segments[1])
            } else {
                None
            }
        }
        "chrome.google.com" => {
            if segments.get(0..2) != Some(&["webstore", "detail"][..]) {
                return None;
            }
            if segments.len() >= 4 && is_valid_ext_id(segments[3]) {
                Some(segments[3])
            } else if segments.len() >= 3 && is_valid_ext_id(segments[2]) {
                Some(segments[2])
            } else {
                None
            }
        }
        _ => None,
    };

    candidate.map(str::to_string)
}

/// Builds the official Chrome update CRX3/CRX2 download URL for the given extension ID.
pub fn crx_download_url(ext_id: &str) -> String {
    format!(
        "https://clients2.google.com/service/update2/crx?response=redirect&prodversion=130.0.6723.117&acceptformat=crx2,crx3&x=id%3D{ext_id}%26uc"
    )
}

fn validate_zip_entry_path(
    raw_name: &str,
    enclosed: Option<PathBuf>,
    is_symlink: bool,
) -> Result<PathBuf, String> {
    if is_symlink {
        return Err(format!("Symlink entry not allowed in CRX: {raw_name}"));
    }
    if raw_name.contains('\0') {
        return Err(format!("NUL byte in ZIP entry path: {raw_name}"));
    }
    if raw_name.starts_with('/') || raw_name.starts_with('\\') {
        return Err(format!("Absolute path in ZIP entry: {raw_name}"));
    }
    let bytes = raw_name.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(format!("Drive-prefixed path in ZIP entry: {raw_name}"));
    }
    if raw_name.split(['/', '\\']).any(|seg| seg == "..") {
        return Err(format!("Path traversal segment in ZIP entry: {raw_name}"));
    }

    let rel_path = enclosed.ok_or_else(|| format!("Unsafe ZIP entry path: {raw_name}"))?;
    for comp in rel_path.components() {
        if !matches!(comp, Component::Normal(_)) {
            return Err(format!(
                "Unsafe path component in ZIP entry: {raw_name}"
            ));
        }
    }

    Ok(rel_path)
}

fn parse_crx_zip_offset(crx_bytes: &[u8]) -> Result<usize, String> {
    if crx_bytes.len() < 12 || &crx_bytes[0..4] != b"Cr24" {
        return Err("Invalid CRX magic header (expected Cr24)".to_string());
    }

    let version = u32::from_le_bytes([crx_bytes[4], crx_bytes[5], crx_bytes[6], crx_bytes[7]]);
    let zip_start = match version {
        3 => {
            let header_len =
                u32::from_le_bytes([crx_bytes[8], crx_bytes[9], crx_bytes[10], crx_bytes[11]])
                    as usize;
            12usize
                .checked_add(header_len)
                .ok_or_else(|| "CRX3 header length overflow".to_string())?
        }
        2 => {
            if crx_bytes.len() < 16 {
                return Err("Truncated CRX2 header".to_string());
            }
            let pub_key_len =
                u32::from_le_bytes([crx_bytes[8], crx_bytes[9], crx_bytes[10], crx_bytes[11]])
                    as usize;
            let sig_len =
                u32::from_le_bytes([crx_bytes[12], crx_bytes[13], crx_bytes[14], crx_bytes[15]])
                    as usize;
            16usize
                .checked_add(pub_key_len)
                .and_then(|v| v.checked_add(sig_len))
                .ok_or_else(|| "CRX2 header length overflow".to_string())?
        }
        other => return Err(format!("Unsupported CRX version: {other}")),
    };

    if zip_start > crx_bytes.len() {
        return Err("Truncated CRX header exceeds buffer length".to_string());
    }

    Ok(zip_start)
}

struct ValidatedZipEntry {
    index: usize,
    rel_path: PathBuf,
    is_dir: bool,
}

/// Validates and unpacks CRX2/CRX3 bytes into `dest_dir`, then parses `manifest.json`.
pub fn extract_crx_bytes(
    crx_bytes: &[u8],
    dest_dir: &Path,
    ext_id: &str,
) -> Result<InstalledExtension, String> {
    let zip_start = parse_crx_zip_offset(crx_bytes)?;
    let zip_slice = &crx_bytes[zip_start..];
    let mut archive = ZipArchive::new(Cursor::new(zip_slice))
        .map_err(|e| format!("Invalid CRX ZIP payload: {e}"))?;

    // Pass 1: strictly validate every archive entry before creating any file on disk.
    let mut entries = Vec::with_capacity(archive.len());
    for i in 0..archive.len() {
        let file = archive
            .by_index(i)
            .map_err(|e| format!("Failed to read ZIP entry {i}: {e}"))?;
        let rel_path =
            validate_zip_entry_path(file.name(), file.enclosed_name(), file.is_symlink())?;
        if rel_path.as_os_str().is_empty() && !file.is_dir() {
            return Err("ZIP contains non-directory entry with empty path".to_string());
        }
        entries.push(ValidatedZipEntry {
            index: i,
            rel_path,
            is_dir: file.is_dir(),
        });
    }

    let dest_existed = dest_dir.exists();
    if let Err(err) = extract_validated_entries(&mut archive, &entries, dest_dir) {
        if !dest_existed {
            let _ = fs::remove_dir_all(dest_dir);
        }
        return Err(err);
    }

    match read_extension_manifest(dest_dir, ext_id) {
        Ok(ext) => Ok(ext),
        Err(err) => {
            if !dest_existed {
                let _ = fs::remove_dir_all(dest_dir);
            }
            Err(err)
        }
    }
}

fn extract_validated_entries(
    archive: &mut ZipArchive<Cursor<&[u8]>>,
    entries: &[ValidatedZipEntry],
    dest_dir: &Path,
) -> Result<(), String> {
    fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Failed to create extension directory {}: {e}", dest_dir.display()))?;

    for entry in entries {
        if entry.rel_path.as_os_str().is_empty() {
            continue;
        }
        let outpath = dest_dir.join(&entry.rel_path);
        if !outpath.starts_with(dest_dir) {
            return Err(format!(
                "Resolved entry escapes destination directory: {}",
                outpath.display()
            ));
        }

        if entry.is_dir {
            fs::create_dir_all(&outpath).map_err(|e| {
                format!("Failed to create directory {}: {e}", outpath.display())
            })?;
            continue;
        }

        if let Some(parent) = outpath.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                format!("Failed to create parent directory {}: {e}", parent.display())
            })?;
        }

        let mut file = archive
            .by_index(entry.index)
            .map_err(|e| format!("Failed to open ZIP entry {}: {e}", entry.index))?;
        let mut outfile = fs::File::create(&outpath)
            .map_err(|e| format!("Failed to create file {}: {e}", outpath.display()))?;
        io::copy(&mut file, &mut outfile)
            .map_err(|e| format!("Failed to extract file {}: {e}", outpath.display()))?;
    }

    Ok(())
}

/// Downloads a CRX archive from the Chrome Web Store and unpacks it under `extensions_root/<ext_id>`.
pub fn download_and_unpack_cws(
    ext_id: &str,
    extensions_root: &Path,
) -> Result<InstalledExtension, String> {
    if !is_valid_ext_id(ext_id) {
        return Err(format!("Invalid Chrome Web Store extension ID: {ext_id}"));
    }

    let url = crx_download_url(ext_id);
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .build();
    let agent: ureq::Agent = config.into();

    let mut response = agent
        .get(&url)
        .header("User-Agent", CHROME_USER_AGENT)
        .call()
        .map_err(|e| format!("Failed to download CRX for {ext_id}: {e}"))?;

    let crx_bytes = response
        .body_mut()
        .with_config()
        .limit(MAX_CRX_DOWNLOAD_BYTES)
        .read_to_vec()
        .map_err(|e| format!("Failed to read CRX response body for {ext_id}: {e}"))?;

    let dest_dir = extensions_root.join(ext_id);
    extract_crx_bytes(&crx_bytes, &dest_dir, ext_id)
}

fn load_locale_messages(
    dir: &Path,
    default_locale: Option<&str>,
) -> Option<serde_json::Map<String, serde_json::Value>> {
    let mut locales = Vec::new();
    if let Some(loc) = default_locale {
        if !loc.is_empty() && !loc.contains(['/', '\\']) && !loc.contains("..") {
            locales.push(loc);
        }
    }
    for fallback in ["en", "en_US", "en-US"] {
        if !locales.contains(&fallback) {
            locales.push(fallback);
        }
    }

    for locale in locales {
        let msg_path = dir.join("_locales").join(locale).join("messages.json");
        if let Ok(content) = fs::read_to_string(&msg_path) {
            if let Ok(serde_json::Value::Object(map)) = serde_json::from_str(&content) {
                return Some(map);
            }
        }
    }
    None
}

fn resolve_i18n_field(
    raw: &str,
    messages: Option<&serde_json::Map<String, serde_json::Value>>,
) -> Option<String> {
    if let Some(msg_key) = raw.strip_prefix("__MSG_").and_then(|s| s.strip_suffix("__")) {
        let map = messages?;
        let entry = map.get(msg_key).or_else(|| {
            map.iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(msg_key))
                .map(|(_, v)| v)
        })?;
        return entry
            .get("message")
            .and_then(|v| v.as_str())
            .map(str::to_string);
    }
    Some(raw.to_string())
}

/// Reads and parses `manifest.json` from an unpacked extension directory.
pub fn read_extension_manifest(
    dir: &Path,
    id_fallback: &str,
) -> Result<InstalledExtension, String> {
    let manifest_path = dir.join("manifest.json");
    let raw = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("Failed to read {}: {e}", manifest_path.display()))?;
    let manifest: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|e| format!("Invalid JSON in {}: {e}", manifest_path.display()))?;

    let default_locale = manifest.get("default_locale").and_then(|v| v.as_str());
    let needs_i18n = ["name", "description"].iter().any(|field| {
        manifest
            .get(*field)
            .and_then(|v| v.as_str())
            .is_some_and(|s| s.starts_with("__MSG_") && s.ends_with("__"))
    });
    let messages = if needs_i18n {
        load_locale_messages(dir, default_locale)
    } else {
        None
    };

    let name = manifest
        .get("name")
        .and_then(|v| v.as_str())
        .and_then(|raw_name| resolve_i18n_field(raw_name, messages.as_ref()))
        .unwrap_or_else(|| id_fallback.to_string());

    let version = manifest
        .get("version")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let description = manifest
        .get("description")
        .and_then(|v| v.as_str())
        .and_then(|raw_desc| resolve_i18n_field(raw_desc, messages.as_ref()))
        .unwrap_or_default();

    Ok(InstalledExtension {
        id: id_fallback.to_string(),
        name,
        version,
        description,
        path: dir.to_path_buf(),
        enabled: true,
    })
}

/// Scans `extensions_root` for unpacked extension subdirectories containing a valid `manifest.json`.
pub fn scan_installed_extensions(extensions_root: &Path) -> Vec<InstalledExtension> {
    let Ok(entries) = fs::read_dir(extensions_root) else {
        return Vec::new();
    };

    let mut extensions = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(dir_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if let Ok(ext) = read_extension_manifest(&path, dir_name) {
            extensions.push(ext);
        }
    }

    extensions.sort_by(|a, b| a.id.cmp(&b.id));
    extensions
}

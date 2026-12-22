use kb_crx::{
    crx_download_url, download_and_unpack_cws, extract_crx_bytes, extract_cws_extension_id,
    read_extension_manifest, scan_installed_extensions,
};
use std::fs;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        let id = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("kb_crx_test_{prefix}_{pid}_{id}"));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn build_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let buf = Cursor::new(Vec::new());
    let mut writer = ZipWriter::new(buf);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, data) in entries {
        writer.start_file(*name, options).expect("start zip entry");
        writer.write_all(data).expect("write zip entry");
    }
    writer.finish().expect("finish zip").into_inner()
}

fn build_crx3(header: &[u8], zip_bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"Cr24");
    out.extend_from_slice(&3u32.to_le_bytes());
    out.extend_from_slice(&(header.len() as u32).to_le_bytes());
    out.extend_from_slice(header);
    out.extend_from_slice(zip_bytes);
    out
}

fn build_crx2(pub_key: &[u8], sig: &[u8], zip_bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"Cr24");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(pub_key.len() as u32).to_le_bytes());
    out.extend_from_slice(&(sig.len() as u32).to_le_bytes());
    out.extend_from_slice(pub_key);
    out.extend_from_slice(sig);
    out.extend_from_slice(zip_bytes);
    out
}

#[test]
fn extracts_cws_extension_ids_from_new_and_legacy_urls() {
    let valid_id = "cjpalhdlnbpafiamejdnhcphjbkeiagm";

    assert_eq!(
        extract_cws_extension_id(&format!(
            "https://chromewebstore.google.com/detail/ublock-origin/{valid_id}"
        )),
        Some(valid_id.to_string())
    );
    assert_eq!(
        extract_cws_extension_id(&format!(
            "https://chromewebstore.google.com/detail/ublock-origin/{valid_id}?hl=en"
        )),
        Some(valid_id.to_string())
    );
    assert_eq!(
        extract_cws_extension_id(&format!(
            "https://chromewebstore.google.com/detail/{valid_id}"
        )),
        Some(valid_id.to_string())
    );
    assert_eq!(
        extract_cws_extension_id(&format!(
            "https://chrome.google.com/webstore/detail/ublock-origin/{valid_id}"
        )),
        Some(valid_id.to_string())
    );
    assert_eq!(
        extract_cws_extension_id(&format!(
            "https://chrome.google.com/webstore/detail/{valid_id}"
        )),
        Some(valid_id.to_string())
    );

    // Non-store hosts and malformed IDs
    assert_eq!(
        extract_cws_extension_id(&format!("https://example.com/detail/{valid_id}")),
        None
    );
    assert_eq!(
        extract_cws_extension_id("https://chromewebstore.google.com/detail/short/abc"),
        None
    );
    assert_eq!(
        extract_cws_extension_id(
            "https://chromewebstore.google.com/detail/bad/zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz"
        ),
        None
    );
    assert_eq!(
        extract_cws_extension_id(
            "https://chromewebstore.google.com/detail/upper/CJPALHDLNBPAFIAMEJDNHCPHJBKEIAGM"
        ),
        None
    );
    assert_eq!(
        extract_cws_extension_id("https://chromewebstore.google.com/category/extensions"),
        None
    );
    assert_eq!(extract_cws_extension_id("not a url"), None);

    assert_eq!(
        crx_download_url(valid_id),
        format!(
            "https://clients2.google.com/service/update2/crx?response=redirect&prodversion=130.0.6723.117&acceptformat=crx2,crx3&x=id%3D{valid_id}%26uc"
        )
    );
}

#[test]
fn unpacks_valid_crx3_archive_and_reads_manifest() {
    let tmp = TempDir::new("crx3_valid");
    let ext_id = "cjpalhdlnbpafiamejdnhcphjbkeiagm";
    let dest_dir = tmp.path().join(ext_id);

    let manifest = br#"{
        "manifest_version": 3,
        "name": "Test Blocker",
        "version": "1.2.3",
        "description": "Fast synthetic test extension"
    }"#;
    let worker = b"console.log('ready');";

    let zip_bytes = build_zip(&[
        ("manifest.json", manifest),
        ("background/worker.js", worker),
    ]);
    let crx_bytes = build_crx3(b"dummy-protobuf-header", &zip_bytes);

    let ext = extract_crx_bytes(&crx_bytes, &dest_dir, ext_id).expect("unpack valid crx3");
    assert_eq!(ext.id, ext_id);
    assert_eq!(ext.name, "Test Blocker");
    assert_eq!(ext.version, "1.2.3");
    assert_eq!(ext.description, "Fast synthetic test extension");
    assert_eq!(ext.path, dest_dir);
    assert!(ext.enabled);

    assert!(dest_dir.join("manifest.json").is_file());
    assert_eq!(
        fs::read(dest_dir.join("background/worker.js")).expect("read worker.js"),
        worker
    );
}

#[test]
fn rejects_zip_slip_and_truncated_crx_headers() {
    let tmp = TempDir::new("crx_security");
    let ext_id = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let dest_dir = tmp.path().join("ext_dest");

    // 1. Zip-slip with ../evil.txt after a benign manifest.json
    let manifest = br#"{"name":"Safe","version":"1.0"}"#;
    let slip_zip = build_zip(&[
        ("manifest.json", manifest),
        ("../evil.txt", b"pwned"),
    ]);
    let slip_crx = build_crx3(b"hdr", &slip_zip);

    let res = extract_crx_bytes(&slip_crx, &dest_dir, ext_id);
    assert!(res.is_err(), "expected zip-slip to fail");
    assert!(
        !tmp.path().join("evil.txt").exists(),
        "evil.txt must never be written outside dest_dir"
    );
    assert!(
        !dest_dir.join("manifest.json").exists(),
        "must validate all entries before extracting any file"
    );

    // 2. Absolute path & drive letter traversal
    let abs_zip = build_zip(&[("/abs_evil.txt", b"pwned")]);
    assert!(extract_crx_bytes(&build_crx3(b"hdr", &abs_zip), &dest_dir, ext_id).is_err());

    let drive_zip = build_zip(&[("C:\\drive_evil.txt", b"pwned")]);
    assert!(extract_crx_bytes(&build_crx3(b"hdr", &drive_zip), &dest_dir, ext_id).is_err());

    // 3. Invalid magic
    let bad_magic = b"NOPE\x03\x00\x00\x00\x00\x00\x00\x00";
    assert!(extract_crx_bytes(bad_magic, &dest_dir, ext_id).is_err());

    // 4. Truncated headers
    assert!(extract_crx_bytes(b"Cr24\x03\x00", &dest_dir, ext_id).is_err());
    let mut trunc_crx3 = Vec::from(&b"Cr24"[..]);
    trunc_crx3.extend_from_slice(&3u32.to_le_bytes());
    trunc_crx3.extend_from_slice(&9999u32.to_le_bytes());
    trunc_crx3.extend_from_slice(b"short");
    assert!(extract_crx_bytes(&trunc_crx3, &dest_dir, ext_id).is_err());

    // 5. Unsupported CRX version
    let mut bad_ver = Vec::from(&b"Cr24"[..]);
    bad_ver.extend_from_slice(&9u32.to_le_bytes());
    bad_ver.extend_from_slice(&0u32.to_le_bytes());
    assert!(extract_crx_bytes(&bad_ver, &dest_dir, ext_id).is_err());
}

#[test]
fn unpacks_crx2_and_resolves_localized_manifest_messages() {
    let tmp = TempDir::new("crx2_i18n");
    let ext_id = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    let dest_dir = tmp.path().join(ext_id);

    let manifest = br#"{
        "manifest_version": 3,
        "name": "__MSG_extName__",
        "version": "2.0.1",
        "description": "__MSG_extDesc__"
    }"#;
    let messages = br#"{
        "extname": { "message": "Localized Name" },
        "extDesc": { "message": "Localized Description" }
    }"#;

    let zip_bytes = build_zip(&[
        ("manifest.json", manifest),
        ("_locales/en/messages.json", messages),
    ]);
    let crx2 = build_crx2(b"pubkey", b"signature", &zip_bytes);

    let ext = extract_crx_bytes(&crx2, &dest_dir, ext_id).expect("unpack crx2");
    assert_eq!(ext.name, "Localized Name");
    assert_eq!(ext.description, "Localized Description");
    assert_eq!(ext.version, "2.0.1");

    // Fallback when __MSG_*__ key cannot be resolved
    let fallback_dir = tmp.path().join("fallback_ext");
    fs::create_dir_all(&fallback_dir).expect("create fallback dir");
    fs::write(
        fallback_dir.join("manifest.json"),
        br#"{"name":"__MSG_missingName__","version":"1.0","description":"__MSG_missingDesc__"}"#,
    )
    .expect("write fallback manifest");
    let fallback_ext =
        read_extension_manifest(&fallback_dir, ext_id).expect("read fallback manifest");
    assert_eq!(fallback_ext.name, ext_id);
    assert_eq!(fallback_ext.description, "");
}

#[test]
fn scans_installed_extensions_and_validates_download_id() {
    let tmp = TempDir::new("scan_ext");
    let id1 = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let id2 = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    let dir1 = tmp.path().join(id1);
    let dir2 = tmp.path().join(id2);
    let invalid_dir = tmp.path().join("not_an_extension");

    fs::create_dir_all(&dir1).expect("create dir1");
    fs::create_dir_all(&dir2).expect("create dir2");
    fs::create_dir_all(&invalid_dir).expect("create invalid_dir");

    fs::write(
        dir1.join("manifest.json"),
        br#"{"name":"Alpha","version":"1.0.0","description":"First"}"#,
    )
    .expect("write m1");
    fs::write(
        dir2.join("manifest.json"),
        br#"{"name":"Beta","version":"2.0.0","description":"Second"}"#,
    )
    .expect("write m2");

    let mut scanned = scan_installed_extensions(tmp.path());
    scanned.sort_by(|a, b| a.id.cmp(&b.id));
    assert_eq!(scanned.len(), 2);
    assert_eq!(scanned[0].id, id1);
    assert_eq!(scanned[0].name, "Alpha");
    assert_eq!(scanned[1].id, id2);
    assert_eq!(scanned[1].name, "Beta");

    // Invalid ID rejected before any network request
    assert!(download_and_unpack_cws("invalid-id", tmp.path()).is_err());
}

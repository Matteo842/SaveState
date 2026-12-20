//! `cloud-parity`: uploads the same profile folder with the 3.x `WebDAV` and
//! FTP providers and with `ss-cloud`, each to its own local test server
//! (`ss-cloud-testkit`), then compares the two remote trees file by file
//! (path and size). It also checks that 4.0 lists what 3.x uploaded.
//!
//! Google Drive the same way, against two fake Googles (in memory): the
//! 3.x `GoogleDriveManager` (real `googleapiclient`, bundled discovery
//! document, ready-made access token) and 4.0 each upload, the trees are
//! compared with MD5, and each side lists what the other uploaded.
//!
//! Everything lives in `rust/target/cloud-parity/` (deleted at the end
//! unless `--keep-sandbox`). No real server, account or password is used.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use jiff::tz::TimeZone;
use ss_cloud::google::{GoogleClient, GoogleEndpoints, GoogleSetup};
use ss_cloud::providers::Trust;
use ss_cloud::providers::ftp::{FtpOptions, FtpProvider};
use ss_cloud::providers::gdrive::{GoogleDriveOptions, GoogleDriveProvider, TEST_RETRY};
use ss_cloud::providers::webdav::{WebDavOptions, WebDavProvider};
use ss_cloud::sync::{Direction, ExecuteOptions, SyncPolicy, execute, local_folder, plan};
use ss_cloud::{CancelToken, NoProgress, Secret, StorageProvider};
use ss_cloud_testkit::gdrive::{CLIENT_ID, CLIENT_SECRET, FakeDrive};
use ss_cloud_testkit::{FtpServer, FtpSetup, WebDavServer};
use ss_model::FolderName;
use ss_store::LockedBackups;

/// A profile name with a space, `&` and `'`: the URL encoding matters.
const PROFILE: &str = "Zelda BotW & Link's";
const BACKUPS: [&str; 3] = ["20261201_100000", "20261202_100000", "20261203_100000"];

pub struct Options {
    python: String,
    keep_sandbox: bool,
}

impl Options {
    pub fn parse(args: &[String]) -> Result<Self, String> {
        let mut options = Self {
            python: "python".to_owned(),
            keep_sandbox: false,
        };
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--python" => {
                    options
                        .python
                        .clone_from(args.next().ok_or("--python needs a value")?);
                }
                "--keep-sandbox" => options.keep_sandbox = true,
                other => return Err(format!("unknown option for cloud-parity: {other}")),
            }
        }
        Ok(options)
    }
}

pub fn run(options: &Options) -> Result<(), String> {
    let xtask = Path::new(env!("CARGO_MANIFEST_DIR"));
    let workspace = xtask.parent().ok_or("xtask has no parent folder")?;
    let repo = workspace.parent().ok_or("rust/ has no parent folder")?;
    let sandbox = workspace.join("target").join("cloud-parity");
    if sandbox.exists() {
        fs::remove_dir_all(&sandbox).map_err(|e| format!("{}: {e}", sandbox.display()))?;
    }
    let local = sandbox.join("local");
    let profile_dir = local.join(PROFILE);
    fs::create_dir_all(&profile_dir).map_err(|e| e.to_string())?;
    for (index, stamp) in BACKUPS.iter().enumerate() {
        let name = format!("Backup_{PROFILE}_{stamp}.zip");
        write_zip(&profile_dir.join(name), index)?;
    }
    let mut remotes = BTreeMap::new();
    for side in ["3x-webdav", "3x-ftp", "40-webdav", "40-ftp"] {
        let dir = sandbox.join(side);
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        remotes.insert(side, dir);
    }

    // 3.x.
    let old_dav = WebDavServer::start(&remotes["3x-webdav"]);
    let old_ftp = FtpServer::start(&remotes["3x-ftp"], &FtpSetup::default());
    let output = run_3x(options, repo, &sandbox, &profile_dir, &old_dav, &old_ftp)?;
    println!("3.x: {}", String::from_utf8_lossy(&output.stdout).trim());

    // 4.0.
    let new_dav = WebDavServer::start(&remotes["40-webdav"]);
    let new_ftp = FtpServer::start(&remotes["40-ftp"], &FtpSetup::default());
    let mut webdav = WebDavProvider::new(WebDavOptions {
        url: new_dav.url().to_owned(),
        username: String::new(),
        password: None,
        use_digest: false,
        trust: Trust::System,
    });
    let mut ftp = FtpProvider::new(ftp_options(new_ftp.port()));
    upload_40(&mut webdav, &local)?;
    upload_40(&mut ftp, &local)?;

    let mut problems = Vec::new();
    for kind in ["webdav", "ftp"] {
        let old = tree(&remotes[format!("3x-{kind}").as_str()]);
        let new = tree(&remotes[format!("40-{kind}").as_str()]);
        if old.is_empty() {
            problems.push(format!("{kind}: 3.x uploaded nothing"));
        }
        if old == new {
            println!("{kind}: same remote tree ({} files)", old.len());
        } else {
            problems.push(format!(
                "{kind}: remote trees differ\n  3.x: {old:?}\n  4.0: {new:?}"
            ));
        }
    }

    // 4.0 reads what 3.x wrote.
    let mut webold_dav = WebDavProvider::new(WebDavOptions {
        url: old_dav.url().to_owned(),
        username: String::new(),
        password: None,
        use_digest: false,
        trust: Trust::System,
    });
    let mut reader_ftp = FtpProvider::new(ftp_options(old_ftp.port()));
    for (kind, provider) in [
        ("webdav", &mut webold_dav as &mut dyn StorageProvider),
        ("ftp", &mut reader_ftp),
    ] {
        provider.connect().map_err(|e| e.to_string())?;
        let listed = provider.list().map_err(|e| e.to_string())?;
        let names: Vec<(&str, usize)> = listed
            .iter()
            .map(|f| (f.name.as_str(), f.files.len()))
            .collect();
        if names == [(PROFILE, BACKUPS.len())] {
            println!("{kind}: 4.0 lists the 3.x upload");
        } else {
            problems.push(format!("{kind}: 4.0 lists {names:?} in the 3.x upload"));
        }
    }

    problems.extend(gdrive_parity(
        options,
        repo,
        &sandbox,
        &profile_dir,
        &local,
    )?);

    drop((old_dav, old_ftp, new_dav, new_ftp));
    if !options.keep_sandbox {
        let _ = fs::remove_dir_all(&sandbox);
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems.join("\n"))
    }
}

/// Runs `parity_cloud.py`: the 3.x providers upload to the "3x" servers.
fn run_3x(
    options: &Options,
    repo: &Path,
    sandbox: &Path,
    profile_dir: &Path,
    old_dav: &WebDavServer,
    old_ftp: &FtpServer,
) -> Result<std::process::Output, String> {
    let xtask = Path::new(env!("CARGO_MANIFEST_DIR"));
    let user_site = python_user_site(&options.python)?;
    let output = Command::new(&options.python)
        .arg("-B")
        .arg(xtask.join("python").join("parity_cloud.py"))
        .arg(repo)
        .arg(&user_site)
        .arg(profile_dir)
        .arg(PROFILE)
        .arg(old_dav.url())
        .arg(old_ftp.port().to_string())
        .current_dir(sandbox)
        .env_remove("PYTHONPATH")
        .env("PYTHONUTF8", "1")
        .output()
        .map_err(|e| format!("cannot start {}: {e}", options.python))?;
    if !output.status.success() {
        return Err(format!(
            "parity_cloud.py failed\n{}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(output)
}

/// A 4.0 Google Drive provider for a fake Google, signed in.
fn drive_provider(drive: &FakeDrive) -> GoogleDriveProvider {
    GoogleDriveProvider::new(GoogleDriveOptions {
        setup: GoogleSetup {
            client: Some(GoogleClient {
                client_id: CLIENT_ID.to_owned(),
                client_secret: Secret::new(CLIENT_SECRET),
            }),
            endpoints: GoogleEndpoints {
                authorize: drive.authorize_url(),
                token: drive.token_url(),
                api: drive.url().to_owned(),
            },
            retry: TEST_RETRY,
        },
        refresh_token: Secret::new(drive.issue_refresh_token()),
        chunk_size: None,
    })
}

/// Google Drive: 4.0 uploads to one fake Drive, then `parity_gdrive.py`
/// makes 3.x upload to another and list the 4.0 one. Returns the problems.
fn gdrive_parity(
    options: &Options,
    repo: &Path,
    sandbox: &Path,
    profile_dir: &Path,
    local: &Path,
) -> Result<Vec<String>, String> {
    let old = FakeDrive::start();
    let new = FakeDrive::start();
    upload_40(&mut drive_provider(&new), local)?;

    let appdata = sandbox.join("3x-appdata");
    fs::create_dir_all(&appdata).map_err(|e| e.to_string())?;
    let xtask = Path::new(env!("CARGO_MANIFEST_DIR"));
    let user_site = python_user_site(&options.python)?;
    let output = Command::new(&options.python)
        .arg("-B")
        .arg(xtask.join("python").join("parity_gdrive.py"))
        .arg(repo)
        .arg(&user_site)
        .arg(&appdata)
        .arg(profile_dir)
        .arg(PROFILE)
        .arg(old.url())
        .arg(old.issue_access_token())
        .arg(new.url())
        .arg(new.issue_access_token())
        .current_dir(sandbox)
        .env_remove("PYTHONPATH")
        .env("PYTHONUTF8", "1")
        .output()
        .map_err(|e| format!("cannot start {}: {e}", options.python))?;
    if !output.status.success() {
        return Err(format!(
            "parity_gdrive.py failed\n{}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    println!("3.x Google Drive: {}", stdout.trim());
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !stderr.trim().is_empty() {
        println!("3.x Google Drive log:\n{}", stderr.trim());
    }
    let result: serde_json::Value =
        serde_json::from_str(stdout.trim()).map_err(|e| format!("parity_gdrive.py: {e}"))?;

    let mut problems = Vec::new();
    let uploaded = result["upload"]["uploaded_count"].as_u64();
    if uploaded != Some(BACKUPS.len() as u64) {
        problems.push(format!("gdrive: 3.x uploaded {uploaded:?} files"));
    }
    let (old_tree, new_tree) = (old.tree(), new.tree());
    if old_tree == new_tree {
        println!(
            "gdrive: same remote tree ({} entries, MD5 equal)",
            old_tree.len()
        );
    } else {
        problems.push(format!(
            "gdrive: remote trees differ\n  3.x: {old_tree:?}\n  4.0: {new_tree:?}"
        ));
    }
    let listed_by_3x: Vec<(String, u64)> =
        result["list"].as_array().map_or_else(Vec::new, |rows| {
            rows.iter()
                .map(|r| {
                    (
                        r["name"].as_str().unwrap_or_default().to_owned(),
                        r["file_count"].as_u64().unwrap_or_default(),
                    )
                })
                .collect()
        });
    if listed_by_3x == [(PROFILE.to_owned(), BACKUPS.len() as u64)] {
        println!("gdrive: 3.x lists the 4.0 upload");
    } else {
        problems.push(format!(
            "gdrive: 3.x lists {listed_by_3x:?} in the 4.0 upload"
        ));
    }
    let mut reader = drive_provider(&old);
    reader.connect().map_err(|e| e.to_string())?;
    let listed = reader.list().map_err(|e| e.to_string())?;
    let names: Vec<(&str, usize)> = listed
        .iter()
        .map(|f| (f.name.as_str(), f.files.len()))
        .collect();
    if names == [(PROFILE, BACKUPS.len())] {
        println!("gdrive: 4.0 lists the 3.x upload");
    } else {
        problems.push(format!("gdrive: 4.0 lists {names:?} in the 3.x upload"));
    }
    Ok(problems)
}

fn ftp_options(port: u16) -> FtpOptions {
    FtpOptions {
        host: "127.0.0.1".to_owned(),
        port,
        username: "anonymous".to_owned(),
        password: None,
        base_path: "/".to_owned(),
        use_tls: false,
        passive: true,
        trust: Trust::System,
    }
}

/// The 4.0 upload: the sync plan and executor, as the service runs them.
fn upload_40(provider: &mut dyn StorageProvider, local: &Path) -> Result<(), String> {
    provider.connect().map_err(|e| e.to_string())?;
    let folder = FolderName::from_stored(PROFILE).ok_or("profile name")?;
    let time_zone = TimeZone::system();
    let here = local_folder(
        local,
        &folder,
        Some(PROFILE),
        &LockedBackups::Known(BTreeMap::new()),
        &time_zone,
    )
    .map_err(|e| e.to_string())?;
    let remote = provider.list().map_err(|e| e.to_string())?;
    let planned = plan(
        &[here],
        &remote,
        &SyncPolicy {
            direction: Direction::Upload,
            max_backups: None,
            storage: None,
            time_zone,
        },
    );
    let report = execute(
        provider,
        &planned,
        &ExecuteOptions {
            backup_root: local,
            bytes_per_second: None,
            commit_message: "parity",
        },
        &mut NoProgress,
        &CancelToken::new(),
    );
    if report.is_success() {
        Ok(())
    } else {
        Err(format!("4.0 upload failed: {:?}", report.outcomes))
    }
}

/// Every file under `root`: relative path (with `/`) and size.
fn tree(root: &Path) -> BTreeMap<String, u64> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, u64>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.filter_map(Result::ok) {
            let path: PathBuf = entry.path();
            if path.is_dir() {
                walk(root, &path, out);
            } else if let Ok(meta) = entry.metadata() {
                let relative = path
                    .strip_prefix(root)
                    .map_or_default(|p| p.to_string_lossy().replace('\\', "/"));
                out.insert(relative, meta.len());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

/// A small valid zip, different for each `index`.
fn write_zip(path: &Path, index: usize) -> Result<(), String> {
    let file = fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut zip = zip::ZipWriter::new(file);
    zip.start_file("slot.sav", zip::write::SimpleFileOptions::default())
        .map_err(|e| e.to_string())?;
    zip.write_all(format!("save {index} {}", "x".repeat(index * 100)).as_bytes())
        .map_err(|e| e.to_string())?;
    zip.finish().map_err(|e| e.to_string())?;
    Ok(())
}

/// The user site-packages of the real Python (`requests` for the 3.x
/// `WebDAV` provider).
fn python_user_site(python: &str) -> Result<String, String> {
    let output = Command::new(python)
        .args(["-c", "import site; print(site.getusersitepackages())"])
        .output()
        .map_err(|e| format!("cannot start {python}: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "{python} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

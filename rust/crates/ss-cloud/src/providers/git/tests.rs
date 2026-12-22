use std::io::Cursor;
use std::process::Command;

use super::*;

fn git_in(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .expect("git is installed");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn options(repo: &Path, remote: &str) -> GitOptions {
    GitOptions {
        repo_path: repo.to_path_buf(),
        remote_url: remote.to_owned(),
        branch: "main".to_owned(),
        auto_push: true,
        auto_pull: true,
    }
}

fn bare_remote(dir: &Path) -> String {
    fs::create_dir_all(dir).unwrap();
    git_in(dir, &["init", "--bare", "-q"]);
    dir.display().to_string().replace('\\', "/")
}

fn folder(name: &str) -> FolderName {
    FolderName::from_stored(name).unwrap()
}

#[test]
fn backups_are_committed_and_pushed_once_per_batch() {
    let temp = tempfile::tempdir().unwrap();
    let remote = bare_remote(&temp.path().join("remote.git"));
    let repo = temp.path().join("repo");
    let mut provider = GitProvider::new(options(&repo, &remote));
    provider.connect().unwrap();
    let root = repo.join("SaveState_Backups");
    assert_eq!(
        fs::read_to_string(root.join(".gitignore")).unwrap(),
        GITIGNORE_TEXT
    );

    let game = folder("Game");
    for name in ["Backup_a.zip", "Backup_b.zip"] {
        provider
            .upload(&game, name, &mut Cursor::new(b"data".to_vec()), 4)
            .unwrap();
    }
    provider.finish("SaveState: sync Game").unwrap();

    let log = git_in(&repo, &["log", "--format=%s"]);
    assert_eq!(log, "SaveState: sync Game", "one commit for the batch");
    let pushed = git_in(
        Path::new(&remote),
        &["ls-tree", "-r", "--name-only", "main"],
    );
    assert_eq!(
        pushed.lines().collect::<Vec<_>>(),
        [
            "SaveState_Backups/.gitignore",
            "SaveState_Backups/Game/Backup_a.zip",
            "SaveState_Backups/Game/Backup_b.zip",
        ]
    );

    // Nothing changed: no empty commit.
    provider.finish("again").unwrap();
    assert_eq!(git_in(&repo, &["rev-list", "--count", "HEAD"]), "1");

    // A second computer sees the backups after connecting (pull).
    let other = temp.path().join("other");
    let mut second = GitProvider::new(options(&other, &remote));
    second.connect().unwrap();
    let listed = second.list().unwrap();
    assert_eq!(
        listed.len(),
        1,
        ".gitignore and hidden folders are not profiles"
    );
    assert_eq!(listed[0].files.len(), 2);

    second.delete_folder(&game).unwrap();
    second.finish("SaveState: remove Game").unwrap();
    provider.connect().unwrap();
    assert_eq!(provider.list().unwrap().len(), 0);
}

#[test]
fn without_a_remote_commits_stay_local() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    let mut provider = GitProvider::new(options(&repo, ""));
    provider.connect().unwrap();
    provider
        .upload(&folder("G"), "Backup_a.zip", &mut Cursor::new(vec![1]), 1)
        .unwrap();
    provider.finish("SaveState: sync G").unwrap();
    assert_eq!(git_in(&repo, &["rev-list", "--count", "HEAD"]), "1");
    assert_eq!(git_in(&repo, &["symbolic-ref", "--short", "HEAD"]), "main");
    let quota = provider.quota().unwrap().unwrap();
    assert!(quota.app_usage.unwrap() >= 1);
    assert_eq!(quota.total, None);
}

/// 3.x `_pull_if_needed` checked `"does not appear to be a git repository"
/// not in out`, so almost every failure counted as success and the upload
/// went on against a remote it could not reach.
#[test]
fn differs_from_3x_a_failed_pull_stops_the_operation() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    let missing = temp.path().join("no-such-remote").display().to_string();
    let mut provider = GitProvider::new(options(&repo, &missing));
    let error = provider.connect().unwrap_err();
    assert!(matches!(error, CloudError::Git { ref command, .. } if command == "pull"));
}

#[test]
fn a_wrong_branch_name_is_refused_every_time() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    for name in ["two words", "-x", "a..b"] {
        let mut wrong = options(&repo, "");
        wrong.branch = name.to_owned();
        // The second try used to find the repository of the first one.
        for _ in 0..2 {
            let error = GitProvider::new(wrong.clone()).connect().unwrap_err();
            assert!(matches!(error, CloudError::Git { .. }), "{name}: {error}");
            assert!(!repo.join(".git").exists(), "{name}");
        }
    }
    GitProvider::new(options(&repo, "")).connect().unwrap();
}

#[test]
fn a_branch_missing_on_the_remote_is_fine() {
    assert!(is_missing_remote_branch(
        "fatal: couldn't find remote ref main"
    ));
    assert!(!is_missing_remote_branch(
        "fatal: 'x' does not appear to be a git repository"
    ));
    assert!(!is_missing_remote_branch("fatal: Authentication failed"));
}

/// 3.x added `origin` only right after `git init`: a remote URL entered
/// later was never used.
#[test]
fn differs_from_3x_origin_is_added_when_the_remote_is_set_later() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    GitProvider::new(options(&repo, "")).connect().unwrap();
    let remote = bare_remote(&temp.path().join("remote.git"));
    let mut provider = GitProvider::new(options(&repo, &remote));
    provider.connect().unwrap();
    assert_eq!(git_in(&repo, &["remote", "get-url", "origin"]), remote);
    provider.finish("SaveState: sync").unwrap();
    assert_eq!(
        git_in(Path::new(&remote), &["rev-list", "--count", "main"]),
        "1"
    );
}

/// 3.x ignored the result of `git push`; here the error reaches the caller.
#[test]
fn differs_from_3x_a_failed_push_is_reported() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    let remote = bare_remote(&temp.path().join("remote.git"));
    let mut provider = GitProvider::new(options(&repo, &remote));
    provider.connect().unwrap();
    // The remote disappears between connect and push.
    fs::remove_dir_all(&remote).unwrap();
    provider
        .upload(&folder("G"), "Backup_a.zip", &mut Cursor::new(vec![1]), 1)
        .unwrap();
    let error = provider.finish("SaveState: sync G").unwrap_err();
    assert!(matches!(error, CloudError::Git { ref command, .. } if command.starts_with("push")));
}

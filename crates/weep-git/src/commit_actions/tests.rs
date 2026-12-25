use super::*;
use std::fs;

fn history(test: impl FnOnce(&Repo, &str, &BranchHead)) {
    if std::process::Command::new("git")
        .arg("--version")
        .output()
        .is_err()
    {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let repo = Repo { root: root.into() };
    let run = |args: &[&str]| git(root, args).unwrap();
    run(&["init", "-q", "-b", "trunk"]);
    run(&["config", "user.name", "WEEP"]);
    run(&["config", "user.email", "weep@example.com"]);
    run(&["config", "commit.gpgsign", "false"]);
    assert!(repo.current_branch_head().is_err());
    fs::write(root.join(".gitignore"), "cache\n").unwrap();
    for file in ["note", "other", "cache"] {
        fs::write(root.join(file), "one").unwrap();
    }
    run(&["add", "-f", "."]);
    run(&["commit", "-m", "one"]);
    let first = repo.head_id().unwrap();
    fs::remove_file(root.join("cache")).unwrap();
    fs::write(root.join("note"), "two").unwrap();
    run(&["commit", "-am", "two"]);
    let head = BranchHead {
        branch: "trunk".into(),
        id: repo.head_id().unwrap(),
    };
    assert_eq!(repo.current_branch_head().unwrap(), head);
    test(&repo, &first, &head);
}

#[test]
fn commit_actions_only_accept_full_ids_of_commits() {
    history(|repo, first, head| {
        let run = |args: &[&str]| git(&repo.root, args).unwrap();
        run(&["tag", "-a", "marker", "-m", "marker", first]);
        for object in ["marker", "HEAD:note", "HEAD^{tree}"] {
            let id = String::from_utf8(run(&["rev-parse", object])).unwrap();
            assert!(repo.checkout_commit(id.trim()).is_err());
        }
        for id in ["HEAD", "--hard", &first[..12], &"0".repeat(40)] {
            assert!(repo.checkout_commit(id).is_err());
            assert!(repo.create_branch_at("topic", id).is_err());
            assert!(repo.reset_branch(head, id, ResetMode::Soft).is_err());
        }
        assert!(!repo.branch_exists("topic"));
        assert!(repo.create_branch_at("--force", first).is_err());
        assert!(repo.create_branch_at("trunk", first).is_err());
        assert_eq!(&repo.current_branch_head().unwrap(), head);
        repo.checkout_commit(first).unwrap();
        assert_eq!(repo.head_id().as_deref(), Some(first));
        assert!(repo.current_branch_head().is_err());
        assert!(repo.reset_branch(head, &head.id, ResetMode::Mixed).is_err());
        repo.create_branch_at("team/topic", &head.id).unwrap();
        assert_eq!(repo.current_branch_head().unwrap().branch, "team/topic");
        assert_eq!(repo.head_id(), Some(head.id.clone()));
    });
}

#[test]
fn a_sha256_commit_requires_all_64_digits() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    if git(root, &["init", "-q", "--object-format=sha256"]).is_err() {
        return;
    }
    let repo = Repo { root: root.into() };
    git(
        root,
        &[
            "-c",
            "user.name=WEEP",
            "-c",
            "user.email=weep@example.com",
            "commit",
            "--no-gpg-sign",
            "--allow-empty",
            "-m",
            "example",
        ],
    )
    .unwrap();
    let id = repo.head_id().unwrap();
    assert_eq!(id.len(), 64);
    assert!(repo.checkout_commit(&id[..40]).is_err());
    repo.checkout_commit(&id).unwrap();
    assert_eq!(repo.head_id(), Some(id));
}

#[test]
fn a_branch_spelled_like_a_full_id_cannot_redirect_a_history_action() {
    history(|repo, first, head| {
        git(&repo.root, &["branch", first, &head.id]).unwrap();
        repo.checkout_commit(first).unwrap();
        assert_eq!(repo.head_id().as_deref(), Some(first));
        repo.create_branch_at("copy", first).unwrap();
        assert_eq!(repo.head_id().as_deref(), Some(first));
    });
}

#[test]
fn reset_checks_both_branch_and_head_after_confirmation() {
    history(|repo, first, head| {
        repo.create_branch_at("same", &head.id).unwrap();
        assert!(repo.reset_branch(head, first, ResetMode::Soft).is_err());
        assert_eq!(repo.head_id(), Some(head.id.clone()));
        repo.checkout_local("trunk").unwrap();
        git(&repo.root, &["commit", "--allow-empty", "-m", "moved"]).unwrap();
        let moved = repo.current_branch_head().unwrap();
        assert!(repo.reset_branch(head, first, ResetMode::Mixed).is_err());
        assert_eq!(repo.current_branch_head().unwrap(), moved);
    });
}

#[test]
fn resets_preserve_uncommitted_work_and_apply_the_selected_index_policy() {
    for mode in [ResetMode::Soft, ResetMode::Mixed, ResetMode::Keep] {
        history(|repo, first, head| {
            let root = &repo.root;
            fs::write(root.join("other"), "local").unwrap();
            git(root, &["add", "other"]).unwrap();
            git(root, &["update-index", "--assume-unchanged", ".gitignore"]).unwrap();
            fs::write(root.join("extra"), "untracked").unwrap();
            repo.reset_branch(head, first, mode).unwrap();
            assert_eq!(repo.current_branch_head().unwrap().id, first);
            assert_eq!(fs::read(root.join("extra")).unwrap(), b"untracked");
            assert_eq!(fs::read(root.join("other")).unwrap(), b"local");
            let index = |name| git(root, &["show", name]).unwrap();
            if mode == ResetMode::Soft {
                assert_eq!(index(":note"), b"two");
                assert_eq!(index(":other"), b"local");
            } else {
                assert_eq!(index(":note"), b"one");
                assert_eq!(index(":other"), b"one");
            }
            let note = if mode == ResetMode::Keep {
                b"one"
            } else {
                b"two"
            };
            assert_eq!(fs::read(root.join("note")).unwrap(), note);
        });
    }
}

#[test]
fn a_partly_staged_file_always_keeps_both_versions() {
    history(|repo, first, head| {
        let root = &repo.root;
        fs::write(root.join("note"), "staged").unwrap();
        git(root, &["add", "note"]).unwrap();
        fs::write(root.join("note"), "edited").unwrap();
        for mode in [ResetMode::Mixed, ResetMode::Keep] {
            assert!(repo.reset_branch(head, first, mode).is_err());
        }
        repo.reset_branch(head, first, ResetMode::Soft).unwrap();
        assert_eq!(git(root, &["show", ":note"]).unwrap(), b"staged");
        assert_eq!(fs::read(root.join("note")).unwrap(), b"edited");
    });
}

#[test]
fn reset_preserves_index_only_content_hidden_from_status() {
    for flag in ["--skip-worktree", "--assume-unchanged"] {
        history(|repo, first, head| {
            let root = &repo.root;
            let path = root.join("other");
            fs::write(&path, "only in the index").unwrap();
            git(root, &["add", "other"]).unwrap();
            git(root, &["update-index", flag, "other"]).unwrap();
            if flag == "--skip-worktree" {
                fs::remove_file(&path).unwrap();
            } else {
                fs::write(&path, "working copy").unwrap();
            }
            for mode in [ResetMode::Mixed, ResetMode::Keep] {
                assert!(
                    repo.reset_branch(head, first, mode).is_err(),
                    "{flag} {mode:?}"
                );
                assert_eq!(&repo.current_branch_head().unwrap(), head);
            }
            repo.reset_branch(head, first, ResetMode::Soft).unwrap();
            assert_eq!(
                git(root, &["show", ":other"]).unwrap(),
                b"only in the index"
            );
        });
    }
}

#[test]
fn a_replacement_after_a_staged_deletion_survives_reset() {
    history(|repo, first, head| {
        let root = &repo.root;
        let name = if root.join("NOTE").exists() {
            "NOTE"
        } else {
            "note"
        };
        git(root, &["rm", "note"]).unwrap();
        let replacement = root.join(name);
        fs::write(&replacement, "replacement").unwrap();
        assert!(repo.reset_branch(head, first, ResetMode::Keep).is_err());
        assert_eq!(&repo.current_branch_head().unwrap(), head);
        repo.reset_branch(head, first, ResetMode::Mixed).unwrap();
        assert_eq!(fs::read(&replacement).unwrap(), b"replacement");
        assert_eq!(git(root, &["show", ":note"]).unwrap(), b"one");
    });
}

#[test]
fn an_edit_overlapping_a_changed_path_blocks_checkout_and_keep() {
    history(|repo, first, head| {
        let note = repo.root.join("note");
        fs::write(&note, "local edit").unwrap();
        assert!(repo.checkout_commit(first).is_err());
        assert!(repo.create_branch_at("copy", first).is_err());
        assert!(repo.reset_branch(head, first, ResetMode::Keep).is_err());
        assert!(!repo.branch_exists("copy"));
        assert_eq!(&repo.current_branch_head().unwrap(), head);
        assert_eq!(fs::read(&note).unwrap(), b"local edit");
        repo.reset_branch(head, first, ResetMode::Mixed).unwrap();
        assert_eq!(fs::read(&note).unwrap(), b"local edit");
        assert_eq!(git(&repo.root, &["show", ":note"]).unwrap(), b"one");
    });
}

#[test]
fn even_an_ignored_file_in_the_way_is_preserved() {
    history(|repo, first, head| {
        let cache = repo.root.join("cache");
        fs::write(&cache, "private").unwrap();
        assert!(repo.checkout_commit(first).is_err());
        assert!(repo.create_branch_at("copy", first).is_err());
        assert!(repo.reset_branch(head, first, ResetMode::Keep).is_err());
        assert_eq!(fs::read(&cache).unwrap(), b"private");
        assert!(!repo.branch_exists("copy"));
        assert_eq!(&repo.current_branch_head().unwrap(), head);
    });
}

#[test]
fn branch_switches_also_preserve_ignored_files() {
    history(|repo, first, head| {
        let run = |args: &[&str]| git(&repo.root, args).unwrap();
        let cache = repo.root.join("cache");
        fs::write(&cache, "private").unwrap();
        run(&["branch", "old", first]);
        run(&["remote", "add", "origin", "."]);
        run(&["update-ref", "refs/remotes/origin/past", first]);
        let remote = repo.remote_branch_rows().pop().unwrap();
        assert!(repo.checkout_local("old").is_err());
        assert!(repo.checkout("old").is_err());
        assert!(repo.checkout_report("past").is_err());
        assert!(repo.checkout_remote(&remote).is_err());
        assert!(repo.create_branch_from("copy", "old").is_err());
        assert!(!repo.branch_exists("copy"));
        assert!(!repo.branch_exists("past"));
        assert_eq!(fs::read(&cache).unwrap(), b"private");
        assert_eq!(&repo.current_branch_head().unwrap(), head);
    });
}

#[test]
fn neither_an_operation_nor_an_unmerged_index_can_be_reset() {
    history(|repo, first, head| {
        let root = &repo.root;
        git(root, &["bisect", "start"]).unwrap();
        assert!(repo.reset_branch(head, first, ResetMode::Soft).is_err());
        git(root, &["bisect", "reset"]).unwrap();
        repo.create_branch_at("other", first).unwrap();
        fs::write(root.join("note"), "conflict").unwrap();
        git(root, &["commit", "-am", "conflict"]).unwrap();
        repo.checkout_local("trunk").unwrap();
        assert!(git(root, &["merge", "other"]).is_err());
        assert!(repo.operation().is_some());
        assert!(repo.reset_branch(head, first, ResetMode::Mixed).is_err());
        git(root, &["merge", "--quit"]).unwrap();
        assert!(repo.operation().is_none());
        assert!(repo.reset_branch(head, first, ResetMode::Mixed).is_err());
        assert!(!repo.unmerged().unwrap().is_empty());
        assert_eq!(&repo.current_branch_head().unwrap(), head);
    });
}

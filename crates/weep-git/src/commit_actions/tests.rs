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
fn staged_modes_are_not_silently_removed_when_the_disk_cannot_represent_them() {
    history(|repo, first, head| {
        let run = |args: &[&str]| git(&repo.root, args).unwrap();
        run(&["config", "core.filemode", "false"]);
        run(&["update-index", "--chmod=+x", "other"]);
        let tree = run(&["write-tree"]);
        for mode in [ResetMode::Mixed, ResetMode::Keep] {
            assert!(repo.reset_branch(head, first, mode).is_err());
            assert_eq!(repo.current_branch_head().unwrap(), *head);
            assert_eq!(run(&["write-tree"]), tree);
        }
    });
}

#[test]
fn hard_saves_both_versions_on_the_original_base_in_a_regular_git_stash() {
    history(|repo, first, head| {
        let root = &repo.root;
        let run = |args: &[&str]| git(root, args).unwrap();
        fs::write(root.join("note"), "staged").unwrap();
        run(&["add", "note"]);
        fs::write(root.join("note"), "on disk").unwrap();
        fs::write(root.join("extra"), "untracked").unwrap();
        let tree = run(&["write-tree"]);
        let message = repo.reset_branch(head, first, ResetMode::Hard).unwrap();
        assert_eq!(repo.head_id().as_deref(), Some(first));
        assert_eq!(run(&["show", ":note"]), b"one");
        assert_eq!(fs::read(root.join("note")).unwrap(), b"one");
        assert_eq!(fs::read(root.join("extra")).unwrap(), b"untracked");
        let stash = String::from_utf8(run(&["rev-parse", "refs/stash"])).unwrap();
        assert!(message.contains(&stash[..7]));
        assert_eq!(run(&["rev-parse", "stash^2^{tree}"]), tree);
        assert_eq!(run(&["show", "stash:note"]), b"on disk");
        run(&["switch", "-c", "review", "stash^1"]);
        assert_eq!(repo.head_id().as_ref(), Some(&head.id));
        run(&["stash", "apply", "--index", stash.trim()]);
        assert_eq!(run(&["write-tree"]), tree);
        assert_eq!(fs::read(root.join("note")).unwrap(), b"on disk");
    });
}

#[test]
fn clean_hard_keeps_the_existing_stash_and_its_reflog() {
    history(|repo, first, head| {
        let run = |args: &[&str]| git(&repo.root, args).unwrap();
        fs::write(repo.root.join("note"), "private").unwrap();
        run(&["stash", "push", "-m", "original"]);
        let original = run(&["stash", "list", "--format=%H"]);
        repo.reset_branch(head, first, ResetMode::Hard).unwrap();
        assert_eq!(run(&["stash", "list", "--format=%H"]), original);
        assert_eq!(fs::read(repo.root.join("note")).unwrap(), b"one");
    });
}

#[test]
fn hard_does_not_remove_a_directory_replacing_a_tracked_file() {
    history(|repo, first, head| {
        let note = repo.root.join("note");
        fs::remove_file(&note).unwrap();
        fs::create_dir(&note).unwrap();
        for path in ["local", "cache"] {
            fs::write(note.join(path), "important").unwrap();
        }
        assert!(repo.reset_branch(head, first, ResetMode::Hard).is_err());
        assert_eq!(&repo.current_branch_head().unwrap(), head);
        for path in ["local", "cache"] {
            assert_eq!(fs::read(note.join(path)).unwrap(), b"important");
        }
        assert!(git(&repo.root, &["stash", "list"]).unwrap().is_empty());
    });
}

#[test]
fn hard_checks_ignored_obstructions_even_after_saving_the_stash() {
    history(|repo, first, head| {
        let root = &repo.root;
        fs::write(root.join("note"), "save this").unwrap();
        let hook = root.join(".git/hooks/reference-transaction");
        fs::create_dir_all(hook.parent().unwrap()).unwrap();
        fs::write(
            &hook,
            r#"#!/bin/sh
if test "$1" = committed
then
    while read before after name
    do
        if test "$name" = refs/stash
        then
            printf built >cache
        fi
    done
fi
"#,
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(hook, fs::Permissions::from_mode(0o700)).unwrap();
        }
        git(root, &["config", "core.hooksPath", ".git/hooks"]).unwrap();
        let err = repo.reset_branch(head, first, ResetMode::Hard).unwrap_err();
        let id = git(root, &["rev-parse", "refs/stash"]).unwrap();
        assert!(format!("{err:#}").contains(&std::str::from_utf8(&id).unwrap()[..12]));
        assert_eq!(fs::read(root.join("cache")).unwrap(), b"built");
        assert_eq!(fs::read(root.join("note")).unwrap(), b"save this");
        assert_eq!(&repo.current_branch_head().unwrap(), head);
    });
}

#[test]
fn hard_stops_for_unchecked_files_an_ignored_obstruction_and_a_stale_dialog() {
    history(|repo, first, head| {
        let root = &repo.root;
        let run = |args: &[&str]| git(root, args).unwrap();
        fs::write(root.join("note"), "pending").unwrap();
        let mut stale = head.clone();
        stale.id = first.into();
        assert!(repo.reset_branch(&stale, first, ResetMode::Hard).is_err());
        for (on, off) in [
            ("--assume-unchanged", "--no-assume-unchanged"),
            ("--skip-worktree", "--no-skip-worktree"),
        ] {
            run(&["update-index", on, "other"]);
            assert!(repo.reset_branch(head, first, ResetMode::Hard).is_err());
            run(&["update-index", off, "other"]);
        }
        fs::write(root.join("cache"), "ignored").unwrap();
        assert!(repo.reset_branch(head, first, ResetMode::Hard).is_err());
        assert_eq!(fs::read(root.join("cache")).unwrap(), b"ignored");
        assert_eq!(fs::read(root.join("note")).unwrap(), b"pending");
        assert!(run(&["stash", "list"]).is_empty());
        assert_eq!(&repo.current_branch_head().unwrap(), head);
    });
}

#[test]
fn an_existing_branch_lock_stops_reset_before_touching_the_worktree() {
    history(|repo, first, head| {
        let root = &repo.root;
        fs::write(root.join(".git/refs/heads/trunk.lock"), "").unwrap();
        let tree = git(root, &["write-tree"]).unwrap();
        for mode in [ResetMode::Mixed, ResetMode::Keep, ResetMode::Hard] {
            assert!(repo.reset_branch(head, first, mode).is_err());
            assert_eq!(git(root, &["write-tree"]).unwrap(), tree);
            assert_eq!(fs::read(root.join("note")).unwrap(), b"two");
            assert_eq!(&repo.current_branch_head().unwrap(), head);
        }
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

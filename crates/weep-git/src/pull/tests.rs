use crate::{branches::with_branches, git};

#[test]
fn pull_rechecks_the_branch_tip_and_upstream_after_fetch() {
    with_branches(|repo| {
        let run = |args: &[&str]| git(&repo.root, args).unwrap();
        run(&["push", "-u", "origin", "trunk"]);
        run(&["branch", "topic"]);
        let base = run(&["rev-parse", "trunk"]);
        run(&["switch", "-c", "incoming"]);
        run(&["commit", "--allow-empty", "-m", "remote"]);
        run(&["push", "origin", "incoming:trunk"]);
        run(&["switch", "trunk"]);
        let before = repo.prepare_push_on("trunk").unwrap();
        let pending = || repo.fetch_for_pull("trunk").unwrap();
        let plain = pending();
        let sync = pending();
        run(&["switch", "topic"]);
        assert!(plain
            .apply()
            .unwrap_err()
            .to_string()
            .contains("branch changed"));
        assert!(sync.apply_for_push(before).is_err());
        assert_eq!(run(&["rev-parse", "topic"]), base);
        assert_eq!(run(&["rev-parse", "trunk"]), base);
        run(&["switch", "trunk"]);
        let stale = pending();
        run(&["config", "branch.trunk.merge", "refs/heads/another"]);
        assert!(stale.apply().is_err());
        assert_eq!(run(&["rev-parse", "trunk"]), base);
        run(&["config", "branch.trunk.merge", "refs/heads/trunk"]);
        let stale = pending();
        run(&["commit", "--allow-empty", "-m", "local"]);
        let new_tip = run(&["rev-parse", "trunk"]);
        assert!(stale.apply().is_err());
        assert_eq!(run(&["rev-parse", "trunk"]), new_tip);
    });
}

#[test]
fn a_first_pull_can_populate_an_unborn_tracking_branch() {
    with_branches(|repo| {
        let run = |args: &[&str]| git(&repo.root, args).unwrap();
        run(&["push", "origin", "trunk"]);
        run(&["switch", "--orphan", "new"]);
        run(&["config", "branch.new.remote", "origin"]);
        run(&["config", "branch.new.merge", "refs/heads/trunk"]);
        repo.pull_on("new").unwrap();
        assert_eq!(run(&["rev-parse", "HEAD"]), run(&["rev-parse", "trunk"]));
        assert_eq!(std::fs::read(repo.root.join("note")).unwrap(), b"original");
    });
}

#[test]
fn a_squashed_pull_does_not_offer_to_push_the_unmodified_tip() {
    with_branches(|repo| {
        let run = |args: &[&str]| git(&repo.root, args).unwrap();
        run(&["push", "-u", "origin", "trunk"]);
        run(&["switch", "-c", "incoming"]);
        std::fs::write(repo.root.join("note"), "changed").unwrap();
        run(&["commit", "-am", "change the note"]);
        run(&["push", "origin", "incoming:trunk"]);
        run(&["switch", "trunk"]);
        run(&["config", "pull.squash", "true"]);
        let before = repo.current_branch_head().unwrap();
        let err = repo.pull_for_push().unwrap_err().to_string();
        assert!(err.contains("Nothing pushed"), "{err}");
        assert_eq!(repo.current_branch_head().unwrap(), before);
        assert_eq!(run(&["show", ":note"]), b"changed");
    });
}

#[test]
fn a_directory_merge_cannot_redirect_an_addition_onto_an_ignored_file() {
    with_branches(|repo| {
        let run = |args: &[&str]| git(&repo.root, args).unwrap();
        let root = &repo.root;
        std::fs::create_dir(root.join("old")).unwrap();
        std::fs::write(root.join("old/a"), "original").unwrap();
        std::fs::write(root.join(".gitignore"), "private\n").unwrap();
        run(&["add", "old/a", ".gitignore"]);
        run(&["commit", "-m", "add old directory"]);
        run(&["push", "-u", "origin", "trunk"]);
        run(&["switch", "-c", "incoming"]);
        std::fs::write(root.join("old/private"), "remote").unwrap();
        run(&["add", "-f", "old/private"]);
        run(&["commit", "-m", "incoming"]);
        run(&["push", "origin", "incoming:trunk"]);
        run(&["switch", "trunk"]);
        run(&["config", "pull.rebase", "false"]);
        run(&["mv", "old", "new"]);
        run(&["commit", "-m", "move locally"]);
        let file = root.join("new/private");
        std::fs::write(&file, "local-only").unwrap();
        let head = repo.current_branch_head().unwrap();
        for mode in ["conflict", "true"] {
            run(&["config", "merge.directoryRenames", mode]);
            let err = repo.pull().unwrap_err().to_string();
            assert!(err.contains("private"), "{err}");
            assert_eq!(repo.current_branch_head().unwrap(), head);
            assert_eq!(std::fs::read(&file).unwrap(), b"local-only");
            assert!(repo.unmerged().unwrap().is_empty());
            assert!(repo.operation().is_none());
        }
    });
}

#[test]
fn a_replayed_intermediate_commit_cannot_remove_an_ignored_file() {
    with_branches(|repo| {
        let run = |args: &[&str]| git(&repo.root, args).unwrap();
        let file = repo.root.join("private");
        std::fs::write(repo.root.join(".gitignore"), "/private\n").unwrap();
        run(&["add", ".gitignore"]);
        run(&["commit", "-m", "ignore private"]);
        run(&["push", "-u", "origin", "trunk"]);
        run(&["switch", "-c", "incoming"]);
        std::fs::write(repo.root.join("note"), "changed").unwrap();
        run(&["commit", "-am", "change the note"]);
        run(&["push", "origin", "incoming:trunk"]);
        run(&["switch", "trunk"]);
        run(&["config", "branch.trunk.rebase", "true"]);
        std::fs::write(&file, "old").unwrap();
        run(&["add", "-f", "private"]);
        run(&["commit", "-m", "temporary"]);
        run(&["rm", "--cached", "private"]);
        run(&["commit", "-m", "stop tracking"]);
        std::fs::write(&file, "only on disk").unwrap();
        let head = repo.current_branch_head().unwrap();
        assert!(repo
            .pull_for_push()
            .unwrap_err()
            .to_string()
            .contains("private"));
        assert_eq!(repo.current_branch_head().unwrap(), head);
        assert_eq!(std::fs::read(&file).unwrap(), b"only on disk");
    });
}

#[test]
fn a_local_upstream_is_a_ref_even_with_url_rewriting() {
    with_branches(|repo| {
        let run = |args: &[&str]| git(&repo.root, args).unwrap();
        run(&["switch", "-c", "local"]);
        run(&["commit", "--allow-empty", "-m", "next"]);
        run(&["switch", "trunk"]);
        run(&["branch", "--set-upstream-to=local"]);
        run(&["config", "url./not-a-remote/.insteadOf", "."]);
        repo.pull().unwrap();
        assert_eq!(run(&["rev-parse", "trunk"]), run(&["rev-parse", "local"]));
    });
}

#[test]
fn pull_uses_its_own_fetch_and_respects_the_branch_rebase_setting() {
    with_branches(|repo| {
        let run = |args: &[&str]| git(&repo.root, args).unwrap();
        run(&["push", "-u", "origin", "trunk"]);
        run(&["branch", "base"]);
        run(&["switch", "-c", "incoming"]);
        std::fs::write(repo.root.join("incoming"), "new").unwrap();
        run(&["add", "incoming"]);
        run(&["commit", "-m", "remote"]);
        run(&["push", "origin", "incoming:trunk"]);
        run(&["switch", "trunk"]);
        std::fs::write(repo.root.join("note"), "local").unwrap();
        run(&["commit", "-am", "mine"]);
        run(&["config", "pull.rebase", "false"]);
        run(&["config", "branch.trunk.rebase", "true"]);
        let pending = repo.fetch_for_pull("trunk").unwrap();
        run(&["fetch", ".", "refs/heads/base"]);
        assert_eq!(
            run(&["rev-parse", "FETCH_HEAD"]),
            run(&["rev-parse", "base"])
        );
        pending.apply().unwrap();
        assert_eq!(
            run(&["rev-parse", "HEAD^"]),
            run(&["rev-parse", "incoming"])
        );
        assert_eq!(run(&["log", "-1", "--format=%s"]), b"mine\n");
        assert_eq!(std::fs::read(repo.root.join("note")).unwrap(), b"local");
        assert_eq!(std::fs::read(repo.root.join("incoming")).unwrap(), b"new");
    });
}

#[test]
fn pull_and_sync_leave_ignored_data_and_the_push_remote_alone() {
    with_branches(|repo| {
        let run = |args: &[&str]| git(&repo.root, args).unwrap();
        let file = repo.root.join("private");
        std::fs::write(repo.root.join(".gitignore"), "/private\n").unwrap();
        run(&["add", ".gitignore"]);
        run(&["commit", "-m", "ignore local notes"]);
        run(&["push", "-u", "origin", "trunk"]);
        run(&["init", "-q", "--bare", "fork.git"]);
        run(&["remote", "add", "fork", "./fork.git"]);
        run(&["config", "remote.pushDefault", "fork"]);
        run(&["switch", "-c", "incoming"]);
        std::fs::write(&file, "remote").unwrap();
        run(&["add", "-f", "private"]);
        run(&["commit", "-m", "publish notes"]);
        run(&["push", "origin", "incoming:trunk"]);
        run(&["switch", "trunk"]);
        std::fs::write(&file, "local-only").unwrap();
        let head = repo.current_branch_head().unwrap();
        let index = run(&["write-tree"]);
        for attempt in [repo.pull_on("trunk"), repo.pull_and_push()] {
            let err = attempt.unwrap_err();
            assert!(err.to_string().contains("private"), "{err}");
            assert_eq!(repo.current_branch_head().unwrap(), head);
            assert_eq!(run(&["write-tree"]), index);
            assert_eq!(std::fs::read(&file).unwrap(), b"local-only");
            assert!(run(&["--git-dir=fork.git", "for-each-ref"]).is_empty());
        }
    });
}

#[test]
fn sync_prepares_the_post_pull_tip_without_publishing_it() {
    with_branches(|repo| {
        let run = |args: &[&str]| git(&repo.root, args).unwrap();
        run(&["push", "-u", "origin", "trunk"]);
        run(&["init", "-q", "--bare", "fork.git"]);
        run(&["remote", "add", "fork", "./fork.git"]);
        run(&["push", "fork", "trunk"]);
        run(&["config", "remote.pushDefault", "fork"]);
        let old = run(&["rev-parse", "HEAD"]);
        run(&["switch", "-c", "incoming"]);
        run(&["commit", "--allow-empty", "-m", "incoming"]);
        let incoming = repo.head_id().unwrap();
        run(&["push", "origin", "incoming:trunk"]);
        run(&["switch", "trunk"]);
        let (_, plan) = repo.pull_for_push().unwrap();
        assert_eq!(plan.id, incoming);
        assert_eq!(plan.remote, "fork");
        assert_eq!(plan.commits, Some(1));
        let remote = || run(&["--git-dir=fork.git", "rev-parse", "refs/heads/trunk"]);
        assert_eq!(remote(), old);
        repo.push_prepared(&plan).unwrap();
        assert_eq!(remote(), run(&["rev-parse", "HEAD"]));
    });
}

#[test]
fn a_conflicted_pull_cannot_publish_to_the_push_remote() {
    with_branches(|repo| {
        let run = |args: &[&str]| git(&repo.root, args).unwrap();
        run(&["init", "-q", "--bare", "fork.git"]);
        run(&["remote", "add", "fork", "./fork.git"]);
        run(&["config", "remote.pushDefault", "fork"]);
        run(&["config", "pull.rebase", "false"]);
        run(&["config", "pull.ff", "true"]);
        run(&["push", "-u", "origin", "trunk"]);
        run(&["switch", "-c", "incoming"]);
        std::fs::write(repo.root.join("note"), "incoming").unwrap();
        run(&["commit", "-am", "incoming"]);
        run(&["push", "origin", "incoming:trunk"]);
        run(&["switch", "trunk"]);
        std::fs::write(repo.root.join("note"), "outgoing").unwrap();
        run(&["commit", "-am", "outgoing"]);
        assert!(repo.pull_and_push().is_err());
        assert_eq!(repo.unmerged().unwrap().len(), 1);
        assert!(run(&["--git-dir=fork.git", "for-each-ref"]).is_empty());
    });
}

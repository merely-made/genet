use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const TESTS_ROOT_VAR: &str = "GENET_WPT_TESTS_ROOT";

const CLONE_URL: &str = "https://github.com/merely-made/paredros.git";
const HARNESS: &str = "resources/testharness.js";

pub fn tests_root() -> Result<PathBuf, String> {
    let named = std::env::var_os(TESTS_ROOT_VAR)
        .filter(|value| !value.is_empty())
        .map(std::path::absolute)
        .transpose()
        .map_err(|error| format!("cannot use {TESTS_ROOT_VAR}: {error}"))?;
    let checkout = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("this crate sits two folders below the checkout");
    locate(named, checkout)
}

pub fn suite_root() -> Result<PathBuf, String> {
    let mut root = tests_root()?;
    root.pop();
    Ok(root)
}

pub fn commit(folder: &Path) -> Result<String, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(folder)
        .args(["rev-parse", "HEAD"])
        // Git sets these in a hook, where they name the hook's repository.
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .output()
        .map_err(|error| format!("cannot run git: {error}"))?;
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim().to_string();
    if output.status.success() {
        Ok(text(&output.stdout))
    } else {
        Err(text(&output.stderr))
    }
}

fn locate(named: Option<PathBuf>, checkout: &Path) -> Result<PathBuf, String> {
    if let Some(root) = named {
        return if root.join(HARNESS).is_file() {
            Ok(root)
        } else {
            Err(format!(
                "{TESTS_ROOT_VAR} names {}, which has no {HARNESS}",
                root.display()
            ))
        };
    }
    let paredros = main_checkout(checkout).with_file_name("paredros");
    let root = paredros.join("wpt").join("tests");
    if root.join(HARNESS).is_file() {
        return Ok(root);
    }
    let folder = paredros.display();
    let fix = if paredros.join(".git").exists() {
        format!("git -C \"{folder}\" sparse-checkout add wpt")
    } else {
        format!("git clone {CLONE_URL} \"{folder}\"")
    };
    Err(format!(
        "the web tests are missing: there is no {HARNESS} in {}\n\
         get them with: {fix}\n\
         or set {TESTS_ROOT_VAR} to the wpt/tests folder of another copy",
        root.display()
    ))
}

fn main_checkout(checkout: &Path) -> PathBuf {
    let of_worktree = || {
        let pointer = fs::read_to_string(checkout.join(".git")).ok()?;
        let git_dir = checkout.join(pointer.trim().strip_prefix("gitdir: ")?);
        let worktrees = git_dir.parent()?;
        (worktrees.file_name()? == "worktrees").then(|| {
            worktrees
                .ancestors()
                .nth(2)
                .map(|main| main.components().collect())
        })?
    };
    of_worktree().unwrap_or_else(|| checkout.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folders(PathBuf);

    impl Folders {
        fn new(name: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("genet-web-tests-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(root.join("repos/genet/.git/worktrees/lane")).unwrap();
            fs::create_dir_all(root.join("worktrees/lane")).unwrap();
            let git_dir = root.join("repos/genet/.git/worktrees/lane");
            fs::write(
                root.join("worktrees/lane/.git"),
                format!("gitdir: {}\n", git_dir.display()),
            )
            .unwrap();
            Self(root)
        }

        fn path(&self, relative: &str) -> PathBuf {
            self.0.join(relative).components().collect()
        }

        fn add_tests(&self, relative: &str) -> PathBuf {
            let root = self.path(relative);
            fs::create_dir_all(root.join("resources")).unwrap();
            fs::write(root.join(HARNESS), "").unwrap();
            root
        }
    }

    impl Drop for Folders {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_main_checkout_and_a_worktree_share_one_copy() {
        let folders = Folders::new("shared");
        let tests = folders.add_tests("repos/paredros/wpt/tests");
        for checkout in ["repos/genet", "worktrees/lane"] {
            assert_eq!(locate(None, &folders.path(checkout)), Ok(tests.clone()));
        }
    }

    #[test]
    fn a_missing_copy_is_an_error_with_the_command_that_fixes_it() {
        let folders = Folders::new("missing");
        let paredros = folders.path("repos/paredros");
        let error = locate(None, &folders.path("worktrees/lane")).unwrap_err();
        assert!(
            error.contains(&format!("git clone {CLONE_URL} \"{}\"", paredros.display())),
            "{error}"
        );

        fs::create_dir_all(paredros.join(".git")).unwrap();
        let error = locate(None, &folders.path("worktrees/lane")).unwrap_err();
        assert!(error.contains("sparse-checkout add wpt"), "{error}");
    }

    #[test]
    fn a_named_folder_wins_and_must_hold_the_tests() {
        let folders = Folders::new("named");
        folders.add_tests("repos/paredros/wpt/tests");
        let named = folders.add_tests("elsewhere");
        let checkout = folders.path("repos/genet");
        assert_eq!(locate(Some(named.clone()), &checkout), Ok(named));

        let empty = folders.path("worktrees");
        let error = locate(Some(empty), &checkout).unwrap_err();
        assert!(error.contains(TESTS_ROOT_VAR), "{error}");
    }

    #[test]
    fn a_folder_outside_git_has_no_commit() {
        let folders = Folders::new("commit");
        assert!(commit(&folders.path("worktrees")).is_err());
        let here = commit(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
        assert_eq!(here.len(), 40, "{here}");
    }
}

// The git of the machine, run as a program.
use super::{Commit, Git};
use crate::js::{Res, exists, join, random_hex, resolve, sort16, tmpdir, unique};
use std::io::Write;
use std::process::{Command, Stdio};

// Runs git in the repo, and gives what it printed as it is.
fn ran(root: &str, args: &[&str], env: &[(&str, &str)], input: Option<&str>) -> Res<Vec<u8>> {
    let failed = |why: String| format!("Command failed: git {}\n{}", args.join(" "), why.trim_end());
    let input = input.filter(|input| !input.is_empty());
    let mut command = Command::new("git");
    command.args(args).current_dir(root).stdout(Stdio::piped()).stderr(Stdio::piped());
    // No input to send, no pipe to close: git reads an input that has already ended.
    command.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() });
    for (name, value) in env {
        command.env(name, value);
    }
    let mut child = command.spawn().map_err(|error| failed(error.to_string()))?;
    let writer = child.stdin.take().zip(input.map(str::to_string)).map(|(mut stdin, text)| {
        std::thread::spawn(move || {
            let _ = stdin.write_all(text.as_bytes());
        })
    });
    let output = child.wait_with_output().map_err(|error| failed(error.to_string()))?;
    if let Some(writer) = writer {
        let _ = writer.join();
    }
    if !output.status.success() {
        return Err(failed(String::from_utf8_lossy(&output.stderr).into_owned()));
    }
    Ok(output.stdout)
}

/**
 * Runs git in the repo, and gives what it printed, without the line break that ends it, however long. Nothing else is
 * trimmed: the name of a file may start with a space.
 */
fn git(root: &str, args: &[&str], env: &[(&str, &str)], input: Option<&str>) -> Res<String> {
    let printed = String::from_utf8_lossy(&ran(root, args, env, input)?).into_owned();
    Ok(printed.strip_suffix('\n').map(str::to_string).unwrap_or(printed))
}

// One NUL after each path, which git otherwise quotes and escapes when it holds an accent.
fn paths(printed: &str) -> Vec<String> {
    printed.split('\0').filter(|path| !path.is_empty()).map(str::to_string).collect()
}

// A commit that no branch points to, with a fixed identity so it works where git has none configured.
fn commit_of(root: &str, tree: &str, message: &str) -> Res<String> {
    let identity = [
        ("GIT_AUTHOR_NAME", "gates"),
        ("GIT_AUTHOR_EMAIL", "turn@gates.invalid"),
        ("GIT_COMMITTER_NAME", "gates"),
        ("GIT_COMMITTER_EMAIL", "turn@gates.invalid"),
    ];
    git(root, &["commit-tree", tree, "-m", message], &identity, None)
}

fn temp_folder(prefix: &str) -> Res<String> {
    for _ in 0..16 {
        let folder = join(&[&tmpdir(), &format!("{prefix}{}", &random_hex(3))]);
        match std::fs::create_dir(&folder) {
            Ok(()) => return Ok(folder),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("{error}, mkdtemp {folder}")),
        }
    }
    Err(format!("no temporary folder could be made in {}", tmpdir()))
}

// The copy keeps the date of the file it copies.
fn copy_with_date(from: &str, to: &str) -> Res<()> {
    let told = |error: std::io::Error| format!("{error}, copy {from}");
    std::fs::copy(from, to).map_err(told)?;
    let meta = std::fs::metadata(from).map_err(told)?;
    let mut times = std::fs::FileTimes::new();
    if let Ok(at) = meta.modified() {
        times = times.set_modified(at);
    }
    if let Ok(at) = meta.accessed() {
        times = times.set_accessed(at);
    }
    std::fs::File::options().write(true).open(to).and_then(|file| file.set_times(times)).map_err(told)
}

/** The tree of the working tree, from the files given. */
pub fn working_tree_of(root: &str, files: &[String]) -> Res<String> {
    let dir = temp_folder("gates-index-")?;
    let index = join(&[&dir, "index"]);
    let env = [("GIT_INDEX_FILE", index.as_str())];
    let tree = (|| {
        // Seeded from the real index, git hashes only the files changed since it was written. The copy keeps the date
        // of the real index, since git trusts a file's size and date only when the index is older than the file.
        let real_index = resolve(&[root, &git(root, &["rev-parse", "--git-path", "index"], &[], None)?]);
        if exists(&real_index) {
            copy_with_date(&real_index, &index)?;
        }
        let listed: String = files.iter().map(|file| format!("{file}\0")).collect();
        git(root, &["update-index", "--add", "--remove", "-z", "--stdin"], &env, Some(&listed))?;
        git(root, &["write-tree"], &env, None)
    })();
    let _ = std::fs::remove_dir_all(&dir);
    tree
}

/**
 * The files a commit has that the working tree no longer does. A file moved is one removed: git pairs none here. Git
 * reads the working tree through its index, so it also names a file of the commit that was never added: only the
 * ones gone from the disk are kept.
 */
pub fn removed_since(root: &str, commit: &str) -> Res<Vec<String>> {
    let named = git(root, &["diff", "-z", "--name-only", "--no-renames", "--diff-filter=D", commit], &[], None)?;
    Ok(paths(&named).into_iter().filter(|file| !exists(&resolve(&[root, file]))).collect())
}

// A file as a commit holds it, read alone: for the name the batch below cannot take.
fn file_at(root: &str, commit: &str, file: &str) -> Option<String> {
    let shown = Command::new("git")
        .args(["show", &format!("{commit}:{file}")])
        .current_dir(root)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    shown.status.success().then(|| String::from_utf8_lossy(&shown.stdout).into_owned())
}

/** The git of the machine. */
pub struct Cli;

impl Git for Cli {
    fn repo_root(&self, cwd: &str) -> Option<String> {
        git(cwd, &["rev-parse", "--show-toplevel"], &[], None).ok()
    }

    fn list_files(&self, root: &str) -> Res<Vec<String>> {
        Ok(paths(&git(root, &["ls-files", "-z", "--cached", "--others", "--exclude-standard"], &[], None)?))
    }

    fn working_tree(&self, root: &str) -> Res<String> {
        working_tree_of(root, &self.list_files(root)?)
    }

    fn snapshot(&self, root: &str) -> Res<(String, String)> {
        let tree = self.working_tree(root)?;
        Ok((commit_of(root, &tree, "gates turn")?, tree))
    }

    fn empty_commit(&self, root: &str) -> Res<String> {
        commit_of(root, &git(root, &["hash-object", "-t", "tree", "--stdin"], &[], None)?, "gates empty")
    }

    fn last_commit(&self, root: &str) -> Res<String> {
        match git(root, &["rev-parse", "--verify", "--quiet", "HEAD"], &[], None) {
            Ok(head) => Ok(head),
            Err(_) => self.empty_commit(root),
        }
    }

    fn commit_named(&self, root: &str, name: &str) -> Option<String> {
        let commit = format!("{name}^{{commit}}");
        git(root, &["rev-parse", "--verify", "--quiet", "--end-of-options", &commit], &[], None).ok()
    }

    fn has_commit(&self, root: &str, commit: &str) -> bool {
        git(root, &["cat-file", "-e", &format!("{commit}^{{commit}}")], &[], None).is_ok()
    }

    // Without renames: git otherwise tells a file moved, or deleted as another one like it is created, by its new
    // name alone.
    fn changed_since(&self, root: &str, start: &str, end: &str) -> Res<Vec<String>> {
        let mut changed = paths(&git(root, &["diff", "-z", "--name-only", "--no-renames", start, end], &[], None)?);
        sort16(&mut changed);
        Ok(changed)
    }

    fn branch_tips(&self, root: &str) -> (Option<String>, Vec<String>) {
        let read = || -> Res<(String, Vec<String>)> {
            let head = git(root, &["rev-parse", "--verify", "--quiet", "HEAD"], &[], None)?;
            let tips = git(root, &["for-each-ref", "--format=%(objectname)", "refs/heads"], &[], None)?;
            let tips = tips.split('\n').filter(|tip| !tip.is_empty()).map(str::to_string);
            let all = unique(std::iter::once(head.clone()).chain(tips));
            Ok((head, all))
        };
        match read() {
            Ok((head, tips)) => (Some(head), tips),
            Err(_) => (None, Vec::new()),
        }
    }

    fn shared_dir(&self, root: &str) -> String {
        git(root, &["rev-parse", "--path-format=absolute", "--git-common-dir"], &[], None)
            .unwrap_or_else(|_| root.into())
    }

    fn is_in(&self, root: &str, commit: &str, other: &str) -> bool {
        git(root, &["merge-base", "--is-ancestor", commit, other], &[], None).is_ok()
    }

    fn commits_past(&self, root: &str, tips: &[String], known: &[String]) -> Res<Vec<Commit>> {
        let input: String = known.iter().map(|commit| format!("^{commit}\n")).collect();
        let mut args = vec!["rev-list", "--parents", "--format=%ct", "--stdin"];
        args.extend(tips.iter().map(String::as_str));
        // Two lines a commit: "commit", its hash and its parents, then its time.
        let printed = git(root, &args, &[], Some(&input))?;
        let lines: Vec<&str> = printed.split('\n').filter(|line| !line.is_empty()).collect();
        Ok(lines
            .chunks(2)
            .map(|pair| {
                let mut words = pair[0].split(' ').skip(1).map(str::to_string);
                let hash = words.next().unwrap_or_default();
                let at = pair.get(1).and_then(|at| at.trim().parse::<f64>().ok()).unwrap_or(f64::NAN);
                Commit { hash, parents: words.collect(), at }
            })
            .collect())
    }

    fn files_as(&self, root: &str, commit: &str, files: &[String]) -> Res<Vec<Option<String>>> {
        let batched: Vec<&String> = files.iter().filter(|file| !file.contains('\n')).collect();
        let mut read = std::collections::HashMap::new();
        if !batched.is_empty() {
            let names: String = batched.iter().map(|file| format!("{commit}:{file}\n")).collect();
            let printed = ran(root, &["cat-file", "--batch"], &[], Some(&names))?;
            let mut at = 0;
            for file in batched {
                let end = printed[at.min(printed.len())..]
                    .iter()
                    .position(|byte| *byte == b'\n')
                    .map_or(printed.len(), |found| at + found);
                let line = String::from_utf8_lossy(&printed[at.min(end)..end]).into_owned();
                at = end + 1;
                // `<hash> <type> <size>`: any other line says the file is missing.
                let words: Vec<&str> = line.split(' ').collect();
                let hash = words.first().is_some_and(|hash| {
                    !hash.is_empty() && hash.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
                });
                let kind = words.get(1).filter(|kind| {
                    !kind.is_empty() && kind.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
                });
                let size =
                    words.get(2).filter(|size| !size.is_empty() && size.bytes().all(|byte| byte.is_ascii_digit()));
                let (true, 3, Some(kind), Some(size)) =
                    (hash, words.len(), kind, size.and_then(|size| size.parse::<usize>().ok()))
                else {
                    continue;
                };
                if *kind == "blob" {
                    let until = (at + size).min(printed.len());
                    read.insert(file.clone(), String::from_utf8_lossy(&printed[at.min(until)..until]).into_owned());
                }
                at += size + 1;
            }
        }
        Ok(files
            .iter()
            .map(|file| if file.contains('\n') { file_at(root, commit, file) } else { read.get(file).cloned() })
            .collect())
    }
}

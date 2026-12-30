use crate::js::{Res, exists, join, random_hex, resolve, sort16, tmpdir, unique};
use std::io::Write;
use std::process::{Command, Stdio};

/**
 * Runs git in the repo, and gives what it printed, without the line break that ends it, however long. Nothing else is
 * trimmed: the name of a file may start with a space.
 */
fn git(root: &str, args: &[&str], env: &[(&str, &str)], input: Option<&str>) -> Res<String> {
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
    let printed = String::from_utf8_lossy(&output.stdout).into_owned();
    Ok(printed.strip_suffix('\n').map(str::to_string).unwrap_or(printed))
}

// One NUL after each path, which git otherwise quotes and escapes when it holds an accent.
fn paths(printed: &str) -> Vec<String> {
    printed.split('\0').filter(|path| !path.is_empty()).map(str::to_string).collect()
}

pub fn repo_root(cwd: &str) -> Option<String> {
    git(cwd, &["rev-parse", "--show-toplevel"], &[], None).ok()
}

/** Every file of the repo, tracked or not, the ignored ones left out. */
pub fn list_files(root: &str) -> Res<Vec<String>> {
    Ok(paths(&git(root, &["ls-files", "-z", "--cached", "--others", "--exclude-standard"], &[], None)?))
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

/**
 * The tree of the working tree, untracked files included and ignored files left out, from the files given or every
 * file of the repo. It changes neither the index nor the files. A file gone since it was listed is left out: another
 * hook may write in the tree as the agent stops, and `git add` dies on a file it listed and cannot stat.
 */
pub fn working_tree(root: &str) -> Res<String> {
    working_tree_of(root, &list_files(root)?)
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

/** Records the working tree as a commit that no branch points to, for the tools given the turn, with its tree. */
pub fn snapshot(root: &str) -> Res<(String, String)> {
    let tree = working_tree(root)?;
    Ok((commit_of(root, &tree, "gates turn")?, tree))
}

/**
 * A commit with no file: compared with it, every file of the repo is new. A commit rather than the bare empty tree,
 * since the tools given the turn, such as jscpd, resolve a commit and not a tree.
 */
pub fn empty_commit(root: &str) -> Res<String> {
    commit_of(root, &git(root, &["hash-object", "-t", "tree", "--stdin"], &[], None)?, "gates empty")
}

pub fn last_commit(root: &str) -> Res<String> {
    match git(root, &["rev-parse", "--verify", "--quiet", "HEAD"], &[], None) {
        Ok(head) => Ok(head),
        Err(_) => empty_commit(root),
    }
}

/** The commit a name stands for, such as a branch, a tag or a hash, or nothing when git knows no such commit. */
pub fn commit_named(root: &str, name: &str) -> Option<String> {
    let commit = format!("{name}^{{commit}}");
    git(root, &["rev-parse", "--verify", "--quiet", "--end-of-options", &commit], &[], None).ok()
}

// A rewrite of the history lets git prune the snapshots no branch points to.
pub fn has_commit(root: &str, commit: &str) -> bool {
    git(root, &["cat-file", "-e", &format!("{commit}^{{commit}}")], &[], None).is_ok()
}

/** The files that differ between two commits or trees, the deleted ones included. */
pub fn changed_since(root: &str, start: &str, end: &str) -> Res<Vec<String>> {
    let mut changed = paths(&git(root, &["diff", "-z", "--name-only", start, end], &[], None)?);
    sort16(&mut changed);
    Ok(changed)
}

/** A commit, with its parents, and when it was committed, in seconds. */
#[derive(Clone, Debug)]
pub struct Commit {
    pub hash: String,
    pub parents: Vec<String>,
    pub at: f64,
}

/** The commit HEAD is on, and the tips of the branches: nothing in a repo with no commit. */
pub fn branch_tips(root: &str) -> (Option<String>, Vec<String>) {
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

/** The folder of git that the worktrees of a repo share: what tells that two of them are of the same repo. */
pub fn shared_dir(root: &str) -> String {
    git(root, &["rev-parse", "--path-format=absolute", "--git-common-dir"], &[], None).unwrap_or_else(|_| root.into())
}

/** Whether a commit is another one, or one it holds. */
pub fn is_in(root: &str, commit: &str, other: &str) -> bool {
    git(root, &["merge-base", "--is-ancestor", commit, other], &[], None).is_ok()
}

/** The commits these tips hold that none of the known commits does. It fails when git no longer has one of them. */
pub fn commits_past(root: &str, tips: &[String], known: &[String]) -> Res<Vec<Commit>> {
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

/**
 * Files as a commit holds them, in the order given, each nothing when the commit does not have it or holds a folder
 * there. Read by one git, whatever their number: one git per file takes a minute on the files of a large repo. Git
 * answers each name with a line, `<hash> blob <size>` then that many bytes and a line break, or one line that says
 * the file is missing. It takes one name per line, so a name that holds a line break is read alone.
 */
pub fn files_as(root: &str, commit: &str, files: &[String]) -> Res<Vec<Option<String>>> {
    let batched: Vec<&String> = files.iter().filter(|file| !file.contains('\n')).collect();
    let mut read = std::collections::HashMap::new();
    if !batched.is_empty() {
        let failed = |why: String| format!("Command failed: git cat-file --batch\n{}", why.trim_end());
        let mut command = Command::new("git");
        command.args(["cat-file", "--batch"]).current_dir(root);
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|error| failed(error.to_string()))?;
        let names: String = batched.iter().map(|file| format!("{commit}:{file}\n")).collect();
        let writer = child.stdin.take().map(|mut stdin| {
            std::thread::spawn(move || {
                let _ = stdin.write_all(names.as_bytes());
            })
        });
        let output = child.wait_with_output().map_err(|error| failed(error.to_string()))?;
        if let Some(writer) = writer {
            let _ = writer.join();
        }
        if !output.status.success() {
            return Err(failed(String::from_utf8_lossy(&output.stderr).into_owned()));
        }
        let printed = output.stdout;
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
            let size = words.get(2).filter(|size| !size.is_empty() && size.bytes().all(|byte| byte.is_ascii_digit()));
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

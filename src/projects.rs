use crate::js::{cmp16, exists, join, sort16, unique};
use std::collections::HashMap;

/** A folder of the repo that holds the marker of a gate, with the changed files it is the nearest such folder of. */
#[derive(Clone, Debug)]
pub struct Project {
    /** Relative to the root of the repo, a dot for the root itself. */
    pub dir: String,
    /** Relative to the folder of the project. */
    pub files: Vec<String>,
    /** The folders of those files, for a gate given {dirs}. */
    pub dirs: Option<Vec<String>>,
}

const ROOT: &str = ".";

fn folder_of(file: &str) -> String {
    let folders: Vec<&str> = file.split('/').collect();
    folders[..folders.len() - 1].join("/")
}

/**
 * Groups the repo-relative files a gate looks at by project: the nearest folder above each, up to the root of the
 * repo and never past it, that holds the marker now. A file with no marker above it is of no project. A deleted file
 * is looked up from the folder it was in.
 */
pub fn projects_of(root: &str, marker: &str, files: &[String]) -> Vec<Project> {
    let mut holds: HashMap<String, bool> = HashMap::new();
    let mut holds_marker =
        |dir: &str| *holds.entry(dir.to_string()).or_insert_with(|| exists(&join(&[root, dir, marker])));
    let mut projects: Vec<(String, Vec<String>)> = Vec::new();
    for file in files {
        let folders: Vec<&str> = file.split('/').collect();
        let folders = &folders[..folders.len() - 1];
        // From the folder of the file up to the root, which no folder names.
        let mut above: Vec<String> =
            (0..folders.len()).map(|depth| folders[..folders.len() - depth].join("/")).collect();
        above.push(ROOT.to_string());
        let Some(dir) = above.into_iter().find(|dir| holds_marker(dir)) else { continue };
        let in_project = if dir == ROOT { file.clone() } else { file[dir.len() + 1..].to_string() };
        match projects.iter_mut().find(|(known, _)| *known == dir) {
            Some((_, kept)) => kept.push(in_project),
            None => projects.push((dir, vec![in_project])),
        }
    }
    projects.sort_by(|a, b| cmp16(&a.0, &b.0));
    projects.into_iter().map(|(dir, files)| Project { dir, files, dirs: None }).collect()
}

/**
 * The folders of the files, each once and sorted, as a tool that runs in `base` is to be given them: with ./ in
 * front, and a dot for `base` itself. A deleted file counts for its folder, but a folder that is gone is left out.
 */
pub fn dirs_of(base: &str, files: &[String]) -> Vec<String> {
    let mut dirs: Vec<String> = unique(files.iter().map(|file| folder_of(file)))
        .into_iter()
        .filter(|dir| exists(&join(&[base, dir])))
        .collect();
    sort16(&mut dirs);
    dirs.into_iter().map(|dir| if dir.is_empty() { ROOT.to_string() } else { format!("./{dir}") }).collect()
}

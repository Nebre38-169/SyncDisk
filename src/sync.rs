use std::{
    fs::OpenOptions,
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use indicatif::ProgressBar;

use crate::scan::FileMap;

const TOLERANCE: Duration = Duration::from_secs(60);

#[derive(Debug, PartialEq)]
enum Action {
    Create,
    Update,
    UpToDate,
    Skip { gap: Duration },
}

pub struct SyncOption {
    pub(crate) verbose: bool,
    pub(crate) dry_run: bool,
    pub(crate) yes: bool,
}

pub struct CopyTask {
    source_folder: PathBuf,
    dest_folder: PathBuf,
    copy_path: Vec<PathBuf>,
}

impl CopyTask {
    pub(crate) fn len(&self) -> usize {
        self.copy_path.len()
    }
}

fn file_decision(source_date: SystemTime, destination_date: Option<SystemTime>) -> Action {
    let Some(destination_date) = destination_date else {
        return Action::Create;
    };
    match source_date.duration_since(destination_date) {
        Ok(gap) if gap >= TOLERANCE => Action::Update,
        Ok(_) => Action::UpToDate,
        Err(e) if e.duration() > TOLERANCE => Action::Skip { gap: e.duration() },
        Err(_) => Action::UpToDate,
    }
}

fn action_plan(source_map: &FileMap, destination_map: &FileMap) -> Vec<(PathBuf, Action)> {
    let mut plan = Vec::new();
    for (path, date) in source_map {
        let dest_date = destination_map.get(path).copied();
        let action = file_decision(*date, dest_date);
        plan.push((path.clone(), action));
    }
    plan
}

fn format_duration(gap: Duration) -> String {
    let sec = gap.as_secs();
    match sec {
        0..3600 => format!("{}m", sec / 60),
        3600..86400 => format!("{}h", sec / 3600),
        _ => format!("{} days", sec / 86400),
    }
}

fn copy_file(source_path: &Path, dest_path: &Path) -> std::io::Result<()> {
    let date = std::fs::metadata(source_path)?.modified()?;
    if let Some(parent) = dest_path.parent() {
        std::fs::create_dir_all(parent)?
    };
    std::fs::copy(source_path, dest_path)?;
    let file = OpenOptions::new().write(true).open(dest_path)?;
    file.set_modified(date)?;
    Ok(())
}

fn confirm(question: &str) -> bool {
    let mut answer = String::new();

    print!("{} [y/N] ", question);
    let _ = std::io::stdout().flush();
    let result = std::io::stdin().read_line(&mut answer);
    match result {
        Ok(_) => matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes"),
        Err(_) => false,
    }
}

pub fn prepare_sync_folder(
    source_map: &FileMap,
    source_folder: &Path,
    destination_map: &FileMap,
    destination_folder: &Path,
    option: &SyncOption,
) -> Option<CopyTask> {
    let mut plan = action_plan(source_map, destination_map);
    let mut create_counter = 0;
    let mut update_counter = 0;
    let mut skip_counter = 0;
    let mut up_to_date_counter = 0;
    let mut copy_path = Vec::new();
    plan.sort_by(|a, b| a.0.cmp(&b.0));
    for (path, action) in plan {
        match action {
            Action::Create => {
                println!("+ {}", path.display());
                copy_path.push(path);
                create_counter += 1;
            }
            Action::Update => {
                println!("~ {}", path.display());
                copy_path.push(path);
                update_counter += 1;
            }
            Action::Skip { gap } => {
                eprintln!(
                    "Warning : file {} on destination is newer by {}",
                    path.display(),
                    format_duration(gap)
                );
                skip_counter += 1;
            }
            Action::UpToDate => {
                up_to_date_counter += 1;
                if option.verbose {
                    println!("file {} already up to date!", path.display());
                }
            }
        }
    }
    println!(
        "{} created, {} updated, {} skipped, {} up-to-date",
        create_counter, update_counter, skip_counter, up_to_date_counter
    );

    if create_counter == 0 && update_counter == 0 {
        println!("No update for folder {}", source_folder.display());
        return None;
    }

    if !option.dry_run
        && !option.yes
        && !confirm(&format!(
            "Copy {} files to {}, Proceed ?",
            create_counter + update_counter,
            destination_folder.display()
        ))
    {
        println!("Skipped");
        return None;
    }

    Some(CopyTask {
        source_folder: source_folder.to_path_buf(),
        dest_folder: destination_folder.to_path_buf(),
        copy_path,
    })
}

pub fn execute_sync_folder(
    copy_task: CopyTask,
    progress_bar: &ProgressBar,
) -> (usize, Vec<(PathBuf, String)>) {
    let mut success_copy = 0;
    let mut fails = Vec::new();
    for path in copy_task.copy_path {
        let source_path = copy_task.source_folder.join(&path);
        let dest_path = copy_task.dest_folder.join(&path);
        progress_bar.set_message(format!("Copying {}", path.display()));
        match copy_file(&source_path, &dest_path) {
            Ok(()) => success_copy += 1,
            Err(err) => {
                progress_bar.suspend(|| {
                    eprintln!(
                        "Failed to copy file {} with error : {}",
                        path.display(),
                        err
                    )
                });
                fails.push((path, err.to_string()));
            }
        }
        progress_bar.inc(1);
    }
    progress_bar.finish_with_message("Done");
    (success_copy, fails)
}

#[cfg(test)]
mod tests;

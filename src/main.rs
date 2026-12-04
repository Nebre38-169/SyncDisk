use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};
use config::{filter_for_machine, load_config, machine_name};
use indicatif::{MultiProgress, ProgressBar, ProgressStyle};
use scan::scan;
use setup::{folder_add, folder_list, folder_remove, ignore_add, ignore_remove};

use crate::sync::{execute_sync_folder, prepare_sync_folder};

mod config;
mod scan;
mod setup;
mod sync;

fn main() -> Result<(), String> {
    let cli = Cli::parse();
    match cli.command {
        Command::Pull(args) => run_sync(Direction::Pull, &args)?,
        Command::Push(args) => run_sync(Direction::Push, &args)?,
        Command::Folder { action } => match action {
            FolderAction::Add {
                disk,
                disk_folder,
                machine_folder,
                machine,
            } => {
                let machine = get_machine_name(machine)?;
                folder_add(&disk, &machine, &disk_folder, &machine_folder)?
            }
            FolderAction::Remove {
                disk,
                disk_folder,
                machine,
            } => {
                let machine = get_machine_name(machine)?;
                folder_remove(&disk, &machine, &disk_folder)?
            }
            FolderAction::List { disk, machine } => {
                let machine = get_machine_name(machine)?;
                folder_list(&disk, &machine)?;
            }
        },
        Command::Ignore { action } => match action {
            IgnoreAction::Add { disk, pattern } => ignore_add(&disk, &pattern)?,
            IgnoreAction::Remove { disk, pattern } => ignore_remove(&disk, &pattern)?,
        },
    }
    Ok(())
}

fn get_machine_name(machine: Option<String>) -> Result<String, String> {
    match machine {
        Some(name) => Ok(name),
        None => machine_name(),
    }
}

fn run_sync(direction: Direction, args: &SyncArgs) -> Result<(), String> {
    let disk_path = &args.disk;
    if !disk_path.is_dir() {
        return Err(format!("Unable to find disk {}", disk_path.display()));
    }

    let ignore_path = disk_path.join(".syncignore");
    let computer_name = machine_name()?;
    let configs = load_config(&disk_path.join(".filesync"))?;
    let filtered_configs = filter_for_machine(configs, &computer_name);
    if filtered_configs.is_empty() {
        return Err(format!(
            "File sync does not contain action for {}",
            computer_name
        ));
    }
    let option = sync::SyncOption {
        verbose: args.verbose,
        dry_run: args.dry_run,
        yes: args.yes,
    };
    let mut tasks = Vec::new();
    let multi_bar = MultiProgress::new();
    let sty =
        ProgressStyle::with_template("{prefix:12} : {bar:20.red/blue} {pos}/{len} {wide_msg}")
            .unwrap()
            .progress_chars("##-");
    for config in &filtered_configs {
        let disk_side = disk_path.join(&config.disk_path);
        let machine_side = &config.machine_path;
        let disk_map = scan(&disk_side, &ignore_path);
        let machine_map = scan(machine_side, &ignore_path);
        let (source_map, source_folder, destination_map, destination_folder) = match direction {
            Direction::Pull => (&disk_map, &disk_side, &machine_map, machine_side),
            Direction::Push => (&machine_map, machine_side, &disk_map, &disk_side),
        };
        println!(
            "From {} to {} :",
            source_folder.display(),
            destination_folder.display()
        );
        if let Some(task) = prepare_sync_folder(
            source_map,
            source_folder,
            destination_map,
            destination_folder,
            &option,
        ) {
            tasks.push((task, config.disk_path.display().to_string()));
        }
    }

    if option.dry_run {
        println!("Dry run. Finish");
        return Ok(());
    }

    if tasks.is_empty() {
        println!("Nothing to do. Finish");
        return Ok(());
    }

    let total = multi_bar.add(ProgressBar::new(tasks.len() as u64));
    total.set_style(sty.clone());
    total.set_prefix("Total");

    for (task, name) in tasks {
        let progress = multi_bar.insert_before(&total, ProgressBar::new(task.len() as u64));
        let progress = progress.with_style(sty.clone());
        progress.set_prefix(name.clone());
        let (success, fails) = execute_sync_folder(task, &progress);
        total.println(format!("{} successful copies for folder {}", success, name));
        if !fails.is_empty() {
            total.suspend(|| eprintln!("Failed {} copies in folder {}", fails.len(), name));
        }
        total.inc(1);
    }
    total.finish();
    Ok(())
}

#[derive(Debug, Clone, Copy)]
enum Direction {
    ///Sync using machine as reference
    Push,
    ///Sync using disk as reference
    Pull,
}

///Synchronize files between a disk and the machine
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    ///Push modification to disk
    Push(SyncArgs),
    ///Pull modification from disk
    Pull(SyncArgs),
    ///Help to write .filesync file
    Folder {
        #[command(subcommand)]
        action: FolderAction,
    },
    ///Help to write .syncignore
    Ignore {
        #[command(subcommand)]
        action: IgnoreAction,
    },
}

#[derive(Args)]
struct SyncArgs {
    ///Disk from or to sync files
    disk: PathBuf,
    /// Print sync action but does not act
    #[arg(long, conflicts_with = "yes")]
    dry_run: bool,
    ///Print more information
    #[arg(short, long)]
    verbose: bool,
    ///Skip confirmation
    #[arg(short, long)]
    yes: bool,
}

#[derive(Subcommand)]
enum FolderAction {
    ///Add a folder with its destination on the machine
    Add {
        ///Path to disk to sync
        disk: PathBuf,
        ///Folder on disk to sync
        disk_folder: PathBuf,
        ///Folder on machine to sync
        machine_folder: PathBuf,
        ///Machine name (if not given, use current one)
        #[arg(long)]
        machine: Option<String>,
    },
    ///Remove a folder with its destination on the machine
    Remove {
        ///Path to disk to sync
        disk: PathBuf,
        ///Folder on disk to sync,
        disk_folder: PathBuf,
        /// Machine name (if not given, use the current one)
        #[arg(long)]
        machine: Option<String>,
    },
    ///List configuration for a disk
    List {
        ///Path to disk to list
        disk: PathBuf,
        ///Specify a machine to list configuration for
        #[arg(long)]
        machine: Option<String>,
    },
}

#[derive(Subcommand)]
enum IgnoreAction {
    ///Add file/folder to the .syncignore
    Add {
        ///Path to disk to sync
        disk: PathBuf,
        ///Pattern which will be ignore by sync
        pattern: String,
    },
    ///Remove file/folder to the .syncignore
    Remove {
        ///Path to disk to sync
        disk: PathBuf,
        ///Pattern which will no longer by ignored by sync
        pattern: String,
    },
}

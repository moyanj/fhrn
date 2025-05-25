use clap::Parser;
use indicatif::{ProgressBar, ProgressStyle};
use std::{
    collections::HashMap,
    error::Error,
    ffi::OsStr,
    fs::{self, File},
    io::{self, Read},
    path::Path,
};
use xxhash_rust::xxh64::Xxh64;

#[derive(Debug)]
enum CustomError {
    IoError(io::Error),
    InvalidPath,
    RenameError(String),
}

impl std::fmt::Display for CustomError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CustomError::IoError(err) => write!(f, "IO error: {}", err),
            CustomError::InvalidPath => write!(f, "Invalid path"),
            CustomError::RenameError(msg) => write!(f, "Rename error: {}", msg),
        }
    }
}

impl std::error::Error for CustomError {}

impl From<io::Error> for CustomError {
    fn from(err: io::Error) -> Self {
        CustomError::IoError(err)
    }
}

#[derive(Parser, Debug)]
#[clap(
    version = "1.0",
    author = "MoYan <moyanjdc@moyanjdc.top>",
    about = "Rename files in a directory to avoid duplicates"
)]
struct Cli {
    #[clap(required = true)]
    directory: String,

    #[clap(short, long)]
    verbose: bool,
}

fn compute_xxh64(path: &Path) -> Result<String, CustomError> {
    let mut file = File::open(path)?;
    let mut hasher = Xxh64::new(0);
    let mut buffer = [0; 2 * 1024 * 1024]; // 2MB缓冲

    loop {
        let bytes_read = file.read(&mut buffer)?;
        if bytes_read == 0 {
            break;
        }
        hasher.update(&buffer[..bytes_read]);
    }

    let hash = hasher.digest();
    Ok(format!("{:x}", hash))
}

fn process_file(
    path: &Path,
    hash_map: &mut HashMap<String, String>,
    verbose: &bool,
) -> Result<(), CustomError> {
    let hash_str = compute_xxh64(path)?;

    if let Some(existing) = hash_map.get(&hash_str) {
        if *verbose {
            println!(
                "Duplicate found: {} (same as {}), removing...",
                path.display(),
                existing
            );
        }
        fs::remove_file(path)?;
        return Ok(());
    }

    let ext = path
        .extension()
        .and_then(OsStr::to_str)
        .filter(|s| !s.is_empty())
        .map(|s| format!(".{}", s))
        .unwrap_or_default();

    let new_path = path.with_file_name(format!("{}{}", hash_str, ext));

    fs::rename(path, &new_path).map_err(|e| {
        CustomError::RenameError(format!(
            "Failed to rename {} to {}: {}",
            path.display(),
            new_path.display(),
            e
        ))
    })?;

    hash_map.insert(hash_str, new_path.to_string_lossy().into_owned());

    if *verbose {
        println!("Renamed: {} -> {}", path.display(), new_path.display());
    }

    Ok(())
}

fn count_files(dir: &Path) -> io::Result<usize> {
    let mut count = 0;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            count += count_files(&path)?;
        } else {
            count += 1;
        }
    }
    Ok(count)
}

fn process_directory(
    dir: &str,
    hash_map: &mut HashMap<String, String>,
    verbose: &bool,
    pb: &ProgressBar,
) -> Result<(), CustomError> {
    let dir_path = Path::new(dir);
    let dir_iter = fs::read_dir(dir_path)?;

    for entry in dir_iter {
        let entry = match entry {
            Ok(e) => e,
            Err(e) => {
                eprintln!("Error reading directory entry: {}", e);
                continue;
            }
        };
        let path = entry.path();
        if path.is_file() {
            let file_name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            pb.set_message(file_name); // 设置当前文件名到进度条
            if let Err(e) = process_file(&path, hash_map, verbose) {
                eprintln!("{}", e);
            }
            pb.inc(1);
        } else if path.is_dir() {
            if let Err(e) = process_directory(
                path.to_str().ok_or(CustomError::InvalidPath)?,
                hash_map,
                verbose,
                pb,
            ) {
                eprintln!("{}", e);
            }
        }
    }

    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = Cli::parse();

    let metadata = fs::metadata(&args.directory).map_err(|_| CustomError::InvalidPath)?;
    if !metadata.is_dir() {
        return Err(CustomError::InvalidPath.into());
    }

    let total_files = count_files(Path::new(&args.directory)).unwrap_or(0);
    let pb = ProgressBar::new(total_files as u64);
    let style = ProgressStyle::default_bar()
        .template("{msg} [{elapsed_precise}] {bar:40.cyan/blue} {pos}/{len} (ETA: {eta}) ")? // 添加{msg}
        .progress_chars("=> ");
    pb.set_style(style);

    let mut hash_map = HashMap::new();
    process_directory(&args.directory, &mut hash_map, &args.verbose, &pb)?;
    pb.finish();
    Ok(())
}

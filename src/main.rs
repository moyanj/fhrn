use clap::Parser;
use std::{
    collections::HashMap,
    error::Error,
    ffi::OsStr,
    fs::{self, File},
    io::{self, Read},
    path::Path,
};
use xxhash_rust::xxh3::Xxh3;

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
#[clap(version = "1.0", author = "Your Name <your.email@example.com>")]
struct Cli {
    #[clap(required = true)]
    directory: String,

    #[clap(short, long)]
    verbose: bool,
}

fn compute_xxh3(path: &Path) -> Result<String, CustomError> {
    let mut file = File::open(path)?;
    let mut hasher = Xxh3::new();
    let mut buffer = [0; 32768]; // 增大缓冲区大小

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
) -> Result<(), CustomError> {
    let hash_str = compute_xxh3(path)?;
    let first_eight = &hash_str[..8];

    if let Some(existing) = hash_map.get(&hash_str) {
        println!(
            "Duplicate found: {} (same as {}), removing...",
            path.display(),
            existing
        );
        fs::remove_file(path)?;
        return Ok(());
    }

    let ext = path
        .extension()
        .and_then(OsStr::to_str)
        .filter(|s| !s.is_empty())
        .map(|s| format!(".{}", s))
        .unwrap_or_default();

    let mut new_path = path.with_file_name(format!("{}{}", first_eight, ext));
    let mut counter = 1;

    while new_path.exists() {
        let new_filename = format!("{}_{}{}", first_eight, counter, ext);
        new_path = path.with_file_name(new_filename);
        counter += 1;
    }

    fs::rename(path, &new_path).map_err(|e| {
        CustomError::RenameError(format!(
            "Failed to rename {} to {}: {}",
            path.display(),
            new_path.display(),
            e
        ))
    })?;

    hash_map.insert(hash_str, new_path.to_string_lossy().into_owned());

    println!(
        "Renamed: {} -> {}",
        path.display(),
        new_path.display()
    );

    Ok(())
}

fn process_directory(dir: &str, hash_map: &mut HashMap<String, String>) -> Result<(), CustomError> {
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
            if let Err(e) = process_file(&path, hash_map) {
                eprintln!("{}", e);
            }
        } else if path.is_dir() {
            if let Err(e) = process_directory(
                path.to_str().ok_or(CustomError::InvalidPath)?,
                hash_map,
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

    let mut hash_map = HashMap::new();
    process_directory(&args.directory, &mut hash_map)?;
    Ok(())
}

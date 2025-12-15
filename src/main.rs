use clap::Parser;
use indicatif::{ProgressBar, ProgressStyle};
use rayon::prelude::*;
use std::{
    collections::HashMap,
    error::Error,
    ffi::OsStr,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use walkdir::WalkDir;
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
    author = "MoYan <moyan@moyanjdc.top>",
    about = "Rename files in a directory to avoid duplicates"
)]
struct Cli {
    /// The directory to process
    #[clap(required = true)]
    directory: String,

    /// Verbose output
    #[clap(short, long)]
    verbose: bool,

    /// Number of threads to use
    #[clap(short, long, default_value_t = num_cpus::get())] // 默认使用系统逻辑核心数
    threads: usize,

    /// Dry run mode
    #[clap(long)]
    dry_run: bool,

    /// Do not delete duplicate files
    #[clap(short, long)]
    no_delete: bool,

    /// Do not rename files
    #[clap(short, long)]
    no_rename: bool,
}

fn compute_xxh64(path: &Path) -> Result<String, CustomError> {
    let mut file = File::open(path)?;
    let mut hasher = Xxh64::new(0);
    let mut buffer = vec![0; 2 * 1024 * 1024];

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
    hash_map: &Arc<Mutex<HashMap<String, String>>>,
    verbose: bool,
    dry_run: bool,
    no_delete: bool,
    no_rename: bool,
) -> Result<(), CustomError> {
    let hash_str = compute_xxh64(path)?;

    let mut map = hash_map.lock().unwrap();

    if let Some(existing) = map.get(&hash_str) {
        if verbose {
            println!(
                "Duplicate found: {} (same as {}), removing...",
                path.display(),
                existing
            );
        }
        if !no_delete {
            return Ok(());
        }

        return Ok(());
    }

    let ext = path
        .extension()
        .and_then(OsStr::to_str)
        .filter(|s| !s.is_empty())
        .map(|s| format!(".{}", s))
        .unwrap_or_default();

    let new_path = path.with_file_name(format!("{}{}", hash_str, ext));

    if dry_run {
        println!(
            "Dry run: Would rename {} to {}",
            path.display(),
            new_path.display()
        );
        return Ok(());
    }
    if !no_rename {
        fs::rename(path, &new_path).map_err(|e| {
            CustomError::RenameError(format!(
                "Failed to rename {} to {}: {}",
                path.display(),
                new_path.display(),
                e
            ))
        })?;
    }

    map.insert(hash_str, new_path.to_string_lossy().into_owned());

    if verbose {
        println!("Renamed: {} -> {}", path.display(), new_path.display());
    }

    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = Cli::parse();
    let root_path = Path::new(&args.directory);

    let metadata = fs::metadata(root_path).map_err(|_| CustomError::InvalidPath)?;
    if !metadata.is_dir() {
        return Err(CustomError::InvalidPath.into());
    }

    // --- 3. 使用 walkdir 收集所有文件路径 ---
    println!("Finding all files to process...");
    let files_to_process: Vec<PathBuf> = WalkDir::new(root_path)
        .into_iter()
        .filter_map(Result::ok) // 忽略读取时发生错误的条目
        .filter(|e| e.file_type().is_file()) // 只保留文件
        .map(|e| e.into_path()) // 将 DirEntry 转换为 PathBuf
        .collect();

    if files_to_process.is_empty() {
        println!("No files found to process.");
        return Ok(());
    }

    // --- 初始化进度条 ---
    let total_files = files_to_process.len() as u64;
    let pb = ProgressBar::new(total_files);
    let style = ProgressStyle::default_bar()
        .template(
            "{msg} [{elapsed_precise}] {bar:40.cyan/blue} {pos}/{len} ({percent}%, ETA: {eta})",
        )?
        .progress_chars("=> ");
    pb.set_style(style);

    // --- 设置共享状态 ---
    let hash_map = Arc::new(Mutex::new(HashMap::new()));

    println!("Starting processing...");

    // 创建自定义线程池
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(args.threads)
        .build()
        .expect("Failed to create thread pool");

    // 使用自定义线程池执行任务
    pool.install(|| {
        files_to_process.par_iter().for_each(|path| {
            let file_name_for_pb = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            pb.set_message(file_name_for_pb);

            if let Err(e) = process_file(
                path,
                &hash_map,
                args.verbose,
                args.dry_run,
                args.no_delete,
                args.no_rename,
            ) {
                eprintln!("Error processing file {}: {}", path.display(), e);
            }
            pb.inc(1);
        });
    });

    pb.finish_with_message("Processing complete.");
    Ok(())
}

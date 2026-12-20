//! Print page and row figures of local history databases, read-only.
//!
//! Usage: `db_stats [path ...]`. Without arguments, every `accounts/*_history.db` under the
//! current directory (the app data directory) is read. Output holds only numbers and table names.

use std::path::PathBuf;

fn main() {
    let mut paths: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if paths.is_empty() {
        if let Ok(entries) = std::fs::read_dir("accounts") {
            paths = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.to_string_lossy().ends_with("_history.db"))
                .collect();
        }
        paths.sort();
    }
    if paths.is_empty() {
        eprintln!("Không tìm thấy tệp accounts/*_history.db trong thư mục hiện tại.");
        std::process::exit(2);
    }
    for (index, path) in paths.iter().enumerate() {
        // The file name carries the account number: print only its position.
        println!("[db {}]", index + 1);
        let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
        match rusqlite::Connection::open_with_flags(path, flags)
            .map_err(anyhow::Error::from)
            .and_then(|conn| zalo_rust::storage_stats::read(&conn))
        {
            Ok(stats) => {
                for line in stats.report_lines() {
                    println!("{line}");
                }
            }
            Err(error) => println!("error={error}"),
        }
    }
}

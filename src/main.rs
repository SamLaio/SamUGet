#![cfg_attr(windows, windows_subsystem = "windows")]

use std::path::PathBuf;

use clap::Parser;

#[derive(Parser)]
struct Args {
    #[arg(long)]
    data_dir: Option<PathBuf>,
    source: Option<String>,
}

fn main() -> anyhow::Result<()> {
    let Args { data_dir, source } = Args::parse();
    if let Some(source) = &source {
        samuget::validate_download_address(source)?;
    }
    samuget::run_desktop_with_source(data_dir, source)
}

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use bindery_core as jwl;
mod ui;

use anyhow::Result;
use jwl::{merge_archives, read_jwlibrary, write_jwlibrary, ConflictPolicy, MergeOptions};
use std::path::PathBuf;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();

    // Optional CLI mode for scripting & automated verification:
    //   bindery --inspect <file.jwlibrary>
    //   bindery --merge <file1.jwlibrary> <file2.jwlibrary> ... -o <out.jwlibrary> [--policy newest|keep-both|order] [--device Name]
    if let Some(first) = args.first() {
        if first == "--inspect" {
            return run_cli_inspect(&args[1..]);
        } else if first == "--merge" {
            return run_cli_merge(&args[1..]);
        } else if first == "--help" || first == "-h" {
            println!("Bindery v{} — JW Library Backup Merger", env!("CARGO_PKG_VERSION"));
            println!("Usage:");
            println!("  bindery                                      Launch desktop GUI");
            println!("  bindery --inspect <file.jwlibrary>           Inspect backup stats & schema version");
            println!("  bindery --merge <in1> <in2> ... -o <out>     Merge backups into latest Schema v16");
            return Ok(());
        }
    }

    let mut viewport = egui::ViewportBuilder::default()
        .with_app_id("bindery")
        .with_title("Bindery — JW Library Backup Merger")
        .with_inner_size([1160.0, 740.0])
        .with_min_inner_size([900.0, 580.0]);

    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/bindery.png")) {
        viewport = viewport.with_icon(icon);
    }

    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "Bindery",
        native_options,
        Box::new(|_cc| Ok(Box::new(ui::BinderyApp::default()))),
    )
    .map_err(|e| anyhow::anyhow!("GUI error: {e}"))?;

    Ok(())
}

fn run_cli_inspect(args: &[String]) -> Result<()> {
    for arg in args {
        let p = PathBuf::from(arg);
        let arch = read_jwlibrary(&p)?;
        let s = arch.stats();
        println!(
            "{} | device={} | schema=v{} | modified={} | notes={} highlights={} bookmarks={} tags={} playlists={} media={}",
            arch.file_name,
            arch.display_device(),
            arch.effective_schema_version(),
            arch.last_modified,
            s.notes,
            s.highlights,
            s.bookmarks,
            s.tags,
            s.playlists,
            s.media_files,
        );
    }
    Ok(())
}

fn run_cli_merge(args: &[String]) -> Result<()> {
    let mut inputs: Vec<PathBuf> = Vec::new();
    let mut output: Option<PathBuf> = None;
    let mut opts = MergeOptions::default();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-o" | "--output" => {
                i += 1;
                if i < args.len() {
                    output = Some(PathBuf::from(&args[i]));
                }
            }
            "--policy" => {
                i += 1;
                if i < args.len() {
                    opts.conflict_policy = match args[i].as_str() {
                        "keep-both" | "both" => ConflictPolicy::KeepBoth,
                        "order" | "priority" => ConflictPolicy::PriorityOrder,
                        _ => ConflictPolicy::NewestWins,
                    };
                }
            }
            "--device" => {
                i += 1;
                if i < args.len() {
                    opts.output_device_name = args[i].clone();
                }
            }
            other => inputs.push(PathBuf::from(other)),
        }
        i += 1;
    }

    if inputs.is_empty() {
        anyhow::bail!("No input .jwlibrary files provided.");
    }
    let out_path = output.ok_or_else(|| anyhow::anyhow!("Missing -o <output.jwlibrary>"))?;

    let mut archives = Vec::with_capacity(inputs.len());
    for p in &inputs {
        archives.push(read_jwlibrary(p)?);
    }

    let merged = merge_archives(&archives, &opts);
    let hash = write_jwlibrary(&merged.archive, &out_path)?;
    let s = &merged.report.output_stats;
    println!(
        "Merged {} archives -> {} (schema v{}, sha256={})",
        archives.len(),
        out_path.display(),
        merged.report.target_schema_version,
        hash
    );
    println!(
        "  Locations: {} ({} deduped) | Notes: {} ({} deduped) | Highlights: {} ({} deduped)",
        s.locations,
        merged.report.deduplicated_locations,
        s.notes,
        merged.report.deduplicated_notes,
        s.highlights,
        merged.report.deduplicated_highlights
    );
    println!(
        "  Bookmarks: {} | Tags: {} | TagMaps: {} | InputFields: {} | Playlists: {} | Media: {}",
        s.bookmarks, s.tags, s.tag_maps, s.input_fields, s.playlists, s.media_files
    );
    println!("  Conflicts resolved: {}", merged.report.conflicts.len());
    Ok(())
}

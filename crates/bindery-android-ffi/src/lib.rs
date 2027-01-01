//! Panic-safe JNI bridge exposing `bindery-core` to the Kotlin/Compose Android app.

use bindery_core::{
    merge_archives, read_jwlibrary, write_jwlibrary, ConflictPolicy, JwlArchive, MergeOptions,
};
use jni::objects::{JClass, JString};
use jni::sys::jstring;
use jni::JNIEnv;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct StatsDto {
    locations: usize,
    notes: usize,
    highlights: usize,
    block_ranges: usize,
    bookmarks: usize,
    tags: usize,
    tag_maps: usize,
    input_fields: usize,
    playlists: usize,
    media_files: usize,
    extra_tables: usize,
    extra_rows: usize,
}

impl From<bindery_core::model::ArchiveStats> for StatsDto {
    fn from(s: bindery_core::model::ArchiveStats) -> Self {
        Self {
            locations: s.locations,
            notes: s.notes,
            highlights: s.highlights,
            block_ranges: s.block_ranges,
            bookmarks: s.bookmarks,
            tags: s.tags,
            tag_maps: s.tag_maps,
            input_fields: s.input_fields,
            playlists: s.playlists,
            media_files: s.media_files,
            extra_tables: s.extra_tables,
            extra_rows: s.extra_rows,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct InspectResponse {
    ok: bool,
    file_name: String,
    device_name: String,
    schema_version: i32,
    last_modified: String,
    file_size_bytes: u64,
    stats: StatsDto,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MergeOptionsDto {
    #[serde(default = "default_policy")]
    conflict_policy: String,
    #[serde(default = "default_true")]
    include_notes: bool,
    #[serde(default = "default_true")]
    include_highlights: bool,
    #[serde(default = "default_true")]
    include_bookmarks: bool,
    #[serde(default = "default_true")]
    include_tags: bool,
    #[serde(default = "default_true")]
    include_playlists: bool,
    #[serde(default = "default_true")]
    include_input_fields: bool,
    #[serde(default = "default_device")]
    output_device_name: String,
}

fn default_policy() -> String {
    "newest".to_string()
}
fn default_true() -> bool {
    true
}
fn default_device() -> String {
    "Bindery".to_string()
}

impl From<MergeOptionsDto> for MergeOptions {
    fn from(d: MergeOptionsDto) -> Self {
        let conflict_policy = match d.conflict_policy.as_str() {
            "keep_both" | "keep-both" => ConflictPolicy::KeepBoth,
            "priority_order" | "order" => ConflictPolicy::PriorityOrder,
            _ => ConflictPolicy::NewestWins,
        };
        Self {
            conflict_policy,
            include_notes: d.include_notes,
            include_highlights: d.include_highlights,
            include_bookmarks: d.include_bookmarks,
            include_tags: d.include_tags,
            include_playlists: d.include_playlists,
            include_input_fields: d.include_input_fields,
            output_device_name: d.output_device_name,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ConflictDto {
    kind: String,
    identifier: String,
    resolution: String,
    detail: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct NotePreviewDto {
    title: String,
    content: String,
    last_modified: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct PreviewResponse {
    ok: bool,
    target_schema_version: i32,
    adopted_future_schema: Option<String>,
    schema_upgrades: Vec<String>,
    warnings: Vec<String>,
    output_stats: StatsDto,
    deduplicated_notes: usize,
    deduplicated_highlights: usize,
    deduplicated_locations: usize,
    deduplicated_tags: usize,
    deduplicated_bookmarks: usize,
    conflicts: Vec<ConflictDto>,
    notes: Vec<NotePreviewDto>,
    default_output_file_name: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ExportResponse {
    ok: bool,
    sha256: String,
    target_schema_version: i32,
    output_stats: StatsDto,
}

#[derive(Debug, Serialize)]
struct ErrorResponse {
    ok: bool,
    error: String,
}

fn err_json(msg: impl Into<String>) -> String {
    serde_json::to_string(&ErrorResponse {
        ok: false,
        error: msg.into(),
    })
    .unwrap_or_else(|_| "{\"ok\":false,\"error\":\"Serialization error\"}".to_string())
}

/// Core JSON implementation for inspecting a backup file (also unit-testable outside JNI).
pub fn inspect_backup_json(path: &str) -> String {
    match read_jwlibrary(Path::new(path)) {
        Ok(arch) => {
            let resp = InspectResponse {
                ok: true,
                file_name: arch.file_name.clone(),
                device_name: arch.display_device(),
                schema_version: arch.effective_schema_version(),
                last_modified: arch.last_modified.clone(),
                file_size_bytes: arch.file_size_bytes,
                stats: arch.stats().into(),
            };
            serde_json::to_string(&resp).unwrap_or_else(|e| err_json(e.to_string()))
        }
        Err(e) => err_json(format!("{e:#}")),
    }
}

fn load_all(paths_json: &str) -> anyhow::Result<Vec<JwlArchive>> {
    let paths: Vec<String> = serde_json::from_str(paths_json)?;
    if paths.is_empty() {
        anyhow::bail!("No backup files provided.");
    }
    let mut out = Vec::with_capacity(paths.len());
    for p in paths {
        out.push(read_jwlibrary(Path::new(&p))?);
    }
    Ok(out)
}

/// Core JSON implementation for previewing a merge.
pub fn preview_merge_json(paths_json: &str, options_json: &str) -> String {
    let run = || -> anyhow::Result<String> {
        let archives = load_all(paths_json)?;
        let opts_dto: MergeOptionsDto = serde_json::from_str(options_json)?;
        let opts: MergeOptions = opts_dto.into();
        let res = merge_archives(&archives, &opts);
        let r = res.report;

        let notes: Vec<NotePreviewDto> = res
            .archive
            .notes
            .iter()
            .take(300)
            .map(|n| NotePreviewDto {
                title: n.title.clone().unwrap_or_else(|| "(Untitled)".to_string()),
                content: n.content.clone().unwrap_or_default(),
                last_modified: n.last_modified.clone(),
            })
            .collect();

        let conflicts: Vec<ConflictDto> = r
            .conflicts
            .into_iter()
            .map(|c| ConflictDto {
                kind: c.kind,
                identifier: c.identifier,
                resolution: c.resolution,
                detail: c.detail,
            })
            .collect();

        let resp = PreviewResponse {
            ok: true,
            target_schema_version: r.target_schema_version,
            adopted_future_schema: r.adopted_future_schema,
            schema_upgrades: r.schema_upgrades,
            warnings: r.warnings,
            output_stats: r.output_stats.into(),
            deduplicated_notes: r.deduplicated_notes,
            deduplicated_highlights: r.deduplicated_highlights,
            deduplicated_locations: r.deduplicated_locations,
            deduplicated_tags: r.deduplicated_tags,
            deduplicated_bookmarks: r.deduplicated_bookmarks,
            conflicts,
            notes,
            default_output_file_name: res.archive.file_name,
        };
        Ok(serde_json::to_string(&resp)?)
    };

    match run() {
        Ok(s) => s,
        Err(e) => err_json(format!("{e:#}")),
    }
}

/// Core JSON implementation for merging and writing a verified `.jwlibrary` file.
pub fn export_merge_json(paths_json: &str, options_json: &str, output_path: &str) -> String {
    let run = || -> anyhow::Result<String> {
        let archives = load_all(paths_json)?;
        let opts_dto: MergeOptionsDto = serde_json::from_str(options_json)?;
        let opts: MergeOptions = opts_dto.into();
        let res = merge_archives(&archives, &opts);
        let sha256 = write_jwlibrary(&res.archive, Path::new(output_path))?;
        let resp = ExportResponse {
            ok: true,
            sha256,
            target_schema_version: res.report.target_schema_version,
            output_stats: res.report.output_stats.into(),
        };
        Ok(serde_json::to_string(&resp)?)
    };

    match run() {
        Ok(s) => s,
        Err(e) => err_json(format!("{e:#}")),
    }
}

fn to_jstring(env: &mut JNIEnv, s: String) -> jstring {
    env.new_string(s)
        .map(|js| js.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_io_github_asteng88_bindery_core_BinderyBridge_inspectBackup(
    mut env: JNIEnv,
    _class: JClass,
    path: JString,
) -> jstring {
    let path_str: String = match env.get_string(&path) {
        Ok(s) => s.into(),
        Err(e) => return to_jstring(&mut env, err_json(format!("JNI string error: {e}"))),
    };
    let result = std::panic::catch_unwind(|| inspect_backup_json(&path_str))
        .unwrap_or_else(|_| err_json("Unexpected native panic in inspectBackup"));
    to_jstring(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_io_github_asteng88_bindery_core_BinderyBridge_previewMerge(
    mut env: JNIEnv,
    _class: JClass,
    paths_json: JString,
    options_json: JString,
) -> jstring {
    let paths_str: String = match env.get_string(&paths_json) {
        Ok(s) => s.into(),
        Err(e) => return to_jstring(&mut env, err_json(format!("JNI paths error: {e}"))),
    };
    let opts_str: String = match env.get_string(&options_json) {
        Ok(s) => s.into(),
        Err(e) => return to_jstring(&mut env, err_json(format!("JNI options error: {e}"))),
    };
    let result = std::panic::catch_unwind(|| preview_merge_json(&paths_str, &opts_str))
        .unwrap_or_else(|_| err_json("Unexpected native panic in previewMerge"));
    to_jstring(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_io_github_asteng88_bindery_core_BinderyBridge_exportMerge(
    mut env: JNIEnv,
    _class: JClass,
    paths_json: JString,
    options_json: JString,
    output_path: JString,
) -> jstring {
    let paths_str: String = match env.get_string(&paths_json) {
        Ok(s) => s.into(),
        Err(e) => return to_jstring(&mut env, err_json(format!("JNI paths error: {e}"))),
    };
    let opts_str: String = match env.get_string(&options_json) {
        Ok(s) => s.into(),
        Err(e) => return to_jstring(&mut env, err_json(format!("JNI options error: {e}"))),
    };
    let out_str: String = match env.get_string(&output_path) {
        Ok(s) => s.into(),
        Err(e) => return to_jstring(&mut env, err_json(format!("JNI output path error: {e}"))),
    };
    let result = std::panic::catch_unwind(|| export_merge_json(&paths_str, &opts_str, &out_str))
        .unwrap_or_else(|_| err_json("Unexpected native panic in exportMerge"));
    to_jstring(&mut env, result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_json_error_handling_is_panic_safe() {
        let res = inspect_backup_json("nonexistent_file.jwlibrary");
        let v: serde_json::Value = serde_json::from_str(&res).unwrap();
        assert_eq!(v["ok"], false);
        assert!(v["error"].as_str().unwrap().len() > 0);
    }
}

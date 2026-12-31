//! Strongly-typed in-memory representation of a JW Library (`.jwlibrary`) backup.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

/// Dynamic SQLite cell value for preserving unknown future columns and tables.
#[derive(Debug, Clone, PartialEq)]
pub enum SqlVal {
    Null,
    Integer(i64),
    Real(f64),
    Text(String),
    Blob(Vec<u8>),
}

impl SqlVal {
    pub fn from_rusqlite(v: rusqlite::types::Value) -> Self {
        match v {
            rusqlite::types::Value::Null => SqlVal::Null,
            rusqlite::types::Value::Integer(i) => SqlVal::Integer(i),
            rusqlite::types::Value::Real(f) => SqlVal::Real(f),
            rusqlite::types::Value::Text(s) => SqlVal::Text(s),
            rusqlite::types::Value::Blob(b) => SqlVal::Blob(b),
        }
    }

    pub fn to_rusqlite(&self) -> rusqlite::types::Value {
        match self {
            SqlVal::Null => rusqlite::types::Value::Null,
            SqlVal::Integer(i) => rusqlite::types::Value::Integer(*i),
            SqlVal::Real(f) => rusqlite::types::Value::Real(*f),
            SqlVal::Text(s) => rusqlite::types::Value::Text(s.clone()),
            SqlVal::Blob(b) => rusqlite::types::Value::Blob(b.clone()),
        }
    }

    /// Canonical key string for deduplication of unknown future rows.
    pub fn dedup_key(&self) -> String {
        match self {
            SqlVal::Null => "N".to_string(),
            SqlVal::Integer(i) => format!("I:{i}"),
            SqlVal::Real(f) => format!("R:{:016x}", f.to_bits()),
            SqlVal::Text(s) => format!("T:{}:{}", s.len(), s),
            SqlVal::Blob(b) => format!("B:{}:{:?}", b.len(), b),
        }
    }
}

/// Foreign-key relationship discovered via `PRAGMA foreign_key_list` on an unknown future table.
#[derive(Debug, Clone)]
pub struct ForeignKeySpec {
    pub from_col: String,
    pub to_table: String,
}

/// An unknown future table captured dynamically from a schema > v16 backup.
#[derive(Debug, Clone)]
pub struct ExtraTableData {
    pub name: String,
    pub columns: Vec<String>,
    pub foreign_keys: Vec<ForeignKeySpec>,
    pub rows: Vec<Vec<SqlVal>>,
}

/// Captured live DDL snapshot from an archive (used when adopting a future schema > v16).
#[derive(Debug, Clone)]
pub struct CapturedSchema {
    pub schema_version: i32,
    pub source_device: String,
    pub table_ddls: Vec<(String, String)>,
    pub index_ddls: Vec<String>,
    pub trigger_ddls: Vec<String>,
    pub grdb_migrations: Vec<String>,
}

/// Top-level `manifest.json` inside a `.jwlibrary` archive.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub creation_date: String,
    #[serde(default = "default_manifest_version")]
    pub version: i32,
    #[serde(default, rename = "type")]
    pub backup_type: i32,
    pub user_data_backup: UserDataBackupMeta,
}

fn default_manifest_version() -> i32 {
    1
}

/// `userDataBackup` metadata block inside `manifest.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserDataBackupMeta {
    #[serde(default)]
    pub last_modified_date: String,
    #[serde(default)]
    pub device_name: String,
    #[serde(default = "default_db_name")]
    pub database_name: String,
    #[serde(default)]
    pub hash: String,
    #[serde(default)]
    pub schema_version: i32,
}

fn default_db_name() -> String {
    "userData.db".to_string()
}

#[derive(Debug, Clone)]
pub struct LocationRow {
    pub location_id: i64,
    pub book_number: Option<i64>,
    pub chapter_number: Option<i64>,
    pub document_id: Option<i64>,
    pub track: Option<i64>,
    pub issue_tag_number: i64,
    pub key_symbol: Option<String>,
    pub meps_language: Option<i64>,
    pub location_type: i64,
    pub title: Option<String>,
    pub specialty: Option<String>,
    pub edition: Option<String>,
    pub extra_cols: BTreeMap<String, SqlVal>,
}

#[derive(Debug, Clone)]
pub struct UserMarkRow {
    pub user_mark_id: i64,
    pub color_index: i64,
    pub location_id: i64,
    pub style_index: i64,
    pub user_mark_guid: String,
    pub version: i64,
    pub extra_cols: BTreeMap<String, SqlVal>,
}

#[derive(Debug, Clone)]
pub struct BlockRangeRow {
    pub block_range_id: i64,
    pub block_type: i64,
    pub identifier: i64,
    pub start_token: Option<i64>,
    pub end_token: Option<i64>,
    pub user_mark_id: i64,
    pub extra_cols: BTreeMap<String, SqlVal>,
}

#[derive(Debug, Clone)]
pub struct NoteRow {
    pub note_id: i64,
    pub guid: String,
    pub user_mark_id: Option<i64>,
    pub location_id: Option<i64>,
    pub title: Option<String>,
    pub content: Option<String>,
    pub last_modified: String,
    pub created: String,
    pub block_type: i64,
    pub block_identifier: Option<i64>,
    pub extra_cols: BTreeMap<String, SqlVal>,
}

#[derive(Debug, Clone)]
pub struct TagRow {
    pub tag_id: i64,
    pub tag_type: i64,
    pub name: String,
    pub extra_cols: BTreeMap<String, SqlVal>,
}

#[derive(Debug, Clone)]
pub struct TagMapRow {
    pub tag_map_id: i64,
    pub playlist_item_id: Option<i64>,
    pub location_id: Option<i64>,
    pub note_id: Option<i64>,
    pub tag_id: i64,
    pub position: i64,
    pub extra_cols: BTreeMap<String, SqlVal>,
}

#[derive(Debug, Clone)]
pub struct BookmarkRow {
    pub bookmark_id: i64,
    pub location_id: i64,
    pub publication_location_id: i64,
    pub slot: i64,
    pub title: String,
    pub snippet: Option<String>,
    pub block_type: i64,
    pub block_identifier: Option<i64>,
    pub extra_cols: BTreeMap<String, SqlVal>,
}

#[derive(Debug, Clone)]
pub struct InputFieldRow {
    pub location_id: i64,
    pub text_tag: String,
    pub value: String,
    pub extra_cols: BTreeMap<String, SqlVal>,
}

#[derive(Debug, Clone)]
pub struct IndependentMediaRow {
    pub independent_media_id: i64,
    pub original_filename: String,
    pub file_path: String,
    pub mime_type: String,
    pub hash: String,
    pub extra_cols: BTreeMap<String, SqlVal>,
}

#[derive(Debug, Clone)]
pub struct PlaylistItemAccuracyRow {
    pub id: i64,
    pub description: String,
}

#[derive(Debug, Clone)]
pub struct PlaylistItemRow {
    pub playlist_item_id: i64,
    pub label: String,
    pub start_trim_offset_ticks: Option<i64>,
    pub end_trim_offset_ticks: Option<i64>,
    pub accuracy: i64,
    pub end_action: i64,
    pub thumbnail_file_path: Option<String>,
    pub extra_cols: BTreeMap<String, SqlVal>,
}

#[derive(Debug, Clone)]
pub struct PlaylistItemIndependentMediaMapRow {
    pub playlist_item_id: i64,
    pub independent_media_id: i64,
    pub duration_ticks: i64,
}

#[derive(Debug, Clone)]
pub struct PlaylistItemLocationMapRow {
    pub playlist_item_id: i64,
    pub location_id: i64,
    pub major_multimedia_type: i64,
    pub base_duration_ticks: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct PlaylistItemMarkerRow {
    pub marker_id: i64,
    pub playlist_item_id: i64,
    pub label: String,
    pub start_time_ticks: i64,
    pub duration_ticks: i64,
    pub end_transition_duration_ticks: i64,
}

#[derive(Debug, Clone)]
pub struct PlaylistItemMarkerBibleVerseMapRow {
    pub marker_id: i64,
    pub verse_id: i64,
}

#[derive(Debug, Clone)]
pub struct PlaylistItemMarkerParagraphMapRow {
    pub marker_id: i64,
    pub meps_document_id: i64,
    pub paragraph_index: i64,
    pub marker_index_within_paragraph: i64,
}

/// Summary statistics for a loaded or merged JW Library archive.
#[derive(Debug, Clone, Default)]
pub struct ArchiveStats {
    pub locations: usize,
    pub notes: usize,
    pub highlights: usize,
    pub block_ranges: usize,
    pub bookmarks: usize,
    pub tags: usize,
    pub tag_maps: usize,
    pub input_fields: usize,
    pub playlists: usize,
    pub media_files: usize,
    pub extra_tables: usize,
    pub extra_rows: usize,
}

/// Complete in-memory representation of a `.jwlibrary` archive.
#[derive(Debug, Clone)]
pub struct JwlArchive {
    pub source_path: Option<PathBuf>,
    pub file_name: String,
    pub file_size_bytes: u64,
    pub manifest: Manifest,
    pub db_schema_version: i32,
    pub last_modified: String,
    pub locations: Vec<LocationRow>,
    pub user_marks: Vec<UserMarkRow>,
    pub block_ranges: Vec<BlockRangeRow>,
    pub notes: Vec<NoteRow>,
    pub tags: Vec<TagRow>,
    pub tag_maps: Vec<TagMapRow>,
    pub bookmarks: Vec<BookmarkRow>,
    pub input_fields: Vec<InputFieldRow>,
    pub independent_media: Vec<IndependentMediaRow>,
    pub playlist_accuracies: Vec<PlaylistItemAccuracyRow>,
    pub playlist_items: Vec<PlaylistItemRow>,
    pub playlist_media_maps: Vec<PlaylistItemIndependentMediaMapRow>,
    pub playlist_location_maps: Vec<PlaylistItemLocationMapRow>,
    pub playlist_markers: Vec<PlaylistItemMarkerRow>,
    pub playlist_marker_verse_maps: Vec<PlaylistItemMarkerBibleVerseMapRow>,
    pub playlist_marker_paragraph_maps: Vec<PlaylistItemMarkerParagraphMapRow>,
    /// Raw file blobs stored inside the ZIP archive (e.g., IndependentMedia files, default_thumbnail.png).
    pub media_blobs: HashMap<String, Vec<u8>>,
    /// Unknown future tables captured dynamically (for schema > v16 forward compatibility).
    pub extra_tables: Vec<ExtraTableData>,
    /// Live SQLite DDL snapshot (populated when reading a future schema > v16 so it can be adopted).
    pub adopted_schema: Option<CapturedSchema>,
}

impl JwlArchive {
    pub fn stats(&self) -> ArchiveStats {
        ArchiveStats {
            locations: self.locations.len(),
            notes: self.notes.len(),
            highlights: self.user_marks.len(),
            block_ranges: self.block_ranges.len(),
            bookmarks: self.bookmarks.len(),
            tags: self.tags.len(),
            tag_maps: self.tag_maps.len(),
            input_fields: self.input_fields.len(),
            playlists: self.playlist_items.len(),
            media_files: self.independent_media.len(),
            extra_tables: self.extra_tables.len(),
            extra_rows: self.extra_tables.iter().map(|t| t.rows.len()).sum(),
        }
    }

    /// Best-effort effective schema version (max of SQLite PRAGMA user_version and manifest.schemaVersion).
    pub fn effective_schema_version(&self) -> i32 {
        self.db_schema_version.max(self.manifest.user_data_backup.schema_version)
    }

    /// Human-friendly display name (device name or file stem).
    pub fn display_device(&self) -> String {
        let dev = self.manifest.user_data_backup.device_name.trim();
        if !dev.is_empty() {
            dev.to_string()
        } else {
            self.file_name
                .strip_suffix(".jwlibrary")
                .unwrap_or(&self.file_name)
                .to_string()
        }
    }
}

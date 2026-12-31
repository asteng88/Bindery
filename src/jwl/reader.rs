//! Version-agnostic reader for `.jwlibrary` backup archives (supports schema v5 through v16+
//! and dynamically captures unknown future columns & tables for forward compatibility).

use crate::jwl::model::*;
use crate::jwl::schema::{
    capture_live_schema, extra_columns_for, has_col, list_tables, table_columns, KNOWN_TABLES,
    LATEST_SCHEMA_VERSION,
};
use anyhow::{Context, Result};
use rusqlite::{Connection, OpenFlags, Row};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use zip::ZipArchive;

/// Helper to read dynamically-appended extra columns starting at `base_idx`.
fn read_extra_cols(r: &Row<'_>, base_idx: usize, extra_names: &[String]) -> rusqlite::Result<BTreeMap<String, SqlVal>> {
    let mut map = BTreeMap::new();
    for (i, name) in extra_names.iter().enumerate() {
        let v: rusqlite::types::Value = r.get(base_idx + i)?;
        map.insert(name.clone(), SqlVal::from_rusqlite(v));
    }
    Ok(map)
}

fn format_extra_select(extra_names: &[String]) -> String {
    if extra_names.is_empty() {
        String::new()
    } else {
        let quoted: Vec<String> = extra_names
            .iter()
            .map(|c| format!("\"{}\"", c.replace('"', "\"\"")))
            .collect();
        format!(", {}", quoted.join(", "))
    }
}

/// Reads and parses a `.jwlibrary` archive from disk, automatically adapting to any
/// historical OR future JW Library SQLite schema version.
pub fn read_jwlibrary(path: &Path) -> Result<JwlArchive> {
    let file_meta = std::fs::metadata(path)
        .with_context(|| format!("Cannot access file {}", path.display()))?;
    let file_size_bytes = file_meta.len();
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("backup.jwlibrary")
        .to_string();

    let file = File::open(path).with_context(|| format!("Cannot open {}", path.display()))?;
    let mut zip = ZipArchive::new(file)
        .with_context(|| format!("{} is not a valid ZIP / .jwlibrary archive", file_name))?;

    // 1. Parse manifest.json if present
    let manifest: Manifest = if let Ok(mut mf) = zip.by_name("manifest.json") {
        let mut s = String::new();
        mf.read_to_string(&mut s)?;
        serde_json::from_str(&s).with_context(|| format!("Invalid manifest.json in {file_name}"))?
    } else {
        Manifest {
            name: file_name.clone(),
            creation_date: String::new(),
            version: 1,
            backup_type: 0,
            user_data_backup: UserDataBackupMeta {
                last_modified_date: String::new(),
                device_name: String::new(),
                database_name: "userData.db".to_string(),
                hash: String::new(),
                schema_version: 0,
            },
        }
    };

    let db_name = if manifest.user_data_backup.database_name.is_empty() {
        "userData.db".to_string()
    } else {
        manifest.user_data_backup.database_name.clone()
    };

    // 2. Extract userData.db and collect all other archive blobs
    let mut db_bytes = Vec::new();
    let mut media_blobs: HashMap<String, Vec<u8>> = HashMap::new();

    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_string();
        if name.eq_ignore_ascii_case(&db_name) {
            entry.read_to_end(&mut db_bytes)?;
        } else if !name.eq_ignore_ascii_case("manifest.json") {
            let mut buf = Vec::with_capacity(entry.size() as usize);
            entry.read_to_end(&mut buf)?;
            media_blobs.insert(name, buf);
        }
    }

    if db_bytes.is_empty() {
        anyhow::bail!("Database '{}' not found inside {}", db_name, file_name);
    }

    let mut tmp = tempfile::NamedTempFile::new()?;
    tmp.write_all(&db_bytes)?;
    tmp.flush()?;

    let conn = Connection::open_with_flags(tmp.path(), OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("Failed to open SQLite database in {file_name}"))?;

    let db_schema_version: i32 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap_or(manifest.user_data_backup.schema_version);

    let effective_ver = db_schema_version.max(manifest.user_data_backup.schema_version);
    let tables = list_tables(&conn)?;

    let last_modified = read_last_modified(&conn, &tables)
        .unwrap_or_else(|| manifest.user_data_backup.last_modified_date.clone());

    let locations = read_locations(&conn, &tables)?;
    let user_marks = read_user_marks(&conn, &tables)?;
    let block_ranges = read_block_ranges(&conn, &tables)?;
    let notes = read_notes(&conn, &tables, &last_modified)?;
    let tags = read_tags(&conn, &tables)?;
    let tag_maps = read_tag_maps(&conn, &tables)?;
    let bookmarks = read_bookmarks(&conn, &tables)?;
    let input_fields = read_input_fields(&conn, &tables)?;
    let independent_media = read_independent_media(&conn, &tables)?;
    let playlist_accuracies = read_playlist_accuracies(&conn, &tables)?;
    let playlist_items = read_playlist_items(&conn, &tables)?;
    let playlist_media_maps = read_playlist_media_maps(&conn, &tables)?;
    let playlist_location_maps = read_playlist_location_maps(&conn, &tables)?;
    let playlist_markers = read_playlist_markers(&conn, &tables)?;
    let playlist_marker_verse_maps = read_playlist_marker_verse_maps(&conn, &tables)?;
    let playlist_marker_paragraph_maps = read_playlist_marker_paragraph_maps(&conn, &tables)?;
    let extra_tables = read_extra_tables(&conn, &tables)?;

    // Capture full live DDL if this archive uses a future schema (> v16)
    let adopted_schema = if effective_ver > LATEST_SCHEMA_VERSION {
        let dev = if manifest.user_data_backup.device_name.trim().is_empty() {
            file_name.clone()
        } else {
            manifest.user_data_backup.device_name.trim().to_string()
        };
        Some(capture_live_schema(&conn, effective_ver, dev)?)
    } else {
        None
    };

    Ok(JwlArchive {
        source_path: Some(path.to_path_buf()),
        file_name,
        file_size_bytes,
        manifest,
        db_schema_version,
        last_modified,
        locations,
        user_marks,
        block_ranges,
        notes,
        tags,
        tag_maps,
        bookmarks,
        input_fields,
        independent_media,
        playlist_accuracies,
        playlist_items,
        playlist_media_maps,
        playlist_location_maps,
        playlist_markers,
        playlist_marker_verse_maps,
        playlist_marker_paragraph_maps,
        media_blobs,
        extra_tables,
        adopted_schema,
    })
}

fn read_last_modified(conn: &Connection, tables: &HashSet<String>) -> Option<String> {
    if !tables.contains("LastModified") {
        return None;
    }
    conn.query_row("SELECT LastModified FROM LastModified LIMIT 1", [], |r| r.get(0))
        .ok()
}

fn read_locations(conn: &Connection, tables: &HashSet<String>) -> Result<Vec<LocationRow>> {
    if !tables.contains("Location") {
        return Ok(Vec::new());
    }
    let cols = table_columns(conn, "Location")?;
    let extras = extra_columns_for(
        conn,
        "Location",
        &[
            "LocationId", "BookNumber", "ChapterNumber", "DocumentId", "Track",
            "IssueTagNumber", "KeySymbol", "MepsLanguage", "Type", "Title", "Specialty", "Edition",
        ],
    )?;
    let sel_track = if has_col(&cols, "Track") { "Track" } else { "NULL" };
    let sel_issue = if has_col(&cols, "IssueTagNumber") { "COALESCE(IssueTagNumber, 0)" } else { "0" };
    let sel_title = if has_col(&cols, "Title") { "Title" } else { "NULL" };
    let sel_spec = if has_col(&cols, "Specialty") { "Specialty" } else { "NULL" };
    let sel_ed = if has_col(&cols, "Edition") { "Edition" } else { "NULL" };
    let extra_sql = format_extra_select(&extras);

    let sql = format!(
        "SELECT LocationId, BookNumber, ChapterNumber, DocumentId, {sel_track}, {sel_issue}, \
         KeySymbol, MepsLanguage, Type, {sel_title}, {sel_spec}, {sel_ed}{extra_sql} FROM Location"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |r| {
        Ok(LocationRow {
            location_id: r.get(0)?,
            book_number: r.get(1)?,
            chapter_number: r.get(2)?,
            document_id: r.get(3)?,
            track: r.get(4)?,
            issue_tag_number: r.get(5)?,
            key_symbol: r.get(6)?,
            meps_language: r.get(7)?,
            location_type: r.get(8)?,
            title: r.get(9)?,
            specialty: r.get(10)?,
            edition: r.get(11)?,
            extra_cols: read_extra_cols(r, 12, &extras)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

fn read_user_marks(conn: &Connection, tables: &HashSet<String>) -> Result<Vec<UserMarkRow>> {
    if !tables.contains("UserMark") {
        return Ok(Vec::new());
    }
    let cols = table_columns(conn, "UserMark")?;
    let extras = extra_columns_for(
        conn,
        "UserMark",
        &["UserMarkId", "ColorIndex", "LocationId", "StyleIndex", "UserMarkGuid", "Version"],
    )?;
    let sel_style = if has_col(&cols, "StyleIndex") { "COALESCE(StyleIndex, 0)" } else { "0" };
    let sel_ver = if has_col(&cols, "Version") { "COALESCE(Version, 1)" } else { "1" };
    let extra_sql = format_extra_select(&extras);

    let sql = format!(
        "SELECT UserMarkId, ColorIndex, LocationId, {sel_style}, UserMarkGuid, {sel_ver}{extra_sql} FROM UserMark"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |r| {
        Ok(UserMarkRow {
            user_mark_id: r.get(0)?,
            color_index: r.get(1)?,
            location_id: r.get(2)?,
            style_index: r.get(3)?,
            user_mark_guid: r.get(4)?,
            version: r.get(5)?,
            extra_cols: read_extra_cols(r, 6, &extras)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

fn read_block_ranges(conn: &Connection, tables: &HashSet<String>) -> Result<Vec<BlockRangeRow>> {
    if !tables.contains("BlockRange") {
        return Ok(Vec::new());
    }
    let extras = extra_columns_for(
        conn,
        "BlockRange",
        &["BlockRangeId", "BlockType", "Identifier", "StartToken", "EndToken", "UserMarkId"],
    )?;
    let extra_sql = format_extra_select(&extras);
    let sql = format!(
        "SELECT BlockRangeId, BlockType, Identifier, StartToken, EndToken, UserMarkId{extra_sql} FROM BlockRange"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |r| {
        Ok(BlockRangeRow {
            block_range_id: r.get(0)?,
            block_type: r.get(1)?,
            identifier: r.get(2)?,
            start_token: r.get(3)?,
            end_token: r.get(4)?,
            user_mark_id: r.get(5)?,
            extra_cols: read_extra_cols(r, 6, &extras)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

fn read_notes(conn: &Connection, tables: &HashSet<String>, fallback_ts: &str) -> Result<Vec<NoteRow>> {
    if !tables.contains("Note") {
        return Ok(Vec::new());
    }
    let cols = table_columns(conn, "Note")?;
    let extras = extra_columns_for(
        conn,
        "Note",
        &[
            "NoteId", "Guid", "UserMarkId", "LocationId", "Title", "Content",
            "LastModified", "Created", "BlockType", "BlockIdentifier",
        ],
    )?;
    let sel_created = if has_col(&cols, "Created") {
        "COALESCE(Created, LastModified)"
    } else {
        "LastModified"
    };
    let sel_bt = if has_col(&cols, "BlockType") { "COALESCE(BlockType, 0)" } else { "0" };
    let sel_bi = if has_col(&cols, "BlockIdentifier") { "BlockIdentifier" } else { "NULL" };
    let extra_sql = format_extra_select(&extras);

    let sql = format!(
        "SELECT NoteId, Guid, UserMarkId, LocationId, Title, Content, LastModified, {sel_created}, \
         {sel_bt}, {sel_bi}{extra_sql} FROM Note"
    );
    let mut stmt = conn.prepare(&sql)?;
    let fallback = if fallback_ts.is_empty() {
        "2020-01-01T00:00:00Z"
    } else {
        fallback_ts
    };
    let rows = stmt.query_map([], |r| {
        let lm: Option<String> = r.get(6)?;
        let cr: Option<String> = r.get(7)?;
        let lm_str = lm.filter(|s| !s.is_empty()).unwrap_or_else(|| fallback.to_string());
        let cr_str = cr.filter(|s| !s.is_empty()).unwrap_or_else(|| lm_str.clone());
        let mut bt: i64 = r.get(8)?;
        let mut bi: Option<i64> = r.get(9)?;
        if bt == 0 {
            bi = None;
        } else if bi.is_none() || !(1..=2).contains(&bt) {
            bt = 0;
            bi = None;
        }
        Ok(NoteRow {
            note_id: r.get(0)?,
            guid: r.get(1)?,
            user_mark_id: r.get(2)?,
            location_id: r.get(3)?,
            title: r.get(4)?,
            content: r.get(5)?,
            last_modified: lm_str,
            created: cr_str,
            block_type: bt,
            block_identifier: bi,
            extra_cols: read_extra_cols(r, 10, &extras)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

fn read_tags(conn: &Connection, tables: &HashSet<String>) -> Result<Vec<TagRow>> {
    if !tables.contains("Tag") {
        return Ok(Vec::new());
    }
    let cols = table_columns(conn, "Tag")?;
    let extras = extra_columns_for(conn, "Tag", &["TagId", "Type", "Name"])?;
    let sel_type = if has_col(&cols, "Type") { "COALESCE(Type, 1)" } else { "1" };
    let extra_sql = format_extra_select(&extras);
    let sql = format!("SELECT TagId, {sel_type}, Name{extra_sql} FROM Tag");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |r| {
        Ok(TagRow {
            tag_id: r.get(0)?,
            tag_type: r.get(1)?,
            name: r.get(2)?,
            extra_cols: read_extra_cols(r, 3, &extras)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

fn read_tag_maps(conn: &Connection, tables: &HashSet<String>) -> Result<Vec<TagMapRow>> {
    if !tables.contains("TagMap") {
        return Ok(Vec::new());
    }
    let cols = table_columns(conn, "TagMap")?;
    let extras = extra_columns_for(
        conn,
        "TagMap",
        &["TagMapId", "PlaylistItemId", "LocationId", "NoteId", "TagId", "Position"],
    )?;
    let sel_pl = if has_col(&cols, "PlaylistItemId") { "PlaylistItemId" } else { "NULL" };
    let sel_loc = if has_col(&cols, "LocationId") { "LocationId" } else { "NULL" };
    let sel_note = if has_col(&cols, "NoteId") { "NoteId" } else { "NULL" };
    let sel_pos = if has_col(&cols, "Position") { "COALESCE(Position, 0)" } else { "0" };
    let extra_sql = format_extra_select(&extras);

    let sql = format!(
        "SELECT TagMapId, {sel_pl}, {sel_loc}, {sel_note}, TagId, {sel_pos}{extra_sql} FROM TagMap ORDER BY TagId, {sel_pos}, TagMapId"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |r| {
        Ok(TagMapRow {
            tag_map_id: r.get(0)?,
            playlist_item_id: r.get(1)?,
            location_id: r.get(2)?,
            note_id: r.get(3)?,
            tag_id: r.get(4)?,
            position: r.get(5)?,
            extra_cols: read_extra_cols(r, 6, &extras)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

fn read_bookmarks(conn: &Connection, tables: &HashSet<String>) -> Result<Vec<BookmarkRow>> {
    if !tables.contains("Bookmark") {
        return Ok(Vec::new());
    }
    let cols = table_columns(conn, "Bookmark")?;
    let extras = extra_columns_for(
        conn,
        "Bookmark",
        &[
            "BookmarkId", "LocationId", "PublicationLocationId", "Slot",
            "Title", "Snippet", "BlockType", "BlockIdentifier",
        ],
    )?;
    let sel_bt = if has_col(&cols, "BlockType") { "COALESCE(BlockType, 0)" } else { "0" };
    let sel_bi = if has_col(&cols, "BlockIdentifier") { "BlockIdentifier" } else { "NULL" };
    let extra_sql = format_extra_select(&extras);
    let sql = format!(
        "SELECT BookmarkId, LocationId, PublicationLocationId, Slot, Title, Snippet, {sel_bt}, {sel_bi}{extra_sql} FROM Bookmark"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |r| {
        let mut bt: i64 = r.get(6)?;
        let mut bi: Option<i64> = r.get(7)?;
        if bt == 0 {
            bi = None;
        } else if bi.is_none() || !(1..=2).contains(&bt) {
            bt = 0;
            bi = None;
        }
        Ok(BookmarkRow {
            bookmark_id: r.get(0)?,
            location_id: r.get(1)?,
            publication_location_id: r.get(2)?,
            slot: r.get(3)?,
            title: r.get(4)?,
            snippet: r.get(5)?,
            block_type: bt,
            block_identifier: bi,
            extra_cols: read_extra_cols(r, 8, &extras)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

fn read_input_fields(conn: &Connection, tables: &HashSet<String>) -> Result<Vec<InputFieldRow>> {
    if !tables.contains("InputField") {
        return Ok(Vec::new());
    }
    let extras = extra_columns_for(conn, "InputField", &["LocationId", "TextTag", "Value"])?;
    let extra_sql = format_extra_select(&extras);
    let sql = format!("SELECT LocationId, TextTag, Value{extra_sql} FROM InputField");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |r| {
        Ok(InputFieldRow {
            location_id: r.get(0)?,
            text_tag: r.get(1)?,
            value: r.get(2)?,
            extra_cols: read_extra_cols(r, 3, &extras)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

fn read_independent_media(conn: &Connection, tables: &HashSet<String>) -> Result<Vec<IndependentMediaRow>> {
    if !tables.contains("IndependentMedia") {
        return Ok(Vec::new());
    }
    let extras = extra_columns_for(
        conn,
        "IndependentMedia",
        &["IndependentMediaId", "OriginalFilename", "FilePath", "MimeType", "Hash"],
    )?;
    let extra_sql = format_extra_select(&extras);
    let sql = format!(
        "SELECT IndependentMediaId, OriginalFilename, FilePath, MimeType, Hash{extra_sql} FROM IndependentMedia"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |r| {
        Ok(IndependentMediaRow {
            independent_media_id: r.get(0)?,
            original_filename: r.get(1)?,
            file_path: r.get(2)?,
            mime_type: r.get(3)?,
            hash: r.get(4)?,
            extra_cols: read_extra_cols(r, 5, &extras)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

fn read_playlist_accuracies(conn: &Connection, tables: &HashSet<String>) -> Result<Vec<PlaylistItemAccuracyRow>> {
    if !tables.contains("PlaylistItemAccuracy") {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare("SELECT PlaylistItemAccuracyId, Description FROM PlaylistItemAccuracy")?;
    let rows = stmt.query_map([], |r| {
        Ok(PlaylistItemAccuracyRow {
            id: r.get(0)?,
            description: r.get(1)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

fn read_playlist_items(conn: &Connection, tables: &HashSet<String>) -> Result<Vec<PlaylistItemRow>> {
    if !tables.contains("PlaylistItem") {
        return Ok(Vec::new());
    }
    let cols = table_columns(conn, "PlaylistItem")?;
    let extras = extra_columns_for(
        conn,
        "PlaylistItem",
        &[
            "PlaylistItemId", "Label", "StartTrimOffsetTicks", "EndTrimOffsetTicks",
            "Accuracy", "EndAction", "ThumbnailFilePath",
        ],
    )?;
    let sel_st = if has_col(&cols, "StartTrimOffsetTicks") { "StartTrimOffsetTicks" } else { "NULL" };
    let sel_et = if has_col(&cols, "EndTrimOffsetTicks") { "EndTrimOffsetTicks" } else { "NULL" };
    let sel_acc = if has_col(&cols, "Accuracy") { "COALESCE(Accuracy, 1)" } else { "1" };
    let sel_ea = if has_col(&cols, "EndAction") { "COALESCE(EndAction, 0)" } else { "0" };
    let sel_thumb = if has_col(&cols, "ThumbnailFilePath") { "ThumbnailFilePath" } else { "NULL" };
    let extra_sql = format_extra_select(&extras);

    let sql = format!(
        "SELECT PlaylistItemId, Label, {sel_st}, {sel_et}, {sel_acc}, {sel_ea}, {sel_thumb}{extra_sql} FROM PlaylistItem"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |r| {
        Ok(PlaylistItemRow {
            playlist_item_id: r.get(0)?,
            label: r.get(1)?,
            start_trim_offset_ticks: r.get(2)?,
            end_trim_offset_ticks: r.get(3)?,
            accuracy: r.get(4)?,
            end_action: r.get(5)?,
            thumbnail_file_path: r.get(6)?,
            extra_cols: read_extra_cols(r, 7, &extras)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

fn read_playlist_media_maps(
    conn: &Connection,
    tables: &HashSet<String>,
) -> Result<Vec<PlaylistItemIndependentMediaMapRow>> {
    if !tables.contains("PlaylistItemIndependentMediaMap") {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare(
        "SELECT PlaylistItemId, IndependentMediaId, DurationTicks FROM PlaylistItemIndependentMediaMap",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(PlaylistItemIndependentMediaMapRow {
            playlist_item_id: r.get(0)?,
            independent_media_id: r.get(1)?,
            duration_ticks: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

fn read_playlist_location_maps(
    conn: &Connection,
    tables: &HashSet<String>,
) -> Result<Vec<PlaylistItemLocationMapRow>> {
    if !tables.contains("PlaylistItemLocationMap") {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare(
        "SELECT PlaylistItemId, LocationId, MajorMultimediaType, BaseDurationTicks FROM PlaylistItemLocationMap",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(PlaylistItemLocationMapRow {
            playlist_item_id: r.get(0)?,
            location_id: r.get(1)?,
            major_multimedia_type: r.get(2)?,
            base_duration_ticks: r.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

fn read_playlist_markers(conn: &Connection, tables: &HashSet<String>) -> Result<Vec<PlaylistItemMarkerRow>> {
    if !tables.contains("PlaylistItemMarker") {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare(
        "SELECT PlaylistItemMarkerId, PlaylistItemId, Label, StartTimeTicks, DurationTicks, EndTransitionDurationTicks FROM PlaylistItemMarker",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(PlaylistItemMarkerRow {
            marker_id: r.get(0)?,
            playlist_item_id: r.get(1)?,
            label: r.get(2)?,
            start_time_ticks: r.get(3)?,
            duration_ticks: r.get(4)?,
            end_transition_duration_ticks: r.get(5)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

fn read_playlist_marker_verse_maps(
    conn: &Connection,
    tables: &HashSet<String>,
) -> Result<Vec<PlaylistItemMarkerBibleVerseMapRow>> {
    if !tables.contains("PlaylistItemMarkerBibleVerseMap") {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare("SELECT PlaylistItemMarkerId, VerseId FROM PlaylistItemMarkerBibleVerseMap")?;
    let rows = stmt.query_map([], |r| {
        Ok(PlaylistItemMarkerBibleVerseMapRow {
            marker_id: r.get(0)?,
            verse_id: r.get(1)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

fn read_playlist_marker_paragraph_maps(
    conn: &Connection,
    tables: &HashSet<String>,
) -> Result<Vec<PlaylistItemMarkerParagraphMapRow>> {
    if !tables.contains("PlaylistItemMarkerParagraphMap") {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare(
        "SELECT PlaylistItemMarkerId, MepsDocumentId, ParagraphIndex, MarkerIndexWithinParagraph FROM PlaylistItemMarkerParagraphMap",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(PlaylistItemMarkerParagraphMapRow {
            marker_id: r.get(0)?,
            meps_document_id: r.get(1)?,
            paragraph_index: r.get(2)?,
            marker_index_within_paragraph: r.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Captures any unknown future tables (not in KNOWN_TABLES) along with their columns,
/// foreign-key metadata, and rows.
fn read_extra_tables(conn: &Connection, tables: &HashSet<String>) -> Result<Vec<ExtraTableData>> {
    let known: HashSet<String> = KNOWN_TABLES.iter().map(|t| t.to_lowercase()).collect();
    let mut unknown: Vec<String> = tables
        .iter()
        .filter(|t| !known.contains(&t.to_lowercase()) && !t.starts_with("sqlite_"))
        .cloned()
        .collect();
    unknown.sort();

    let mut result = Vec::new();
    for tbl in unknown {
        let escaped = tbl.replace('"', "\"\"");

        // Column names in table order
        let mut col_stmt = conn.prepare(&format!("PRAGMA table_info(\"{escaped}\")"))?;
        let columns: Vec<String> = col_stmt
            .query_map([], |r| r.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if columns.is_empty() {
            continue;
        }

        // Foreign keys (for remapping IDs to known tables during merge)
        let mut fk_stmt = conn.prepare(&format!("PRAGMA foreign_key_list(\"{escaped}\")"))?;
        let foreign_keys: Vec<ForeignKeySpec> = fk_stmt
            .query_map([], |r| {
                Ok(ForeignKeySpec {
                    to_table: r.get::<_, String>(2)?,
                    from_col: r.get::<_, String>(3)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        let col_list: Vec<String> = columns
            .iter()
            .map(|c| format!("\"{}\"", c.replace('"', "\"\"")))
            .collect();
        let sql = format!("SELECT {} FROM \"{escaped}\"", col_list.join(", "));
        let mut stmt = conn.prepare(&sql)?;
        let n = columns.len();
        let rows: Vec<Vec<SqlVal>> = stmt
            .query_map([], |r| {
                let mut vals = Vec::with_capacity(n);
                for idx in 0..n {
                    let v: rusqlite::types::Value = r.get(idx)?;
                    vals.push(SqlVal::from_rusqlite(v));
                }
                Ok(vals)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        result.push(ExtraTableData {
            name: tbl,
            columns,
            foreign_keys,
            rows,
        });
    }
    Ok(result)
}

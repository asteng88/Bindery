//! Writer for exporting a unified `JwlArchive` as a valid `.jwlibrary` ZIP archive.
//! Emits canonical Schema v16 by default, or seamlessly adopts a higher future schema
//! (v17+) captured from an input backup, preserving extra columns and unknown tables.

use crate::jwl::model::*;
use crate::jwl::schema::{
    list_tables, table_columns, GRDB_MIGRATIONS, LATEST_SCHEMA_VERSION,
    SCHEMA_V16_TABLES_AND_INDEXES, SCHEMA_V16_TRIGGERS,
};
use anyhow::{Context, Result};
use rusqlite::{params, params_from_iter, Connection, Transaction};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::fs::File;
use std::io::Write;
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

fn apply_extra_cols_by_id(
    tx: &Transaction<'_>,
    table: &str,
    pk_col: &str,
    pk_val: i64,
    extra_cols: &BTreeMap<String, SqlVal>,
    existing_cols: &HashSet<String>,
) -> Result<()> {
    if extra_cols.is_empty() {
        return Ok(());
    }
    let mut set_parts = Vec::new();
    let mut vals: Vec<rusqlite::types::Value> = Vec::new();
    for (col, val) in extra_cols {
        if existing_cols.contains(&col.to_lowercase()) && !matches!(val, SqlVal::Null) {
            set_parts.push(format!("\"{}\" = ?", col.replace('"', "\"\"")));
            vals.push(val.to_rusqlite());
        }
    }
    if set_parts.is_empty() {
        return Ok(());
    }
    vals.push(rusqlite::types::Value::Integer(pk_val));
    let sql = format!(
        "UPDATE \"{}\" SET {} WHERE \"{}\" = ?",
        table.replace('"', "\"\""),
        set_parts.join(", "),
        pk_col.replace('"', "\"\"")
    );
    tx.execute(&sql, params_from_iter(vals))?;
    Ok(())
}

/// Writes a `JwlArchive` to `out_path` in either Schema v16 or an adopted future schema,
/// running SQLite integrity and foreign-key checks before packaging.
pub fn write_jwlibrary(archive: &JwlArchive, out_path: &Path) -> Result<String> {
    let tmp = tempfile::NamedTempFile::new()?;
    let tmp_path = tmp.path().to_path_buf();

    let target_schema_version = archive
        .adopted_schema
        .as_ref()
        .map(|s| s.schema_version)
        .unwrap_or(LATEST_SCHEMA_VERSION);

    {
        let mut conn = Connection::open(&tmp_path)
            .context("Failed to create temporary SQLite database")?;

        conn.execute_batch(
            "PRAGMA journal_mode = DELETE;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;",
        )?;

        // Create tables & indexes (either adopted future schema or canonical v16)
        if let Some(ref cap) = archive.adopted_schema {
            for (tname, ddl) in &cap.table_ddls {
                conn.execute_batch(ddl)
                    .with_context(|| format!("Failed to create adopted table '{tname}'"))?;
            }
            for idx_ddl in &cap.index_ddls {
                conn.execute_batch(idx_ddl)
                    .context("Failed to create adopted index")?;
            }
        } else {
            conn.execute_batch(SCHEMA_V16_TABLES_AND_INDEXES)
                .context("Failed to initialize Schema v16 tables and indexes")?;
        }

        let db_tables = list_tables(&conn)?;
        let loc_cols = table_columns(&conn, "Location")?;
        let um_cols = table_columns(&conn, "UserMark")?;
        let br_cols = table_columns(&conn, "BlockRange")?;
        let note_cols = table_columns(&conn, "Note")?;
        let tag_cols = table_columns(&conn, "Tag")?;
        let tm_cols = table_columns(&conn, "TagMap")?;
        let bm_cols = table_columns(&conn, "Bookmark")?;
        let media_cols = table_columns(&conn, "IndependentMedia")?;
        let pl_cols = table_columns(&conn, "PlaylistItem")?;

        let tx = conn.transaction()?;

        // Seed grdb_migrations
        if db_tables.contains("grdb_migrations") {
            let mut stmt = tx.prepare("INSERT INTO grdb_migrations (identifier) VALUES (?1)")?;
            if let Some(ref cap) = archive.adopted_schema {
                for m in &cap.grdb_migrations {
                    stmt.execute(params![m])?;
                }
            } else {
                for m in GRDB_MIGRATIONS {
                    stmt.execute(params![m])?;
                }
            }
        }

        // Seed LastModified BEFORE creating triggers
        if db_tables.contains("LastModified") {
            tx.execute(
                "INSERT INTO LastModified (LastModified) VALUES (?1)",
                params![archive.last_modified],
            )?;
        }

        // 1. Locations
        {
            let mut stmt = tx.prepare(
                "INSERT INTO Location (
                    LocationId, BookNumber, ChapterNumber, DocumentId, Track,
                    IssueTagNumber, KeySymbol, MepsLanguage, Type, Title, Specialty, Edition
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            )?;
            for loc in &archive.locations {
                stmt.execute(params![
                    loc.location_id,
                    loc.book_number,
                    loc.chapter_number,
                    loc.document_id,
                    loc.track,
                    loc.issue_tag_number,
                    loc.key_symbol,
                    loc.meps_language,
                    loc.location_type,
                    loc.title,
                    loc.specialty,
                    loc.edition,
                ])?;
                apply_extra_cols_by_id(&tx, "Location", "LocationId", loc.location_id, &loc.extra_cols, &loc_cols)?;
            }
        }

        // 2. IndependentMedia
        {
            let mut stmt = tx.prepare(
                "INSERT INTO IndependentMedia (
                    IndependentMediaId, OriginalFilename, FilePath, MimeType, Hash
                 ) VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            for m in &archive.independent_media {
                stmt.execute(params![
                    m.independent_media_id,
                    m.original_filename,
                    m.file_path,
                    m.mime_type,
                    m.hash,
                ])?;
                apply_extra_cols_by_id(
                    &tx,
                    "IndependentMedia",
                    "IndependentMediaId",
                    m.independent_media_id,
                    &m.extra_cols,
                    &media_cols,
                )?;
            }
        }

        // 3. UserMarks
        {
            let mut stmt = tx.prepare(
                "INSERT INTO UserMark (
                    UserMarkId, ColorIndex, LocationId, StyleIndex, UserMarkGuid, Version
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            for um in &archive.user_marks {
                stmt.execute(params![
                    um.user_mark_id,
                    um.color_index,
                    um.location_id,
                    um.style_index,
                    um.user_mark_guid,
                    um.version,
                ])?;
                apply_extra_cols_by_id(&tx, "UserMark", "UserMarkId", um.user_mark_id, &um.extra_cols, &um_cols)?;
            }
        }

        // 4. BlockRanges
        {
            let mut stmt = tx.prepare(
                "INSERT INTO BlockRange (
                    BlockRangeId, BlockType, Identifier, StartToken, EndToken, UserMarkId
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            for br in &archive.block_ranges {
                stmt.execute(params![
                    br.block_range_id,
                    br.block_type,
                    br.identifier,
                    br.start_token,
                    br.end_token,
                    br.user_mark_id,
                ])?;
                apply_extra_cols_by_id(
                    &tx,
                    "BlockRange",
                    "BlockRangeId",
                    br.block_range_id,
                    &br.extra_cols,
                    &br_cols,
                )?;
            }
        }

        // 5. Bookmarks
        {
            let mut stmt = tx.prepare(
                "INSERT INTO Bookmark (
                    BookmarkId, LocationId, PublicationLocationId, Slot, Title,
                    Snippet, BlockType, BlockIdentifier
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            )?;
            for bm in &archive.bookmarks {
                stmt.execute(params![
                    bm.bookmark_id,
                    bm.location_id,
                    bm.publication_location_id,
                    bm.slot,
                    bm.title,
                    bm.snippet,
                    bm.block_type,
                    bm.block_identifier,
                ])?;
                apply_extra_cols_by_id(&tx, "Bookmark", "BookmarkId", bm.bookmark_id, &bm.extra_cols, &bm_cols)?;
            }
        }

        // 6. InputFields
        {
            let mut stmt = tx.prepare(
                "INSERT INTO InputField (LocationId, TextTag, Value) VALUES (?1, ?2, ?3)",
            )?;
            for inf in &archive.input_fields {
                stmt.execute(params![inf.location_id, inf.text_tag, inf.value])?;
            }
        }

        // 7. Notes
        {
            let mut stmt = tx.prepare(
                "INSERT INTO Note (
                    NoteId, Guid, UserMarkId, LocationId, Title, Content,
                    LastModified, Created, BlockType, BlockIdentifier
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            )?;
            for n in &archive.notes {
                stmt.execute(params![
                    n.note_id,
                    n.guid,
                    n.user_mark_id,
                    n.location_id,
                    n.title,
                    n.content,
                    n.last_modified,
                    n.created,
                    n.block_type,
                    n.block_identifier,
                ])?;
                apply_extra_cols_by_id(&tx, "Note", "NoteId", n.note_id, &n.extra_cols, &note_cols)?;
            }
        }

        // 8. PlaylistItemAccuracy & PlaylistItems
        {
            let mut stmt = tx.prepare(
                "INSERT INTO PlaylistItemAccuracy (PlaylistItemAccuracyId, Description) VALUES (?1, ?2)",
            )?;
            for acc in &archive.playlist_accuracies {
                stmt.execute(params![acc.id, acc.description])?;
            }
        }
        {
            let mut stmt = tx.prepare(
                "INSERT INTO PlaylistItem (
                    PlaylistItemId, Label, StartTrimOffsetTicks, EndTrimOffsetTicks,
                    Accuracy, EndAction, ThumbnailFilePath
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?;
            for pl in &archive.playlist_items {
                stmt.execute(params![
                    pl.playlist_item_id,
                    pl.label,
                    pl.start_trim_offset_ticks,
                    pl.end_trim_offset_ticks,
                    pl.accuracy,
                    pl.end_action,
                    pl.thumbnail_file_path,
                ])?;
                apply_extra_cols_by_id(
                    &tx,
                    "PlaylistItem",
                    "PlaylistItemId",
                    pl.playlist_item_id,
                    &pl.extra_cols,
                    &pl_cols,
                )?;
            }
        }
        {
            let mut stmt = tx.prepare(
                "INSERT INTO PlaylistItemIndependentMediaMap (
                    PlaylistItemId, IndependentMediaId, DurationTicks
                 ) VALUES (?1, ?2, ?3)",
            )?;
            for pm in &archive.playlist_media_maps {
                stmt.execute(params![
                    pm.playlist_item_id,
                    pm.independent_media_id,
                    pm.duration_ticks,
                ])?;
            }
        }
        {
            let mut stmt = tx.prepare(
                "INSERT INTO PlaylistItemLocationMap (
                    PlaylistItemId, LocationId, MajorMultimediaType, BaseDurationTicks
                 ) VALUES (?1, ?2, ?3, ?4)",
            )?;
            for ploc in &archive.playlist_location_maps {
                stmt.execute(params![
                    ploc.playlist_item_id,
                    ploc.location_id,
                    ploc.major_multimedia_type,
                    ploc.base_duration_ticks,
                ])?;
            }
        }
        {
            let mut stmt = tx.prepare(
                "INSERT INTO PlaylistItemMarker (
                    PlaylistItemMarkerId, PlaylistItemId, Label, StartTimeTicks,
                    DurationTicks, EndTransitionDurationTicks
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            for mk in &archive.playlist_markers {
                stmt.execute(params![
                    mk.marker_id,
                    mk.playlist_item_id,
                    mk.label,
                    mk.start_time_ticks,
                    mk.duration_ticks,
                    mk.end_transition_duration_ticks,
                ])?;
            }
        }
        {
            let mut stmt = tx.prepare(
                "INSERT INTO PlaylistItemMarkerBibleVerseMap (PlaylistItemMarkerId, VerseId) VALUES (?1, ?2)",
            )?;
            for vm in &archive.playlist_marker_verse_maps {
                stmt.execute(params![vm.marker_id, vm.verse_id])?;
            }
        }
        {
            let mut stmt = tx.prepare(
                "INSERT INTO PlaylistItemMarkerParagraphMap (
                    PlaylistItemMarkerId, MepsDocumentId, ParagraphIndex, MarkerIndexWithinParagraph
                 ) VALUES (?1, ?2, ?3, ?4)",
            )?;
            for pm in &archive.playlist_marker_paragraph_maps {
                stmt.execute(params![
                    pm.marker_id,
                    pm.meps_document_id,
                    pm.paragraph_index,
                    pm.marker_index_within_paragraph,
                ])?;
            }
        }

        // 9. Tags & TagMaps
        {
            let mut stmt = tx.prepare("INSERT INTO Tag (TagId, Type, Name) VALUES (?1, ?2, ?3)")?;
            for t in &archive.tags {
                stmt.execute(params![t.tag_id, t.tag_type, t.name])?;
                apply_extra_cols_by_id(&tx, "Tag", "TagId", t.tag_id, &t.extra_cols, &tag_cols)?;
            }
        }
        {
            let mut stmt = tx.prepare(
                "INSERT INTO TagMap (
                    TagMapId, PlaylistItemId, LocationId, NoteId, TagId, Position
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            for tm in &archive.tag_maps {
                stmt.execute(params![
                    tm.tag_map_id,
                    tm.playlist_item_id,
                    tm.location_id,
                    tm.note_id,
                    tm.tag_id,
                    tm.position,
                ])?;
                apply_extra_cols_by_id(&tx, "TagMap", "TagMapId", tm.tag_map_id, &tm.extra_cols, &tm_cols)?;
            }
        }

        // 10. Unknown future tables (when adopting a schema > v16)
        for et in &archive.extra_tables {
            if !db_tables.contains(&et.name) || et.columns.is_empty() || et.rows.is_empty() {
                continue;
            }
            let col_names: Vec<String> = et
                .columns
                .iter()
                .map(|c| format!("\"{}\"", c.replace('"', "\"\"")))
                .collect();
            let placeholders: Vec<&str> = vec!["?"; et.columns.len()];
            let sql = format!(
                "INSERT OR IGNORE INTO \"{}\" ({}) VALUES ({})",
                et.name.replace('"', "\"\""),
                col_names.join(", "),
                placeholders.join(", ")
            );
            let mut stmt = tx.prepare(&sql)?;
            for row in &et.rows {
                let vals: Vec<rusqlite::types::Value> = row.iter().map(|v| v.to_rusqlite()).collect();
                stmt.execute(params_from_iter(vals))?;
            }
        }

        tx.commit()?;

        // Install triggers and set PRAGMA user_version
        if let Some(ref cap) = archive.adopted_schema {
            for trig_ddl in &cap.trigger_ddls {
                conn.execute_batch(trig_ddl)
                    .context("Failed to install adopted trigger")?;
            }
        } else {
            conn.execute_batch(SCHEMA_V16_TRIGGERS)
                .context("Failed to install Schema v16 triggers")?;
        }
        conn.execute_batch(&format!("PRAGMA user_version = {target_schema_version};"))?;

        // Run integrity & foreign key checks
        let integrity: String = conn.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        if integrity != "ok" {
            anyhow::bail!("SQLite integrity_check failed: {integrity}");
        }
        let mut fk_stmt = conn.prepare("PRAGMA foreign_key_check")?;
        let fk_violations: Vec<String> = fk_stmt
            .query_map([], |r| {
                let tbl: String = r.get(0)?;
                let rowid: i64 = r.get(1)?;
                let parent: String = r.get(2)?;
                Ok(format!("{tbl} row {rowid} -> {parent}"))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if !fk_violations.is_empty() {
            anyhow::bail!(
                "SQLite foreign_key_check failed ({} violations): {}",
                fk_violations.len(),
                fk_violations.join(", ")
            );
        }
    }

    // Read finalized SQLite bytes and compute SHA-256
    let db_bytes = std::fs::read(&tmp_path)?;
    let mut hasher = Sha256::new();
    hasher.update(&db_bytes);
    let db_hash = format!("{:x}", hasher.finalize());

    let out_file_name = out_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(&archive.file_name)
        .to_string();

    let mut manifest = archive.manifest.clone();
    manifest.name = out_file_name;
    manifest.version = 1;
    manifest.backup_type = 0;
    manifest.user_data_backup.database_name = "userData.db".to_string();
    manifest.user_data_backup.hash = db_hash.clone();
    manifest.user_data_backup.schema_version = target_schema_version;

    let manifest_json = serde_json::to_string_pretty(&manifest)?;

    // Package ZIP archive
    let out_file = File::create(out_path)
        .with_context(|| format!("Cannot create output file {}", out_path.display()))?;
    let mut zip = ZipWriter::new(out_file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    zip.start_file("manifest.json", options)?;
    zip.write_all(manifest_json.as_bytes())?;

    zip.start_file("userData.db", options)?;
    zip.write_all(&db_bytes)?;

    let mut blob_keys: Vec<&String> = archive.media_blobs.keys().collect();
    blob_keys.sort();
    for key in blob_keys {
        if let Some(bytes) = archive.media_blobs.get(key) {
            zip.start_file(key, options)?;
            zip.write_all(bytes)?;
        }
    }

    zip.finish()?;
    Ok(db_hash)
}

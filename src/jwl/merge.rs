//! Lossless, conflict-aware merge engine for combining 1..N JW Library backups
//! across different schema versions into a unified Schema v16 `JwlArchive`.

use crate::jwl::model::*;
use crate::jwl::schema::{DEFAULT_PLAYLIST_ACCURACIES, DEFAULT_THUMBNAIL_PNG, LATEST_SCHEMA_VERSION};
use chrono::{DateTime, Utc};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

/// Strategy for resolving conflicts when two backups modify the same entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictPolicy {
    /// Keep the version with the more recent timestamp (`LastModified` / archive date).
    NewestWins,
    /// Keep both versions when possible (creates a new GUID copy for conflicting notes,
    /// or assigns an open bookmark slot).
    KeepBoth,
    /// The backup higher in the user's input list wins.
    PriorityOrder,
}

impl ConflictPolicy {
    pub fn label(&self) -> &'static str {
        match self {
            ConflictPolicy::NewestWins => "Newest Wins",
            ConflictPolicy::KeepBoth => "Keep Both",
            ConflictPolicy::PriorityOrder => "List Order",
        }
    }

    pub fn description(&self) -> &'static str {
        match self {
            ConflictPolicy::NewestWins => "When a note or item differs, keep the most recently modified version.",
            ConflictPolicy::KeepBoth => "Preserve both versions of conflicting notes (saves the older copy with a device label).",
            ConflictPolicy::PriorityOrder => "Backups higher in your list take precedence over lower ones.",
        }
    }
}

/// User-configurable merge options.
#[derive(Debug, Clone)]
pub struct MergeOptions {
    pub conflict_policy: ConflictPolicy,
    pub include_notes: bool,
    pub include_highlights: bool,
    pub include_bookmarks: bool,
    pub include_tags: bool,
    pub include_playlists: bool,
    pub include_input_fields: bool,
    pub output_device_name: String,
}

impl Default for MergeOptions {
    fn default() -> Self {
        Self {
            conflict_policy: ConflictPolicy::NewestWins,
            include_notes: true,
            include_highlights: true,
            include_bookmarks: true,
            include_tags: true,
            include_playlists: true,
            include_input_fields: true,
            output_device_name: "Bindery".to_string(),
        }
    }
}

/// Record of a conflict encountered and resolved during merge.
#[derive(Debug, Clone)]
pub struct ConflictEvent {
    pub kind: String,
    pub identifier: String,
    pub resolution: String,
    pub detail: String,
}

/// Detailed report produced alongside a merged archive.
#[derive(Debug, Clone, Default)]
pub struct MergeReport {
    pub source_count: usize,
    pub target_schema_version: i32,
    pub adopted_future_schema: Option<String>,
    pub schema_upgrades: Vec<String>,
    pub conflicts: Vec<ConflictEvent>,
    pub warnings: Vec<String>,
    pub input_stats: ArchiveStats,
    pub output_stats: ArchiveStats,
    pub deduplicated_notes: usize,
    pub deduplicated_highlights: usize,
    pub deduplicated_locations: usize,
    pub deduplicated_tags: usize,
    pub deduplicated_bookmarks: usize,
}

/// Result of `merge_archives`.
#[derive(Debug, Clone)]
pub struct MergeResult {
    pub archive: JwlArchive,
    pub report: MergeReport,
}

fn parse_ts(s: &str) -> Option<DateTime<Utc>> {
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return Some(dt.with_timezone(&Utc));
    }
    if let Ok(nd) = chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        return nd.and_hms_opt(0, 0, 0).map(|ndt| ndt.and_utc());
    }
    None
}

fn is_newer(incoming: &str, existing: &str) -> bool {
    match (parse_ts(incoming), parse_ts(existing)) {
        (Some(a), Some(b)) => a > b,
        (Some(_), None) => true,
        (None, Some(_)) => false,
        (None, None) => incoming > existing,
    }
}

/// Merges 1 or more `JwlArchive` instances into a unified `JwlArchive`
/// targeting the highest schema version (`max(LATEST_SCHEMA_VERSION, max_input_schema)`).
pub fn merge_archives(archives: &[JwlArchive], opts: &MergeOptions) -> MergeResult {
    // Determine target schema: adopt the highest future schema if any input is > v16
    let mut adopted_schema: Option<CapturedSchema> = None;
    for a in archives {
        if let Some(ref cap) = a.adopted_schema {
            let replace = adopted_schema
                .as_ref()
                .map(|cur| cap.schema_version > cur.schema_version)
                .unwrap_or(true);
            if replace {
                adopted_schema = Some(cap.clone());
            }
        }
    }
    let target_schema_version = adopted_schema
        .as_ref()
        .map(|s| s.schema_version)
        .unwrap_or(LATEST_SCHEMA_VERSION);

    let mut report = MergeReport {
        source_count: archives.len(),
        target_schema_version,
        adopted_future_schema: adopted_schema.as_ref().map(|s| {
            format!(
                "Adopted future Schema v{} from {} (automatic forward-compatibility mode)",
                s.schema_version, s.source_device
            )
        }),
        ..Default::default()
    };

    for a in archives {
        let s = a.stats();
        report.input_stats.locations += s.locations;
        report.input_stats.notes += s.notes;
        report.input_stats.highlights += s.highlights;
        report.input_stats.block_ranges += s.block_ranges;
        report.input_stats.bookmarks += s.bookmarks;
        report.input_stats.tags += s.tags;
        report.input_stats.tag_maps += s.tag_maps;
        report.input_stats.input_fields += s.input_fields;
        report.input_stats.playlists += s.playlists;
        report.input_stats.media_files += s.media_files;
        report.input_stats.extra_tables += s.extra_tables;
        report.input_stats.extra_rows += s.extra_rows;

        let ver = a.effective_schema_version();
        if ver < target_schema_version {
            report.schema_upgrades.push(format!(
                "{} (schema v{} → v{})",
                a.file_name, ver, target_schema_version
            ));
        }
    }

    // Track archive-level timestamps for tie-breaking when row-level timestamps don't exist
    let archive_ts: Vec<String> = archives
        .iter()
        .map(|a| {
            if !a.last_modified.is_empty() {
                a.last_modified.clone()
            } else if !a.manifest.user_data_backup.last_modified_date.is_empty() {
                a.manifest.user_data_backup.last_modified_date.clone()
            } else {
                a.manifest.creation_date.clone()
            }
        })
        .collect();

    // -------------------------------------------------------------------------
    // 1. Locations
    // -------------------------------------------------------------------------
    #[derive(Hash, PartialEq, Eq)]
    struct LocFullKey(
        Option<i64>,
        Option<i64>,
        Option<i64>,
        Option<i64>,
        i64,
        Option<String>,
        Option<i64>,
        i64,
        String,
        String,
    );
    #[derive(Hash, PartialEq, Eq)]
    struct LocBookKey(i64, i64, String, i64, i64);
    #[derive(Hash, PartialEq, Eq)]
    struct LocMediaKey(String, i64, i64, i64, i64, i64, String, String);

    let mut merged_locations: Vec<LocationRow> = Vec::new();
    let mut loc_full_map: HashMap<LocFullKey, i64> = HashMap::new();
    let mut loc_book_map: HashMap<LocBookKey, i64> = HashMap::new();
    let mut loc_media_map: HashMap<LocMediaKey, i64> = HashMap::new();
    let mut loc_id_map: HashMap<(usize, i64), i64> = HashMap::new();

    for (a_idx, archive) in archives.iter().enumerate() {
        for loc in &archive.locations {
            let spec_norm = loc.specialty.clone().unwrap_or_default();
            let ed_norm = loc.edition.clone().unwrap_or_default();

            let full_key = LocFullKey(
                loc.book_number,
                loc.chapter_number,
                loc.document_id,
                loc.track,
                loc.issue_tag_number,
                loc.key_symbol.clone(),
                loc.meps_language,
                loc.location_type,
                spec_norm.clone(),
                ed_norm.clone(),
            );

            let book_key = match (loc.book_number, loc.chapter_number, &loc.key_symbol, loc.meps_language) {
                (Some(b), Some(c), Some(ks), Some(lang)) => Some(LocBookKey(b, c, ks.clone(), lang, loc.location_type)),
                _ => None,
            };

            let media_key = match (&loc.key_symbol, loc.meps_language, loc.document_id, loc.track) {
                (Some(ks), Some(lang), Some(doc), Some(tr)) => Some(LocMediaKey(
                    ks.clone(),
                    loc.issue_tag_number,
                    lang,
                    doc,
                    tr,
                    loc.location_type,
                    spec_norm.clone(),
                    ed_norm.clone(),
                )),
                _ => None,
            };

            let existing_id = loc_full_map
                .get(&full_key)
                .copied()
                .or_else(|| book_key.as_ref().and_then(|k| loc_book_map.get(k).copied()))
                .or_else(|| media_key.as_ref().and_then(|k| loc_media_map.get(k).copied()));

            if let Some(new_id) = existing_id {
                report.deduplicated_locations += 1;
                // Fill missing title & merge any non-null future columns
                if let Some(existing_row) = merged_locations.get_mut((new_id - 1) as usize) {
                    if existing_row.title.as_deref().unwrap_or("").is_empty()
                        && !loc.title.as_deref().unwrap_or("").is_empty()
                    {
                        existing_row.title = loc.title.clone();
                    }
                    for (k, v) in &loc.extra_cols {
                        if !matches!(v, SqlVal::Null) {
                            existing_row.extra_cols.entry(k.clone()).or_insert_with(|| v.clone());
                        }
                    }
                }
                loc_id_map.insert((a_idx, loc.location_id), new_id);
            } else {
                let new_id = (merged_locations.len() + 1) as i64;
                let mut row = loc.clone();
                row.location_id = new_id;
                merged_locations.push(row);
                loc_full_map.insert(full_key, new_id);
                if let Some(bk) = book_key {
                    loc_book_map.insert(bk, new_id);
                }
                if let Some(mk) = media_key {
                    loc_media_map.insert(mk, new_id);
                }
                loc_id_map.insert((a_idx, loc.location_id), new_id);
            }
        }
    }

    // -------------------------------------------------------------------------
    // 2. IndependentMedia + binary blobs
    // -------------------------------------------------------------------------
    let mut merged_media: Vec<IndependentMediaRow> = Vec::new();
    let mut media_by_hash: HashMap<String, (i64, String)> = HashMap::new();
    let mut used_file_paths: HashSet<String> = HashSet::new();
    let mut media_id_map: HashMap<(usize, i64), i64> = HashMap::new();
    let mut media_path_map: HashMap<(usize, String), String> = HashMap::new();
    let mut merged_blobs: HashMap<String, Vec<u8>> = HashMap::new();

    // Ensure default_thumbnail.png is preserved from an archive or embedded fallback
    let mut default_thumb: Option<Vec<u8>> = None;
    for archive in archives {
        if let Some(bytes) = archive.media_blobs.get("default_thumbnail.png") {
            default_thumb = Some(bytes.clone());
            break;
        }
    }
    merged_blobs.insert(
        "default_thumbnail.png".to_string(),
        default_thumb.unwrap_or_else(|| DEFAULT_THUMBNAIL_PNG.to_vec()),
    );

    if opts.include_playlists {
        for (a_idx, archive) in archives.iter().enumerate() {
            for m in &archive.independent_media {
                if let Some((existing_id, existing_path)) = media_by_hash.get(&m.hash).cloned() {
                    media_id_map.insert((a_idx, m.independent_media_id), existing_id);
                    media_path_map.insert((a_idx, m.file_path.clone()), existing_path.clone());
                    if !merged_blobs.contains_key(&existing_path) {
                        if let Some(blob) = archive.media_blobs.get(&m.file_path) {
                            merged_blobs.insert(existing_path, blob.clone());
                        }
                    }
                } else {
                    let new_id = (merged_media.len() + 1) as i64;
                    let mut final_path = m.file_path.clone();
                    if used_file_paths.contains(&final_path) {
                        final_path = format!("{}_{}", Uuid::new_v4(), final_path);
                    }
                    used_file_paths.insert(final_path.clone());
                    if let Some(blob) = archive.media_blobs.get(&m.file_path) {
                        merged_blobs.insert(final_path.clone(), blob.clone());
                    }
                    merged_media.push(IndependentMediaRow {
                        independent_media_id: new_id,
                        original_filename: m.original_filename.clone(),
                        file_path: final_path.clone(),
                        mime_type: m.mime_type.clone(),
                        hash: m.hash.clone(),
                        extra_cols: m.extra_cols.clone(),
                    });
                    media_by_hash.insert(m.hash.clone(), (new_id, final_path.clone()));
                    media_id_map.insert((a_idx, m.independent_media_id), new_id);
                    media_path_map.insert((a_idx, m.file_path.clone()), final_path);
                }
            }
        }
    }

    // -------------------------------------------------------------------------
    // 3. UserMarks (Highlights) & BlockRanges
    // -------------------------------------------------------------------------
    let mut merged_user_marks: Vec<UserMarkRow> = Vec::new();
    let mut um_guid_map: HashMap<String, (i64, usize)> = HashMap::new(); // guid_lower -> (new_id, owner_archive_idx)
    let mut um_id_map: HashMap<(usize, i64), i64> = HashMap::new();

    if opts.include_highlights || opts.include_notes {
        for (a_idx, archive) in archives.iter().enumerate() {
            for um in &archive.user_marks {
                let Some(&new_loc_id) = loc_id_map.get(&(a_idx, um.location_id)) else {
                    continue;
                };
                let key = um.user_mark_guid.to_lowercase();
                if let Some(&(existing_id, owner_idx)) = um_guid_map.get(&key) {
                    report.deduplicated_highlights += 1;
                    let existing = &mut merged_user_marks[(existing_id - 1) as usize];
                    if existing.color_index != um.color_index || existing.style_index != um.style_index {
                        let replace = match opts.conflict_policy {
                            ConflictPolicy::NewestWins => is_newer(&archive_ts[a_idx], &archive_ts[owner_idx]),
                            ConflictPolicy::PriorityOrder => false,
                            ConflictPolicy::KeepBoth => is_newer(&archive_ts[a_idx], &archive_ts[owner_idx]),
                        };
                        if replace {
                            existing.color_index = um.color_index;
                            existing.style_index = um.style_index;
                            existing.version = um.version.max(existing.version);
                            um_guid_map.insert(key, (existing_id, a_idx));
                        }
                    }
                    um_id_map.insert((a_idx, um.user_mark_id), existing_id);
                } else {
                    let new_id = (merged_user_marks.len() + 1) as i64;
                    merged_user_marks.push(UserMarkRow {
                        user_mark_id: new_id,
                        color_index: um.color_index,
                        location_id: new_loc_id,
                        style_index: um.style_index,
                        user_mark_guid: um.user_mark_guid.clone(),
                        version: um.version,
                        extra_cols: um.extra_cols.clone(),
                    });
                    um_guid_map.insert(key, (new_id, a_idx));
                    um_id_map.insert((a_idx, um.user_mark_id), new_id);
                }
            }
        }
    }

    let mut merged_block_ranges: Vec<BlockRangeRow> = Vec::new();
    let mut br_seen: HashSet<(i64, i64, i64, Option<i64>, Option<i64>)> = HashSet::new();

    if opts.include_highlights {
        for (a_idx, archive) in archives.iter().enumerate() {
            for br in &archive.block_ranges {
                let Some(&new_um_id) = um_id_map.get(&(a_idx, br.user_mark_id)) else {
                    continue;
                };
                if !(1..=2).contains(&br.block_type) {
                    continue;
                }
                let sig = (new_um_id, br.block_type, br.identifier, br.start_token, br.end_token);
                if br_seen.insert(sig) {
                    let new_id = (merged_block_ranges.len() + 1) as i64;
                    merged_block_ranges.push(BlockRangeRow {
                        block_range_id: new_id,
                        block_type: br.block_type,
                        identifier: br.identifier,
                        start_token: br.start_token,
                        end_token: br.end_token,
                        user_mark_id: new_um_id,
                        extra_cols: br.extra_cols.clone(),
                    });
                }
            }
        }
    }

    // -------------------------------------------------------------------------
    // 4. Notes
    // -------------------------------------------------------------------------
    let mut merged_notes: Vec<NoteRow> = Vec::new();
    let mut note_guid_map: HashMap<String, (i64, usize)> = HashMap::new(); // guid_lower -> (new_id, owner_archive_idx)
    let mut note_id_map: HashMap<(usize, i64), i64> = HashMap::new();

    if opts.include_notes {
        for (a_idx, archive) in archives.iter().enumerate() {
            for note in &archive.notes {
                let new_loc = note.location_id.and_then(|id| loc_id_map.get(&(a_idx, id)).copied());
                let new_um = note.user_mark_id.and_then(|id| um_id_map.get(&(a_idx, id)).copied());
                let key = note.guid.to_lowercase();

                if let Some(&(existing_id, owner_idx)) = note_guid_map.get(&key) {
                    let existing = &merged_notes[(existing_id - 1) as usize];
                    let same_body = existing.title == note.title && existing.content == note.content;
                    if same_body {
                        report.deduplicated_notes += 1;
                        // Keep the latest timestamp and merge any non-null future columns
                        let existing_mut = &mut merged_notes[(existing_id - 1) as usize];
                        if is_newer(&note.last_modified, &existing_mut.last_modified) {
                            existing_mut.last_modified = note.last_modified.clone();
                        }
                        for (k, v) in &note.extra_cols {
                            if !matches!(v, SqlVal::Null) {
                                existing_mut.extra_cols.entry(k.clone()).or_insert_with(|| v.clone());
                            }
                        }
                        note_id_map.insert((a_idx, note.note_id), existing_id);
                    } else {
                        let title_preview = note
                            .title
                            .as_deref()
                            .filter(|s| !s.is_empty())
                            .or(existing.title.as_deref())
                            .unwrap_or("(Untitled Note)")
                            .to_string();

                        match opts.conflict_policy {
                            ConflictPolicy::NewestWins => {
                                let incoming_wins = is_newer(&note.last_modified, &existing.last_modified);
                                if incoming_wins {
                                    let row = &mut merged_notes[(existing_id - 1) as usize];
                                    row.title = note.title.clone();
                                    row.content = note.content.clone();
                                    row.last_modified = note.last_modified.clone();
                                    row.user_mark_id = new_um.or(row.user_mark_id);
                                    row.location_id = new_loc.or(row.location_id);
                                    for (k, v) in &note.extra_cols {
                                        row.extra_cols.insert(k.clone(), v.clone());
                                    }
                                    note_guid_map.insert(key, (existing_id, a_idx));
                                }
                                report.conflicts.push(ConflictEvent {
                                    kind: "Note".to_string(),
                                    identifier: title_preview,
                                    resolution: format!(
                                        "Kept version from {}",
                                        if incoming_wins {
                                            archive.display_device()
                                        } else {
                                            archives[owner_idx].display_device()
                                        }
                                    ),
                                    detail: format!(
                                        "GUID {} differed between {} and {}",
                                        note.guid,
                                        archives[owner_idx].display_device(),
                                        archive.display_device()
                                    ),
                                });
                                note_id_map.insert((a_idx, note.note_id), existing_id);
                            }
                            ConflictPolicy::PriorityOrder => {
                                report.conflicts.push(ConflictEvent {
                                    kind: "Note".to_string(),
                                    identifier: title_preview,
                                    resolution: format!("Kept higher-priority backup ({})", archives[owner_idx].display_device()),
                                    detail: format!("GUID {} skipped from {}", note.guid, archive.display_device()),
                                });
                                note_id_map.insert((a_idx, note.note_id), existing_id);
                            }
                            ConflictPolicy::KeepBoth => {
                                let copy_id = (merged_notes.len() + 1) as i64;
                                let copy_guid = Uuid::new_v4().to_string();
                                let dev = archive.display_device();
                                let base_title = note.title.as_deref().unwrap_or("Untitled");
                                let new_title = format!("{base_title} ({dev} copy)");
                                merged_notes.push(NoteRow {
                                    note_id: copy_id,
                                    guid: copy_guid,
                                    user_mark_id: new_um,
                                    location_id: new_loc,
                                    title: Some(new_title),
                                    content: note.content.clone(),
                                    last_modified: note.last_modified.clone(),
                                    created: note.created.clone(),
                                    block_type: note.block_type,
                                    block_identifier: note.block_identifier,
                                    extra_cols: note.extra_cols.clone(),
                                });
                                report.conflicts.push(ConflictEvent {
                                    kind: "Note".to_string(),
                                    identifier: title_preview,
                                    resolution: "Kept both versions".to_string(),
                                    detail: format!("Created copy from {} with new GUID", dev),
                                });
                                note_id_map.insert((a_idx, note.note_id), copy_id);
                            }
                        }
                    }
                } else {
                    let new_id = (merged_notes.len() + 1) as i64;
                    merged_notes.push(NoteRow {
                        note_id: new_id,
                        guid: note.guid.clone(),
                        user_mark_id: new_um,
                        location_id: new_loc,
                        title: note.title.clone(),
                        content: note.content.clone(),
                        last_modified: note.last_modified.clone(),
                        created: note.created.clone(),
                        block_type: note.block_type,
                        block_identifier: note.block_identifier,
                        extra_cols: note.extra_cols.clone(),
                    });
                    note_guid_map.insert(key, (new_id, a_idx));
                    note_id_map.insert((a_idx, note.note_id), new_id);
                }
            }
        }
    }

    // -------------------------------------------------------------------------
    // 5. Bookmarks
    // -------------------------------------------------------------------------
    let mut merged_bookmarks: Vec<BookmarkRow> = Vec::new();
    let mut bm_slot_map: HashMap<(i64, i64), (usize, usize)> = HashMap::new(); // (pub_loc_id, slot) -> (vec_idx, owner_archive_idx)

    if opts.include_bookmarks {
        for (a_idx, archive) in archives.iter().enumerate() {
            for bm in &archive.bookmarks {
                let (Some(&new_loc), Some(&new_pub_loc)) = (
                    loc_id_map.get(&(a_idx, bm.location_id)),
                    loc_id_map.get(&(a_idx, bm.publication_location_id)),
                ) else {
                    continue;
                };

                if let Some(&(vec_idx, owner_idx)) = bm_slot_map.get(&(new_pub_loc, bm.slot)) {
                    let existing = &merged_bookmarks[vec_idx];
                    if existing.location_id == new_loc
                        && existing.title == bm.title
                        && existing.block_type == bm.block_type
                        && existing.block_identifier == bm.block_identifier
                    {
                        report.deduplicated_bookmarks += 1;
                    } else {
                        match opts.conflict_policy {
                            ConflictPolicy::KeepBoth => {
                                // Try to find a free slot 0..10
                                if let Some(free_slot) = (0..10).find(|s| !bm_slot_map.contains_key(&(new_pub_loc, *s))) {
                                    let new_id = (merged_bookmarks.len() + 1) as i64;
                                    let idx = merged_bookmarks.len();
                                    merged_bookmarks.push(BookmarkRow {
                                        bookmark_id: new_id,
                                        location_id: new_loc,
                                        publication_location_id: new_pub_loc,
                                        slot: free_slot,
                                        title: bm.title.clone(),
                                        snippet: bm.snippet.clone(),
                                        block_type: bm.block_type,
                                        block_identifier: bm.block_identifier,
                                        extra_cols: bm.extra_cols.clone(),
                                    });
                                    bm_slot_map.insert((new_pub_loc, free_slot), (idx, a_idx));
                                    report.conflicts.push(ConflictEvent {
                                        kind: "Bookmark".to_string(),
                                        identifier: bm.title.clone(),
                                        resolution: format!("Moved to free slot {}", free_slot),
                                        detail: format!("Slot {} was occupied by '{}'", bm.slot, merged_bookmarks[vec_idx].title),
                                    });
                                }
                            }
                            ConflictPolicy::NewestWins => {
                                if is_newer(&archive_ts[a_idx], &archive_ts[owner_idx]) {
                                    let existing_mut = &mut merged_bookmarks[vec_idx];
                                    existing_mut.location_id = new_loc;
                                    existing_mut.title = bm.title.clone();
                                    existing_mut.snippet = bm.snippet.clone();
                                    existing_mut.block_type = bm.block_type;
                                    existing_mut.block_identifier = bm.block_identifier;
                                    bm_slot_map.insert((new_pub_loc, bm.slot), (vec_idx, a_idx));
                                }
                            }
                            ConflictPolicy::PriorityOrder => {}
                        }
                    }
                } else {
                    let new_id = (merged_bookmarks.len() + 1) as i64;
                    let idx = merged_bookmarks.len();
                    merged_bookmarks.push(BookmarkRow {
                        bookmark_id: new_id,
                        location_id: new_loc,
                        publication_location_id: new_pub_loc,
                        slot: bm.slot,
                        title: bm.title.clone(),
                        snippet: bm.snippet.clone(),
                        block_type: bm.block_type,
                        block_identifier: bm.block_identifier,
                        extra_cols: bm.extra_cols.clone(),
                    });
                    bm_slot_map.insert((new_pub_loc, bm.slot), (idx, a_idx));
                }
            }
        }
    }

    // -------------------------------------------------------------------------
    // 6. InputFields
    // -------------------------------------------------------------------------
    let mut merged_input_fields: Vec<InputFieldRow> = Vec::new();
    let mut if_map: HashMap<(i64, String), (usize, usize)> = HashMap::new();

    if opts.include_input_fields {
        for (a_idx, archive) in archives.iter().enumerate() {
            for inf in &archive.input_fields {
                let Some(&new_loc) = loc_id_map.get(&(a_idx, inf.location_id)) else {
                    continue;
                };
                let key = (new_loc, inf.text_tag.clone());
                if let Some(&(vec_idx, owner_idx)) = if_map.get(&key) {
                    if merged_input_fields[vec_idx].value != inf.value {
                        let replace = match opts.conflict_policy {
                            ConflictPolicy::NewestWins | ConflictPolicy::KeepBoth => {
                                (merged_input_fields[vec_idx].value.is_empty() && !inf.value.is_empty())
                                    || is_newer(&archive_ts[a_idx], &archive_ts[owner_idx])
                            }
                            ConflictPolicy::PriorityOrder => false,
                        };
                        if replace {
                            merged_input_fields[vec_idx].value = inf.value.clone();
                            if_map.insert(key, (vec_idx, a_idx));
                        }
                    }
                } else {
                    let idx = merged_input_fields.len();
                    merged_input_fields.push(InputFieldRow {
                        location_id: new_loc,
                        text_tag: inf.text_tag.clone(),
                        value: inf.value.clone(),
                        extra_cols: inf.extra_cols.clone(),
                    });
                    if_map.insert(key, (idx, a_idx));
                }
            }
        }
    }

    // -------------------------------------------------------------------------
    // 7. Playlists, Maps & Markers
    // -------------------------------------------------------------------------
    let mut merged_accuracies: Vec<PlaylistItemAccuracyRow> = DEFAULT_PLAYLIST_ACCURACIES
        .iter()
        .map(|(id, desc)| PlaylistItemAccuracyRow {
            id: *id,
            description: (*desc).to_string(),
        })
        .collect();
    let mut acc_ids: HashSet<i64> = merged_accuracies.iter().map(|a| a.id).collect();
    for archive in archives {
        for acc in &archive.playlist_accuracies {
            if acc_ids.insert(acc.id) {
                merged_accuracies.push(acc.clone());
            }
        }
    }

    let mut merged_playlists: Vec<PlaylistItemRow> = Vec::new();
    let mut merged_pl_media_maps: Vec<PlaylistItemIndependentMediaMapRow> = Vec::new();
    let mut merged_pl_loc_maps: Vec<PlaylistItemLocationMapRow> = Vec::new();
    let mut merged_pl_markers: Vec<PlaylistItemMarkerRow> = Vec::new();
    let mut merged_pl_verse_maps: Vec<PlaylistItemMarkerBibleVerseMapRow> = Vec::new();
    let mut merged_pl_para_maps: Vec<PlaylistItemMarkerParagraphMapRow> = Vec::new();

    let mut pl_id_map: HashMap<(usize, i64), i64> = HashMap::new();
    let mut pl_sig_map: HashMap<(String, Option<i64>, Option<i64>, i64, i64, Option<String>), i64> = HashMap::new();
    let mut pl_media_seen: HashSet<(i64, i64)> = HashSet::new();
    let mut pl_loc_seen: HashSet<(i64, i64)> = HashSet::new();
    let mut marker_id_map: HashMap<(usize, i64), i64> = HashMap::new();
    let mut marker_seen: HashSet<(i64, i64)> = HashSet::new();
    let mut verse_map_seen: HashSet<(i64, i64)> = HashSet::new();
    let mut para_map_seen: HashSet<(i64, i64, i64, i64)> = HashSet::new();

    if opts.include_playlists {
        for (a_idx, archive) in archives.iter().enumerate() {
            for pl in &archive.playlist_items {
                let mapped_thumb = pl.thumbnail_file_path.as_ref().and_then(|tp| {
                    media_path_map.get(&(a_idx, tp.clone())).cloned()
                });
                let accuracy = if acc_ids.contains(&pl.accuracy) { pl.accuracy } else { 1 };
                let end_action = if (0..=3).contains(&pl.end_action) { pl.end_action } else { 0 };
                let label = if pl.label.is_empty() {
                    "Untitled Item".to_string()
                } else {
                    pl.label.clone()
                };

                let sig = (
                    label.clone(),
                    pl.start_trim_offset_ticks,
                    pl.end_trim_offset_ticks,
                    accuracy,
                    end_action,
                    mapped_thumb.clone(),
                );

                if let Some(&existing_id) = pl_sig_map.get(&sig) {
                    pl_id_map.insert((a_idx, pl.playlist_item_id), existing_id);
                } else {
                    let new_id = (merged_playlists.len() + 1) as i64;
                    merged_playlists.push(PlaylistItemRow {
                        playlist_item_id: new_id,
                        label,
                        start_trim_offset_ticks: pl.start_trim_offset_ticks,
                        end_trim_offset_ticks: pl.end_trim_offset_ticks,
                        accuracy,
                        end_action,
                        thumbnail_file_path: mapped_thumb,
                        extra_cols: pl.extra_cols.clone(),
                    });
                    pl_sig_map.insert(sig, new_id);
                    pl_id_map.insert((a_idx, pl.playlist_item_id), new_id);
                }
            }

            for pm in &archive.playlist_media_maps {
                if let (Some(&new_pl), Some(&new_m)) = (
                    pl_id_map.get(&(a_idx, pm.playlist_item_id)),
                    media_id_map.get(&(a_idx, pm.independent_media_id)),
                ) {
                    if pl_media_seen.insert((new_pl, new_m)) {
                        merged_pl_media_maps.push(PlaylistItemIndependentMediaMapRow {
                            playlist_item_id: new_pl,
                            independent_media_id: new_m,
                            duration_ticks: pm.duration_ticks,
                        });
                    }
                }
            }

            for ploc in &archive.playlist_location_maps {
                if let (Some(&new_pl), Some(&new_loc)) = (
                    pl_id_map.get(&(a_idx, ploc.playlist_item_id)),
                    loc_id_map.get(&(a_idx, ploc.location_id)),
                ) {
                    if pl_loc_seen.insert((new_pl, new_loc)) {
                        merged_pl_loc_maps.push(PlaylistItemLocationMapRow {
                            playlist_item_id: new_pl,
                            location_id: new_loc,
                            major_multimedia_type: ploc.major_multimedia_type,
                            base_duration_ticks: ploc.base_duration_ticks,
                        });
                    }
                }
            }

            for mk in &archive.playlist_markers {
                let Some(&new_pl) = pl_id_map.get(&(a_idx, mk.playlist_item_id)) else {
                    continue;
                };
                if marker_seen.insert((new_pl, mk.start_time_ticks)) {
                    let new_id = (merged_pl_markers.len() + 1) as i64;
                    merged_pl_markers.push(PlaylistItemMarkerRow {
                        marker_id: new_id,
                        playlist_item_id: new_pl,
                        label: mk.label.clone(),
                        start_time_ticks: mk.start_time_ticks,
                        duration_ticks: mk.duration_ticks,
                        end_transition_duration_ticks: mk.end_transition_duration_ticks,
                    });
                    marker_id_map.insert((a_idx, mk.marker_id), new_id);
                }
            }

            for vm in &archive.playlist_marker_verse_maps {
                if let Some(&new_mk) = marker_id_map.get(&(a_idx, vm.marker_id)) {
                    if verse_map_seen.insert((new_mk, vm.verse_id)) {
                        merged_pl_verse_maps.push(PlaylistItemMarkerBibleVerseMapRow {
                            marker_id: new_mk,
                            verse_id: vm.verse_id,
                        });
                    }
                }
            }

            for pm in &archive.playlist_marker_paragraph_maps {
                if let Some(&new_mk) = marker_id_map.get(&(a_idx, pm.marker_id)) {
                    let key = (new_mk, pm.meps_document_id, pm.paragraph_index, pm.marker_index_within_paragraph);
                    if para_map_seen.insert(key) {
                        merged_pl_para_maps.push(PlaylistItemMarkerParagraphMapRow {
                            marker_id: new_mk,
                            meps_document_id: pm.meps_document_id,
                            paragraph_index: pm.paragraph_index,
                            marker_index_within_paragraph: pm.marker_index_within_paragraph,
                        });
                    }
                }
            }
        }
    }

    // -------------------------------------------------------------------------
    // 8. Tags & TagMaps (with sequential Position re-compaction per TagId)
    // -------------------------------------------------------------------------
    let mut merged_tags: Vec<TagRow> = Vec::new();
    let mut tag_key_map: HashMap<(i64, String), i64> = HashMap::new();
    let mut tag_id_map: HashMap<(usize, i64), i64> = HashMap::new();

    if opts.include_tags {
        for (a_idx, archive) in archives.iter().enumerate() {
            for tag in &archive.tags {
                if tag.name.is_empty() || !(0..=2).contains(&tag.tag_type) {
                    continue;
                }
                let key = (tag.tag_type, tag.name.clone());
                if let Some(&existing_id) = tag_key_map.get(&key) {
                    report.deduplicated_tags += 1;
                    tag_id_map.insert((a_idx, tag.tag_id), existing_id);
                } else {
                    let new_id = (merged_tags.len() + 1) as i64;
                    merged_tags.push(TagRow {
                        tag_id: new_id,
                        tag_type: tag.tag_type,
                        name: tag.name.clone(),
                        extra_cols: tag.extra_cols.clone(),
                    });
                    tag_key_map.insert(key, new_id);
                    tag_id_map.insert((a_idx, tag.tag_id), new_id);
                }
            }
        }
    }

    let mut merged_tag_maps: Vec<TagMapRow> = Vec::new();
    let mut tag_note_seen: HashSet<(i64, i64)> = HashSet::new();
    let mut tag_loc_seen: HashSet<(i64, i64)> = HashSet::new();
    let mut tag_pl_seen: HashSet<(i64, i64)> = HashSet::new();
    let mut next_pos_for_tag: HashMap<i64, i64> = HashMap::new();

    if opts.include_tags {
        for (a_idx, archive) in archives.iter().enumerate() {
            for tm in &archive.tag_maps {
                let Some(&new_tag_id) = tag_id_map.get(&(a_idx, tm.tag_id)) else {
                    continue;
                };

                let (new_pl, new_loc, new_note) = if let Some(nid) = tm.note_id {
                    let Some(&mapped) = note_id_map.get(&(a_idx, nid)) else { continue };
                    if !tag_note_seen.insert((new_tag_id, mapped)) {
                        continue;
                    }
                    (None, None, Some(mapped))
                } else if let Some(lid) = tm.location_id {
                    let Some(&mapped) = loc_id_map.get(&(a_idx, lid)) else { continue };
                    if !tag_loc_seen.insert((new_tag_id, mapped)) {
                        continue;
                    }
                    (None, Some(mapped), None)
                } else if let Some(pid) = tm.playlist_item_id {
                    let Some(&mapped) = pl_id_map.get(&(a_idx, pid)) else { continue };
                    if !tag_pl_seen.insert((new_tag_id, mapped)) {
                        continue;
                    }
                    (Some(mapped), None, None)
                } else {
                    continue;
                };

                let pos = next_pos_for_tag.entry(new_tag_id).or_insert(0);
                let assigned_pos = *pos;
                *pos += 1;

                let new_id = (merged_tag_maps.len() + 1) as i64;
                merged_tag_maps.push(TagMapRow {
                    tag_map_id: new_id,
                    playlist_item_id: new_pl,
                    location_id: new_loc,
                    note_id: new_note,
                    tag_id: new_tag_id,
                    position: assigned_pos,
                    extra_cols: tm.extra_cols.clone(),
                });
            }
        }
    }

    // -------------------------------------------------------------------------
    // 8b. Unknown Future Tables (schema > v16 forward compatibility)
    // -------------------------------------------------------------------------
    let mut merged_extra_tables: Vec<ExtraTableData> = Vec::new();
    let mut extra_table_idx: HashMap<String, usize> = HashMap::new();
    let mut extra_table_seen: HashMap<String, HashSet<String>> = HashMap::new();

    if adopted_schema.is_some() {
        for (a_idx, archive) in archives.iter().enumerate() {
            // Preserve any extra non-IndependentMedia blobs from future archives
            for (bkey, bval) in &archive.media_blobs {
                merged_blobs.entry(bkey.clone()).or_insert_with(|| bval.clone());
            }

            for tbl in &archive.extra_tables {
                let t_idx = if let Some(&idx) = extra_table_idx.get(&tbl.name) {
                    idx
                } else {
                    let idx = merged_extra_tables.len();
                    merged_extra_tables.push(ExtraTableData {
                        name: tbl.name.clone(),
                        columns: tbl.columns.clone(),
                        foreign_keys: tbl.foreign_keys.clone(),
                        rows: Vec::new(),
                    });
                    extra_table_idx.insert(tbl.name.clone(), idx);
                    idx
                };

                let target_tbl = &mut merged_extra_tables[t_idx];
                let seen = extra_table_seen.entry(tbl.name.clone()).or_default();

                // Check if column 0 looks like a synthetic integer PK (e.g. "<Table>Id")
                let first_is_pk_id = tbl
                    .columns
                    .first()
                    .map(|c| c.eq_ignore_ascii_case(&format!("{}Id", tbl.name)) || c.eq_ignore_ascii_case("Id"))
                    .unwrap_or(false);

                for row in &tbl.rows {
                    let mut remapped = row.clone();
                    let mut fk_ok = true;

                    for fk in &tbl.foreign_keys {
                        if let Some(col_i) = tbl.columns.iter().position(|c| c.eq_ignore_ascii_case(&fk.from_col)) {
                            if let SqlVal::Integer(old_id) = remapped[col_i] {
                                let mapped = match fk.to_table.to_lowercase().as_str() {
                                    "location" => loc_id_map.get(&(a_idx, old_id)).copied(),
                                    "usermark" => um_id_map.get(&(a_idx, old_id)).copied(),
                                    "note" => note_id_map.get(&(a_idx, old_id)).copied(),
                                    "tag" => tag_id_map.get(&(a_idx, old_id)).copied(),
                                    "playlistitem" => pl_id_map.get(&(a_idx, old_id)).copied(),
                                    "independentmedia" => media_id_map.get(&(a_idx, old_id)).copied(),
                                    "playlistitemmarker" => marker_id_map.get(&(a_idx, old_id)).copied(),
                                    _ => Some(old_id),
                                };
                                if let Some(new_id) = mapped {
                                    remapped[col_i] = SqlVal::Integer(new_id);
                                } else {
                                    fk_ok = false;
                                    break;
                                }
                            }
                        }
                    }

                    if !fk_ok {
                        continue;
                    }

                    let sig_slice = if first_is_pk_id && remapped.len() > 1 {
                        &remapped[1..]
                    } else {
                        &remapped[..]
                    };
                    let sig = sig_slice
                        .iter()
                        .map(|v| v.dedup_key())
                        .collect::<Vec<_>>()
                        .join("|");

                    if seen.insert(sig) {
                        if first_is_pk_id {
                            if let Some(SqlVal::Integer(_)) = remapped.first() {
                                remapped[0] = SqlVal::Integer((target_tbl.rows.len() + 1) as i64);
                            }
                        }
                        target_tbl.rows.push(remapped);
                    }
                }
            }
        }
    }

    // -------------------------------------------------------------------------
    // 9. Latest LastModified & Manifest
    // -------------------------------------------------------------------------
    let now_iso = Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let mut latest_ts = String::new();
    for ts in &archive_ts {
        if !ts.is_empty() && (latest_ts.is_empty() || is_newer(ts, &latest_ts)) {
            latest_ts = ts.clone();
        }
    }
    if latest_ts.is_empty() {
        latest_ts = now_iso.clone();
    }

    let device_name = if opts.output_device_name.trim().is_empty() {
        "Bindery".to_string()
    } else {
        opts.output_device_name.trim().to_string()
    };

    let today = Utc::now().format("%Y-%m-%d").to_string();
    let default_out_name = format!("UserdataBackup_{today}_{device_name}.jwlibrary");

    let archive = JwlArchive {
        source_path: None,
        file_name: default_out_name.clone(),
        file_size_bytes: 0,
        manifest: Manifest {
            name: default_out_name,
            creation_date: Utc::now().format("%Y-%m-%d").to_string(),
            version: 1,
            backup_type: 0,
            user_data_backup: UserDataBackupMeta {
                last_modified_date: latest_ts.clone(),
                device_name,
                database_name: "userData.db".to_string(),
                hash: String::new(), // populated on write
                schema_version: target_schema_version,
            },
        },
        db_schema_version: target_schema_version,
        last_modified: latest_ts,
        locations: merged_locations,
        user_marks: merged_user_marks,
        block_ranges: merged_block_ranges,
        notes: merged_notes,
        tags: merged_tags,
        tag_maps: merged_tag_maps,
        bookmarks: merged_bookmarks,
        input_fields: merged_input_fields,
        independent_media: merged_media,
        playlist_accuracies: merged_accuracies,
        playlist_items: merged_playlists,
        playlist_media_maps: merged_pl_media_maps,
        playlist_location_maps: merged_pl_loc_maps,
        playlist_markers: merged_pl_markers,
        playlist_marker_verse_maps: merged_pl_verse_maps,
        playlist_marker_paragraph_maps: merged_pl_para_maps,
        media_blobs: merged_blobs,
        extra_tables: merged_extra_tables,
        adopted_schema,
    };

    report.output_stats = archive.stats();

    MergeResult { archive, report }
}

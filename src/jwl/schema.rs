//! Canonical JW Library UserData SQLite schema (Version 16) and version-agnostic
//! schema inspection utilities for reading older backups (v5 through v16+).

use rusqlite::Connection;
use std::collections::HashSet;

/// The latest JW Library userData.db schema version emitted by Bindery.
pub const LATEST_SCHEMA_VERSION: i32 = 16;

/// Embedded default thumbnail PNG (542 bytes) used if no input archive supplies one.
pub const DEFAULT_THUMBNAIL_PNG: &[u8] = include_bytes!("../../assets/default_thumbnail.png");

/// GRDB migration identifiers expected in a v16 userData.db.
pub const GRDB_MIGRATIONS: &[&str] = &["v9", "v10", "v11", "v12", "v13", "v14"];

/// Default `PlaylistItemAccuracy` lookup rows.
pub const DEFAULT_PLAYLIST_ACCURACIES: &[(i64, &str)] = &[
    (1, "Accurate"),
    (2, "NeedsUserVerification"),
];

/// Full DDL for creating a fresh JW Library schema v16 database (tables & indexes).
/// Triggers are created separately *after* seeding `LastModified` so the
/// `TR_Raise_Error_Before_Insert_LastModified` guard does not block initialization.
pub const SCHEMA_V16_TABLES_AND_INDEXES: &str = r#"
CREATE TABLE grdb_migrations (
    identifier TEXT NOT NULL PRIMARY KEY
);

CREATE TABLE "LastModified"(
    LastModified TEXT NOT NULL
);

CREATE TABLE "Location"(
    LocationId      INTEGER NOT NULL PRIMARY KEY,
    BookNumber      INTEGER,
    ChapterNumber   INTEGER,
    DocumentId      INTEGER,
    Track           INTEGER,
    IssueTagNumber  INTEGER NOT NULL DEFAULT 0,
    KeySymbol       TEXT,
    MepsLanguage    INTEGER,
    Type            INTEGER NOT NULL,
    Title           TEXT,
    Specialty       TEXT,
    Edition         TEXT,
    UNIQUE(BookNumber, ChapterNumber, KeySymbol, MepsLanguage, Type),
    CHECK ((
        Type = 0 AND (
            (DocumentId IS NOT NULL AND DocumentId != 0)
            OR (
                Track IS NOT NULL AND (
                    (KeySymbol IS NOT NULL AND (length(KeySymbol) > 0))
                    OR (DocumentId IS NOT NULL AND DocumentId != 0)
                )
            )
            OR (
                BookNumber IS NOT NULL AND BookNumber != 0
                AND KeySymbol IS NOT NULL AND (length(KeySymbol) > 0)
                AND (ChapterNumber IS NULL OR ChapterNumber = 0)
            )
            OR (
                ChapterNumber IS NOT NULL AND ChapterNumber != 0
                AND BookNumber IS NOT NULL AND BookNumber != 0
                AND KeySymbol IS NOT NULL AND (length(KeySymbol) > 0)
            )
        )
    ) OR Type != 0),
    CHECK((
        Type = 1
        AND (BookNumber IS NULL OR BookNumber = 0)
        AND (ChapterNumber IS NULL OR ChapterNumber = 0)
        AND (DocumentId IS NULL OR DocumentId = 0)
        AND KeySymbol IS NOT NULL AND (length(KeySymbol) > 0)
        AND Track IS NULL
    ) OR Type != 1),
    CHECK((
        Type IN (2, 3)
        AND (BookNumber IS NULL OR BookNumber = 0)
        AND (ChapterNumber IS NULL OR ChapterNumber = 0)
    ) OR Type NOT IN (2, 3))
);

CREATE TABLE IndependentMedia(
    IndependentMediaId  INTEGER NOT NULL PRIMARY KEY,
    OriginalFilename    TEXT NOT NULL,
    FilePath            TEXT NOT NULL UNIQUE,
    MimeType            TEXT NOT NULL,
    Hash                TEXT NOT NULL,
    CHECK(length(OriginalFilename) > 0),
    CHECK(length(FilePath) > 0),
    CHECK(length(MimeType) > 0),
    CHECK(length(Hash) > 0)
);

CREATE TABLE "UserMark" (
    UserMarkId      INTEGER NOT NULL PRIMARY KEY,
    ColorIndex      INTEGER NOT NULL,
    LocationId      INTEGER NOT NULL,
    StyleIndex      INTEGER NOT NULL,
    UserMarkGuid    TEXT NOT NULL UNIQUE,
    Version         INTEGER NOT NULL,
    FOREIGN KEY(LocationId) REFERENCES Location(LocationId)
);

CREATE TABLE BlockRange (
    BlockRangeId    INTEGER NOT NULL PRIMARY KEY,
    BlockType       INTEGER NOT NULL,
    Identifier      INTEGER NOT NULL,
    StartToken      INTEGER,
    EndToken        INTEGER,
    UserMarkId      INTEGER NOT NULL,
    CHECK (BlockType BETWEEN 1 AND 2),
    FOREIGN KEY(UserMarkId) REFERENCES UserMark(UserMarkId)
);

CREATE TABLE "Bookmark" (
    BookmarkId              INTEGER NOT NULL PRIMARY KEY,
    LocationId              INTEGER NOT NULL,
    PublicationLocationId   INTEGER NOT NULL,
    Slot                    INTEGER NOT NULL,
    Title                   TEXT NOT NULL,
    Snippet                 TEXT,
    BlockType               INTEGER NOT NULL DEFAULT 0,
    BlockIdentifier         INTEGER,
    FOREIGN KEY(LocationId) REFERENCES Location(LocationId),
    FOREIGN KEY(PublicationLocationId) REFERENCES Location(LocationId),
    CONSTRAINT PublicationLocationId_Slot UNIQUE (PublicationLocationId, Slot),
    CHECK((BlockType = 0 AND BlockIdentifier IS NULL) OR ((BlockType BETWEEN 1 AND 2) AND BlockIdentifier IS NOT NULL))
);

CREATE TABLE "InputField"(
    LocationId  INTEGER NOT NULL,
    TextTag     TEXT NOT NULL,
    Value       TEXT NOT NULL,
    FOREIGN KEY (LocationId) REFERENCES Location (LocationId),
    CONSTRAINT LocationId_TextTag PRIMARY KEY (LocationId, TextTag)
);

CREATE TABLE "Note"(
    NoteId           INTEGER NOT NULL PRIMARY KEY,
    Guid             TEXT NOT NULL UNIQUE,
    UserMarkId       INTEGER,
    LocationId       INTEGER,
    Title            TEXT,
    Content          TEXT,
    LastModified     TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    Created          TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    BlockType        INTEGER NOT NULL DEFAULT 0,
    BlockIdentifier  INTEGER,
    CHECK((BlockType = 0 AND BlockIdentifier IS NULL) OR ((BlockType BETWEEN 1 AND 2) AND BlockIdentifier IS NOT NULL)),
    FOREIGN KEY(UserMarkId) REFERENCES UserMark(UserMarkId),
    FOREIGN KEY(LocationId) REFERENCES Location(LocationId)
);

CREATE TABLE PlaylistItemAccuracy(
    PlaylistItemAccuracyId  INTEGER NOT NULL PRIMARY KEY,
    Description             TEXT NOT NULL UNIQUE
);

CREATE TABLE "PlaylistItem"(
    PlaylistItemId           INTEGER NOT NULL PRIMARY KEY,
    Label                    TEXT NOT NULL,
    StartTrimOffsetTicks     INTEGER,
    EndTrimOffsetTicks       INTEGER,
    Accuracy                 INTEGER NOT NULL,
    EndAction                INTEGER NOT NULL,
    ThumbnailFilePath        TEXT,
    FOREIGN KEY(Accuracy) REFERENCES PlaylistItemAccuracy(PlaylistItemAccuracyId),
    FOREIGN KEY(ThumbnailFilePath) REFERENCES IndependentMedia(FilePath),
    CHECK(length(Label) > 0),
    CHECK(EndAction IN(0, 1, 2, 3))
);

CREATE TABLE PlaylistItemIndependentMediaMap(
    PlaylistItemId      INTEGER NOT NULL,
    IndependentMediaId  INTEGER NOT NULL,
    DurationTicks       INTEGER NOT NULL,
    PRIMARY KEY(PlaylistItemId, IndependentMediaId),
    FOREIGN KEY(PlaylistItemId) REFERENCES PlaylistItem(PlaylistItemId),
    FOREIGN KEY(IndependentMediaId) REFERENCES IndependentMedia(IndependentMediaId)
) WITHOUT ROWID;

CREATE TABLE PlaylistItemLocationMap(
    PlaylistItemId      INTEGER NOT NULL,
    LocationId          INTEGER NOT NULL,
    MajorMultimediaType INTEGER NOT NULL,
    BaseDurationTicks   INTEGER,
    PRIMARY KEY(PlaylistItemId, LocationId),
    FOREIGN KEY(PlaylistItemId) REFERENCES PlaylistItem(PlaylistItemId),
    FOREIGN KEY(LocationId) REFERENCES Location(LocationId)
) WITHOUT ROWID;

CREATE TABLE PlaylistItemMarker(
    PlaylistItemMarkerId        INTEGER NOT NULL PRIMARY KEY,
    PlaylistItemId              INTEGER NOT NULL,
    Label                       TEXT NOT NULL,
    StartTimeTicks              INTEGER NOT NULL,
    DurationTicks               INTEGER NOT NULL,
    EndTransitionDurationTicks  INTEGER NOT NULL,
    UNIQUE(PlaylistItemId, StartTimeTicks),
    FOREIGN KEY(PlaylistItemId) REFERENCES PlaylistItem(PlaylistItemId)
);

CREATE TABLE PlaylistItemMarkerBibleVerseMap(
    PlaylistItemMarkerId        INTEGER NOT NULL,
    VerseId                     INTEGER NOT NULL,
    PRIMARY KEY(PlaylistItemMarkerId, VerseId),
    FOREIGN KEY(PlaylistItemMarkerId) REFERENCES PlaylistItemMarker(PlaylistItemMarkerId)
) WITHOUT ROWID;

CREATE TABLE PlaylistItemMarkerParagraphMap(
    PlaylistItemMarkerId        INTEGER NOT NULL,
    MepsDocumentId              INTEGER NOT NULL,
    ParagraphIndex              INTEGER NOT NULL,
    MarkerIndexWithinParagraph  INTEGER NOT NULL,
    PRIMARY KEY(PlaylistItemMarkerId, MepsDocumentId, ParagraphIndex, MarkerIndexWithinParagraph),
    FOREIGN KEY(PlaylistItemMarkerId) REFERENCES PlaylistItemMarker(PlaylistItemMarkerId)
) WITHOUT ROWID;

CREATE TABLE Tag(
    TagId          INTEGER NOT NULL PRIMARY KEY,
    Type           INTEGER NOT NULL,
    Name           TEXT NOT NULL,
    UNIQUE(Type, Name),
    CHECK(length(Name) > 0),
    CHECK(Type IN (0, 1, 2))
);

CREATE TABLE "TagMap" (
    TagMapId          INTEGER NOT NULL PRIMARY KEY,
    PlaylistItemId    INTEGER,
    LocationId        INTEGER,
    NoteId            INTEGER,
    TagId             INTEGER NOT NULL,
    Position          INTEGER NOT NULL,
    FOREIGN KEY(TagId) REFERENCES Tag(TagId),
    FOREIGN KEY(PlaylistItemId) REFERENCES PlaylistItem(PlaylistItemId),
    FOREIGN KEY(LocationId) REFERENCES Location(LocationId),
    FOREIGN KEY(NoteId) REFERENCES Note(NoteId),
    CONSTRAINT TagId_Position UNIQUE(TagId, Position),
    CONSTRAINT TagId_NoteId UNIQUE(TagId, NoteId),
    CONSTRAINT TagId_LocationId UNIQUE(TagId, LocationId),
    CHECK(
        (NoteId IS NULL AND LocationId IS NULL AND PlaylistItemId IS NOT NULL) OR
        (LocationId IS NULL AND PlaylistItemId IS NULL AND NoteId IS NOT NULL) OR
        (PlaylistItemId IS NULL AND NoteId IS NULL AND LocationId IS NOT NULL)
    )
);

CREATE INDEX IX_BlockRange_UserMarkId ON BlockRange(UserMarkId);
CREATE INDEX IX_Location_KeySymbol_MepsLanguage_BookNumber_ChapterNumber ON Location(KeySymbol, MepsLanguage, BookNumber, ChapterNumber);
CREATE UNIQUE INDEX IX_Location_Media ON Location(KeySymbol, IssueTagNumber, MepsLanguage, DocumentId, Track, Type, COALESCE(Specialty, ''), COALESCE(Edition, ''));
CREATE INDEX IX_Location_MepsLanguage_DocumentId ON Location(MepsLanguage, DocumentId);
CREATE INDEX IX_Note_LastModified_LocationId ON Note(LastModified, LocationId);
CREATE INDEX IX_Note_LocationId_BlockIdentifier ON Note(LocationId, BlockIdentifier);
CREATE INDEX IX_PlaylistItemIndependentMediaMap_IndependentMediaId ON PlaylistItemIndependentMediaMap(IndependentMediaId);
CREATE INDEX IX_PlaylistItemLocationMap_LocationId ON PlaylistItemLocationMap(LocationId);
CREATE INDEX IX_PlaylistItem_ThumbnailFilePath ON PlaylistItem(ThumbnailFilePath);
CREATE INDEX IX_TagMap_LocationId_TagId_Position ON TagMap(LocationId, TagId, Position);
CREATE INDEX IX_TagMap_NoteId_TagId_Position ON TagMap(NoteId, TagId, Position);
CREATE INDEX IX_TagMap_PlaylistItemId_TagId_Position ON TagMap(PlaylistItemId, TagId, Position);
CREATE INDEX IX_TagMap_TagId ON TagMap(TagId);
CREATE INDEX IX_UserMark_LocationId ON UserMark(LocationId);
"#;

/// Full set of `LastModified` triggers for schema v16.
pub const SCHEMA_V16_TRIGGERS: &str = r#"
CREATE TRIGGER TR_Raise_Error_Before_Delete_LastModified
BEFORE DELETE ON LastModified
BEGIN
    SELECT RAISE (FAIL, 'DELETE FROM LastModified not allowed');
END;

CREATE TRIGGER TR_Raise_Error_Before_Insert_LastModified
BEFORE INSERT ON LastModified
BEGIN
    SELECT RAISE (FAIL, 'INSERT INTO LastModified not allowed');
END;

CREATE TRIGGER TR_Update_LastModified_Delete_BlockRange
DELETE ON BlockRange BEGIN UPDATE LastModified SET LastModified = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'); END;
CREATE TRIGGER TR_Update_LastModified_Delete_Bookmark
DELETE ON Bookmark BEGIN UPDATE LastModified SET LastModified = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'); END;
CREATE TRIGGER TR_Update_LastModified_Delete_IndependentMedia
DELETE ON IndependentMedia BEGIN UPDATE LastModified SET LastModified = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'); END;
CREATE TRIGGER TR_Update_LastModified_Delete_Note
DELETE ON Note BEGIN UPDATE LastModified SET LastModified = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'); END;
CREATE TRIGGER TR_Update_LastModified_Delete_Tag
DELETE ON Tag BEGIN UPDATE LastModified SET LastModified = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'); END;
CREATE TRIGGER TR_Update_LastModified_Delete_TagMap
DELETE ON TagMap BEGIN UPDATE LastModified SET LastModified = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'); END;
CREATE TRIGGER TR_Update_LastModified_Delete_UserMark
DELETE ON UserMark BEGIN UPDATE LastModified SET LastModified = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'); END;

CREATE TRIGGER TR_Update_LastModified_Insert_BlockRange
INSERT ON BlockRange BEGIN UPDATE LastModified SET LastModified = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'); END;
CREATE TRIGGER TR_Update_LastModified_Insert_Bookmark
INSERT ON Bookmark BEGIN UPDATE LastModified SET LastModified = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'); END;
CREATE TRIGGER TR_Update_LastModified_Insert_IndependentMedia
INSERT ON IndependentMedia BEGIN UPDATE LastModified SET LastModified = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'); END;
CREATE TRIGGER TR_Update_LastModified_Insert_Note
INSERT ON Note BEGIN UPDATE LastModified SET LastModified = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'); END;
CREATE TRIGGER TR_Update_LastModified_Insert_Tag
INSERT ON Tag BEGIN UPDATE LastModified SET LastModified = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'); END;
CREATE TRIGGER TR_Update_LastModified_Insert_TagMap
INSERT ON TagMap BEGIN UPDATE LastModified SET LastModified = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'); END;
CREATE TRIGGER TR_Update_LastModified_Insert_UserMark
INSERT ON UserMark BEGIN UPDATE LastModified SET LastModified = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'); END;

CREATE TRIGGER TR_Update_LastModified_Update_BlockRange
UPDATE ON BlockRange BEGIN UPDATE LastModified SET LastModified = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'); END;
CREATE TRIGGER TR_Update_LastModified_Update_Bookmark
UPDATE ON Bookmark BEGIN UPDATE LastModified SET LastModified = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'); END;
CREATE TRIGGER TR_Update_LastModified_Update_IndependentMedia
UPDATE ON IndependentMedia BEGIN UPDATE LastModified SET LastModified = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'); END;
CREATE TRIGGER TR_Update_LastModified_Update_Note
UPDATE ON Note BEGIN UPDATE LastModified SET LastModified = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'); END;
CREATE TRIGGER TR_Update_LastModified_Update_Tag
UPDATE ON Tag BEGIN UPDATE LastModified SET LastModified = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'); END;
CREATE TRIGGER TR_Update_LastModified_Update_TagMap
UPDATE ON TagMap BEGIN UPDATE LastModified SET LastModified = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'); END;
CREATE TRIGGER TR_Update_LastModified_Update_UserMark
UPDATE ON UserMark BEGIN UPDATE LastModified SET LastModified = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'); END;
"#;

/// Returns the set of all table names (case-preserving as stored in `sqlite_master`).
pub fn list_tables(conn: &Connection) -> rusqlite::Result<HashSet<String>> {
    let mut stmt = conn.prepare("SELECT name FROM sqlite_master WHERE type='table'")?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
    let mut out = HashSet::new();
    for r in rows {
        out.insert(r?);
    }
    Ok(out)
}

/// Returns the set of column names (lowercased for safe comparison) for a given table.
pub fn table_columns(conn: &Connection, table: &str) -> rusqlite::Result<HashSet<String>> {
    let sql = format!("PRAGMA table_info(\"{}\")", table.replace('"', "\"\""));
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
    let mut out = HashSet::new();
    for r in rows {
        out.insert(r?.to_lowercase());
    }
    Ok(out)
}

/// Returns `true` if `cols` contains `col_name` (case-insensitive).
pub fn has_col(cols: &HashSet<String>, col_name: &str) -> bool {
    cols.contains(&col_name.to_lowercase())
}

/// All known tables handled natively by the v16 model (plus metadata/system tables).
pub const KNOWN_TABLES: &[&str] = &[
    "Location",
    "UserMark",
    "BlockRange",
    "Note",
    "Tag",
    "TagMap",
    "Bookmark",
    "InputField",
    "IndependentMedia",
    "PlaylistItemAccuracy",
    "PlaylistItem",
    "PlaylistItemIndependentMediaMap",
    "PlaylistItemLocationMap",
    "PlaylistItemMarker",
    "PlaylistItemMarkerBibleVerseMap",
    "PlaylistItemMarkerParagraphMap",
    "LastModified",
    "grdb_migrations",
    "android_metadata",
    "sqlite_sequence",
    "sqlite_stat1",
    "sqlite_stat4",
];

/// Returns original-cased column names for `table` that are NOT in `known_cols` (case-insensitive).
pub fn extra_columns_for(conn: &Connection, table: &str, known_cols: &[&str]) -> rusqlite::Result<Vec<String>> {
    let known: HashSet<String> = known_cols.iter().map(|c| c.to_lowercase()).collect();
    let sql = format!("PRAGMA table_info(\"{}\")", table.replace('"', "\"\""));
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
    let mut extras = Vec::new();
    for r in rows {
        let col = r?;
        if !known.contains(&col.to_lowercase()) {
            extras.push(col);
        }
    }
    Ok(extras)
}

/// Captures the full live SQLite schema (tables, indexes, triggers, grdb_migrations)
/// so Bindery can seamlessly adopt a future JW Library schema (> v16) as its output format.
pub fn capture_live_schema(
    conn: &Connection,
    schema_version: i32,
    source_device: String,
) -> rusqlite::Result<crate::jwl::model::CapturedSchema> {
    let mut table_ddls = Vec::new();
    let mut index_ddls = Vec::new();
    let mut trigger_ddls = Vec::new();

    let mut stmt = conn.prepare(
        "SELECT type, name, sql FROM sqlite_master WHERE sql IS NOT NULL ORDER BY rowid",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
    })?;
    for row in rows {
        let (kind, name, sql) = row?;
        if name.starts_with("sqlite_") || name.eq_ignore_ascii_case("android_metadata") {
            continue;
        }
        match kind.as_str() {
            "table" => table_ddls.push((name, sql)),
            "index" => index_ddls.push(sql),
            "trigger" => trigger_ddls.push(sql),
            _ => {}
        }
    }

    let mut grdb_migrations = Vec::new();
    if let Ok(mut mstmt) = conn.prepare("SELECT identifier FROM grdb_migrations ORDER BY rowid") {
        if let Ok(mrows) = mstmt.query_map([], |r| r.get::<_, String>(0)) {
            for mr in mrows.flatten() {
                grdb_migrations.push(mr);
            }
        }
    }

    Ok(crate::jwl::model::CapturedSchema {
        schema_version,
        source_device,
        table_ddls,
        index_ddls,
        trigger_ddls,
        grdb_migrations,
    })
}


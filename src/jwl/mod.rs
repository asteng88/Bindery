pub mod merge;
pub mod model;
pub mod reader;
pub mod schema;
pub mod writer;

pub use merge::{merge_archives, ConflictPolicy, MergeOptions, MergeResult};
pub use model::JwlArchive;
pub use reader::read_jwlibrary;
pub use schema::LATEST_SCHEMA_VERSION;
pub use writer::write_jwlibrary;

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    /// Builds a synthetic legacy Schema v8 `.jwlibrary` archive missing modern tables
    /// (`PlaylistItem`, `IndependentMedia`, `InputField`) and missing modern columns
    /// (`Location.Specialty`, `Location.Edition`, `Note.Created`, `Bookmark.BlockType`, `TagMap.PlaylistItemId`).
    fn create_legacy_v8_archive(path: &std::path::Path, device: &str, note_title: &str, note_body: &str, note_ts: &str) {
        let tmp_db = tempfile::NamedTempFile::new().unwrap();
        {
            let conn = Connection::open(tmp_db.path()).unwrap();
            conn.execute_batch(
                r#"
                PRAGMA user_version = 8;
                CREATE TABLE Location (
                    LocationId INTEGER NOT NULL PRIMARY KEY,
                    BookNumber INTEGER,
                    ChapterNumber INTEGER,
                    DocumentId INTEGER,
                    Track INTEGER,
                    IssueTagNumber INTEGER NOT NULL DEFAULT 0,
                    KeySymbol TEXT,
                    MepsLanguage INTEGER,
                    Type INTEGER NOT NULL,
                    Title TEXT
                );
                CREATE TABLE UserMark (
                    UserMarkId INTEGER NOT NULL PRIMARY KEY,
                    ColorIndex INTEGER NOT NULL,
                    LocationId INTEGER NOT NULL,
                    StyleIndex INTEGER NOT NULL,
                    UserMarkGuid TEXT NOT NULL UNIQUE,
                    Version INTEGER NOT NULL
                );
                CREATE TABLE BlockRange (
                    BlockRangeId INTEGER NOT NULL PRIMARY KEY,
                    BlockType INTEGER NOT NULL,
                    Identifier INTEGER NOT NULL,
                    StartToken INTEGER,
                    EndToken INTEGER,
                    UserMarkId INTEGER NOT NULL
                );
                CREATE TABLE Note (
                    NoteId INTEGER NOT NULL PRIMARY KEY,
                    Guid TEXT NOT NULL UNIQUE,
                    UserMarkId INTEGER,
                    LocationId INTEGER,
                    Title TEXT,
                    Content TEXT,
                    LastModified TEXT NOT NULL,
                    BlockType INTEGER NOT NULL DEFAULT 0,
                    BlockIdentifier INTEGER
                );
                CREATE TABLE Tag (
                    TagId INTEGER NOT NULL PRIMARY KEY,
                    Type INTEGER NOT NULL,
                    Name TEXT NOT NULL
                );
                CREATE TABLE TagMap (
                    TagMapId INTEGER NOT NULL PRIMARY KEY,
                    NoteId INTEGER,
                    TagId INTEGER NOT NULL,
                    Position INTEGER NOT NULL
                );
                CREATE TABLE Bookmark (
                    BookmarkId INTEGER NOT NULL PRIMARY KEY,
                    LocationId INTEGER NOT NULL,
                    PublicationLocationId INTEGER NOT NULL,
                    Slot INTEGER NOT NULL,
                    Title TEXT NOT NULL,
                    Snippet TEXT
                );
                INSERT INTO Location (LocationId, BookNumber, ChapterNumber, KeySymbol, MepsLanguage, Type, Title)
                    VALUES (1, 1, 1, 'nwtsty', 0, 0, 'Genesis 1');
                INSERT INTO Location (LocationId, KeySymbol, MepsLanguage, Type, Title)
                    VALUES (2, 'nwtsty', 0, 1, 'Study Bible');
                INSERT INTO UserMark (UserMarkId, ColorIndex, LocationId, StyleIndex, UserMarkGuid, Version)
                    VALUES (1, 1, 1, 0, '11111111-1111-1111-1111-111111111111', 1);
                INSERT INTO BlockRange (BlockRangeId, BlockType, Identifier, StartToken, EndToken, UserMarkId)
                    VALUES (1, 2, 1, 0, 10, 1);
                INSERT INTO Tag (TagId, Type, Name) VALUES (1, 1, 'Study');
                INSERT INTO Bookmark (BookmarkId, LocationId, PublicationLocationId, Slot, Title, Snippet)
                    VALUES (1, 1, 2, 0, 'Genesis 1', 'In the beginning');
                "#,
            )
            .unwrap();
            conn.execute(
                "INSERT INTO Note (NoteId, Guid, UserMarkId, LocationId, Title, Content, LastModified, BlockType, BlockIdentifier)
                 VALUES (1, 'aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa', 1, 1, ?1, ?2, ?3, 2, 1)",
                rusqlite::params![note_title, note_body, note_ts],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO TagMap (TagMapId, NoteId, TagId, Position) VALUES (1, 1, 1, 0)",
                [],
            )
            .unwrap();
        }

        let db_bytes = std::fs::read(tmp_db.path()).unwrap();
        let manifest = serde_json::json!({
            "name": "legacy_v8.jwlibrary",
            "creationDate": "2021-05-01",
            "version": 1,
            "type": 0,
            "userDataBackup": {
                "lastModifiedDate": note_ts,
                "deviceName": device,
                "databaseName": "userData.db",
                "hash": "",
                "schemaVersion": 8
            }
        });
        let f = std::fs::File::create(path).unwrap();
        let mut zip = ZipWriter::new(f);
        let opts = SimpleFileOptions::default();
        zip.start_file("manifest.json", opts).unwrap();
        zip.write_all(manifest.to_string().as_bytes()).unwrap();
        zip.start_file("userData.db", opts).unwrap();
        zip.write_all(&db_bytes).unwrap();
        zip.finish().unwrap();
    }

    #[test]
    fn upgrades_legacy_v8_and_resolves_conflicts() {
        let dir = tempfile::tempdir().unwrap();
        let f1 = dir.path().join("old_ipad.jwlibrary");
        let f2 = dir.path().join("new_phone.jwlibrary");
        let out_newest = dir.path().join("merged_newest.jwlibrary");
        let out_both = dir.path().join("merged_both.jwlibrary");

        create_legacy_v8_archive(&f1, "Old-iPad", "Gen 1:1", "Older note text", "2022-01-01T10:00:00Z");
        create_legacy_v8_archive(&f2, "New-Phone", "Gen 1:1", "Newer updated text", "2025-06-15T12:00:00Z");

        let a1 = read_jwlibrary(&f1).unwrap();
        let a2 = read_jwlibrary(&f2).unwrap();
        assert_eq!(a1.effective_schema_version(), 8);
        assert_eq!(a1.notes.len(), 1);

        // NewestWins
        let res_newest = merge_archives(&[a1.clone(), a2.clone()], &MergeOptions::default());
        assert_eq!(res_newest.report.schema_upgrades.len(), 2);
        assert_eq!(res_newest.report.conflicts.len(), 1);
        assert_eq!(res_newest.archive.notes.len(), 1);
        assert_eq!(res_newest.archive.notes[0].content.as_deref(), Some("Newer updated text"));

        let hash = write_jwlibrary(&res_newest.archive, &out_newest).unwrap();
        assert_eq!(hash.len(), 64);

        let reread = read_jwlibrary(&out_newest).unwrap();
        assert_eq!(reread.effective_schema_version(), LATEST_SCHEMA_VERSION);
        assert_eq!(reread.notes.len(), 1);
        assert_eq!(reread.bookmarks.len(), 1);
        assert_eq!(reread.tags.len(), 1);
        assert_eq!(reread.tag_maps.len(), 1);

        // KeepBoth
        let mut opts_both = MergeOptions::default();
        opts_both.conflict_policy = ConflictPolicy::KeepBoth;
        let res_both = merge_archives(&[a1, a2], &opts_both);
        assert_eq!(res_both.archive.notes.len(), 2);
        write_jwlibrary(&res_both.archive, &out_both).unwrap();
        let reread_both = read_jwlibrary(&out_both).unwrap();
        assert_eq!(reread_both.notes.len(), 2);
    }

    #[test]
    fn preserves_future_v18_tables_and_columns() {
        let dir = tempfile::tempdir().unwrap();
        let f_v8 = dir.path().join("legacy_v8.jwlibrary");
        let f_v18 = dir.path().join("future_v18.jwlibrary");
        let out_v18 = dir.path().join("merged_v18.jwlibrary");

        create_legacy_v8_archive(&f_v8, "Old-iPad", "Gen 1:1", "Legacy note", "2022-01-01T10:00:00Z");

        // Create a synthetic future Schema v18 backup with an extra column on Note (IsPinned)
        // and a brand-new ReadingGoal table with a foreign key to Location.
        let tmp_db = tempfile::NamedTempFile::new().unwrap();
        {
            let conn = Connection::open(tmp_db.path()).unwrap();
            conn.execute_batch(schema::SCHEMA_V16_TABLES_AND_INDEXES).unwrap();
            conn.execute_batch(
                r#"
                ALTER TABLE Note ADD COLUMN IsPinned INTEGER NOT NULL DEFAULT 0;
                CREATE TABLE ReadingGoal (
                    ReadingGoalId INTEGER NOT NULL PRIMARY KEY,
                    LocationId INTEGER NOT NULL,
                    GoalTitle TEXT NOT NULL,
                    FOREIGN KEY(LocationId) REFERENCES Location(LocationId)
                );
                INSERT INTO grdb_migrations (identifier) VALUES ('v9'),('v10'),('v11'),('v12'),('v13'),('v14'),('v18');
                INSERT INTO LastModified (LastModified) VALUES ('2028-03-15T09:00:00Z');
                INSERT INTO PlaylistItemAccuracy VALUES (1, 'Accurate'), (2, 'NeedsUserVerification');
                INSERT INTO Location (LocationId, BookNumber, ChapterNumber, KeySymbol, MepsLanguage, Type, Title)
                    VALUES (10, 2, 1, 'nwtsty', 0, 0, 'Exodus 1');
                INSERT INTO Note (NoteId, Guid, LocationId, Title, Content, LastModified, Created, BlockType, IsPinned)
                    VALUES (1, 'bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb', 10, 'Pinned v18 Note', 'Future content', '2028-03-15T09:00:00Z', '2028-03-15T09:00:00Z', 0, 1);
                INSERT INTO ReadingGoal (ReadingGoalId, LocationId, GoalTitle)
                    VALUES (1, 10, 'Finish Exodus');
                PRAGMA user_version = 18;
                "#,
            )
            .unwrap();
        }
        let db_bytes = std::fs::read(tmp_db.path()).unwrap();
        let manifest = serde_json::json!({
            "name": "future_v18.jwlibrary",
            "creationDate": "2028-03-15",
            "version": 1,
            "type": 0,
            "userDataBackup": {
                "lastModifiedDate": "2028-03-15T09:00:00Z",
                "deviceName": "Pixel-13",
                "databaseName": "userData.db",
                "hash": "",
                "schemaVersion": 18
            }
        });
        {
            let f = std::fs::File::create(&f_v18).unwrap();
            let mut zip = ZipWriter::new(f);
            let opts = SimpleFileOptions::default();
            zip.start_file("manifest.json", opts).unwrap();
            zip.write_all(manifest.to_string().as_bytes()).unwrap();
            zip.start_file("userData.db", opts).unwrap();
            zip.write_all(&db_bytes).unwrap();
            zip.finish().unwrap();
        }

        let a_v8 = read_jwlibrary(&f_v8).unwrap();
        let a_v18 = read_jwlibrary(&f_v18).unwrap();
        assert_eq!(a_v18.effective_schema_version(), 18);
        assert_eq!(a_v18.extra_tables.len(), 1);
        assert_eq!(a_v18.extra_tables[0].name, "ReadingGoal");

        let merged = merge_archives(&[a_v8, a_v18], &MergeOptions::default());
        assert_eq!(merged.report.target_schema_version, 18);
        assert!(merged.report.adopted_future_schema.is_some());
        assert_eq!(merged.archive.notes.len(), 2);
        assert_eq!(merged.archive.extra_tables.len(), 1);
        assert_eq!(merged.archive.extra_tables[0].rows.len(), 1);

        write_jwlibrary(&merged.archive, &out_v18).unwrap();

        // Re-read the exported v18 archive and verify IsPinned and ReadingGoal survived intact!
        let reread = read_jwlibrary(&out_v18).unwrap();
        assert_eq!(reread.effective_schema_version(), 18);
        assert_eq!(reread.notes.len(), 2);
        let pinned_note = reread
            .notes
            .iter()
            .find(|n| n.guid == "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb")
            .unwrap();
        assert_eq!(
            pinned_note.extra_cols.get("IsPinned"),
            Some(&model::SqlVal::Integer(1))
        );
        assert_eq!(reread.extra_tables.len(), 1);
        assert_eq!(reread.extra_tables[0].name, "ReadingGoal");
        assert_eq!(reread.extra_tables[0].rows.len(), 1);
    }
}

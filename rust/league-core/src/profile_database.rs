//! The standalone toolbox's existing SQLite profile schema and data.

use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde_json::Value;
use std::{error::Error, io, path::Path, time::Duration};

pub const PROFILE_DB_VERSION: i64 = 15;
pub type ProfileDatabaseError = Box<dyn Error + Send + Sync>;

pub struct LeagueProfileDatabase {
    connection: Connection,
    version: i64,
}

impl LeagueProfileDatabase {
    pub fn open(profile: &Path) -> Result<Self, ProfileDatabaseError> {
        let mut connection = Connection::open(profile.join("LeagueAkari.db"))?;
        connection.busy_timeout(Duration::from_secs(4))?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut version = schema_version(&transaction)?;
        if version == 0 {
            initialize_version_ten(&transaction)?;
            version = 10;
        }
        if version < PROFILE_DB_VERSION {
            transaction.execute_batch(
                "ALTER TABLE EncounteredGames ADD COLUMN queueType VARCHAR NOT NULL DEFAULT '';
                 CREATE INDEX encountered_games_queue_type ON EncounteredGames (queueType);
                 UPDATE Metadata SET value = json('15') WHERE key = 'version';",
            )?;
            version = PROFILE_DB_VERSION;
        }
        transaction.commit()?;
        Ok(Self {
            connection,
            version,
        })
    }

    pub fn version(&self) -> i64 {
        self.version
    }

    pub fn setting(&self, key: &str) -> Result<Option<Value>, ProfileDatabaseError> {
        // SQLite gives JSON numeric affinity, so CAST handles both numeric and text values.
        let serialized: Option<String> = self
            .connection
            .query_row(
                "SELECT CAST(value AS TEXT) FROM Settings WHERE key = ?1",
                [key],
                |row| row.get(0),
            )
            .optional()?;
        Ok(serialized
            .as_deref()
            .map(serde_json::from_str)
            .transpose()?)
    }

    pub fn set_setting(&self, key: &str, value: &Value) -> Result<(), ProfileDatabaseError> {
        let serialized = serde_json::to_string(value)?;
        self.connection.execute(
            "INSERT INTO Settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, serialized],
        )?;
        Ok(())
    }

    pub fn player_note(
        &self,
        owner: &str,
        player: &str,
        region: &str,
        platform: &str,
    ) -> Result<Option<String>, ProfileDatabaseError> {
        validate_player_note_key(owner, player, region, platform)?;
        let note = self
            .connection
            .query_row(
                "SELECT tag FROM SavedPlayers
                 WHERE puuid = ?1 COLLATE BINARY AND selfPuuid = ?2 COLLATE BINARY
                   AND region = ?3 COLLATE BINARY AND rsoPlatformId = ?4 COLLATE BINARY",
                params![player, owner, region, platform],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten();
        Ok(note.filter(|text| !text.is_empty()))
    }

    pub fn set_player_note(
        &self,
        owner: &str,
        player: &str,
        region: &str,
        platform: &str,
        note: Option<&str>,
    ) -> Result<(), ProfileDatabaseError> {
        validate_player_note_key(owner, player, region, platform)?;
        if let Some(note) = note {
            const LIMIT: usize = 500;
            if note.trim().is_empty()
                || note.chars().take(LIMIT + 1).count() > LIMIT
                || note
                    .chars()
                    .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\t'))
            {
                return Err(
                    io::Error::new(io::ErrorKind::InvalidInput, "玩家备注内容无效。").into(),
                );
            }
            self.connection.execute(
                "INSERT INTO SavedPlayers (puuid, selfPuuid, region, rsoPlatformId, tag, updateAt)
                 VALUES (?1, ?2, ?3, ?4, ?5, strftime('%Y-%m-%d %H:%M:%f', 'now'))
                 ON CONFLICT(puuid, selfPuuid, region, rsoPlatformId)
                 DO UPDATE SET tag = excluded.tag",
                params![player, owner, region, platform, note],
            )?;
        } else {
            // The existing row may still carry lastMetAt even after its note is cleared.
            self.connection.execute(
                "UPDATE SavedPlayers SET tag = NULL
                 WHERE puuid = ?1 COLLATE BINARY AND selfPuuid = ?2 COLLATE BINARY
                   AND region = ?3 COLLATE BINARY AND rsoPlatformId = ?4 COLLATE BINARY
                   AND tag IS NOT NULL",
                params![player, owner, region, platform],
            )?;
        }
        Ok(())
    }
}

fn validate_player_note_key(
    owner: &str,
    player: &str,
    region: &str,
    platform: &str,
) -> Result<(), ProfileDatabaseError> {
    fn valid_puuid(id: &str) -> bool {
        match id.len() {
            36 => {
                id != "00000000-0000-0000-0000-000000000000"
                    && id.bytes().enumerate().all(|(index, byte)| {
                        if matches!(index, 8 | 13 | 18 | 23) {
                            byte == b'-'
                        } else {
                            byte.is_ascii_hexdigit()
                        }
                    })
            }
            78 => id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')),
            _ => false,
        }
    }

    fn valid_shard_part(value: &str) -> bool {
        !value.is_empty()
            && value.len() <= 32
            && value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    }

    // Akari can store an empty RSO platform for a non-Tencent region.
    let valid_platform = valid_shard_part(platform)
        || (platform.is_empty() && !region.eq_ignore_ascii_case("TENCENT"));
    if !valid_puuid(owner)
        || !valid_puuid(player)
        || owner == player
        || (owner.len() == 36 && owner.eq_ignore_ascii_case(player))
        || !valid_shard_part(region)
        || !valid_platform
    {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "玩家备注归属无效。").into());
    }
    Ok(())
}

fn schema_version(transaction: &Transaction<'_>) -> Result<i64, ProfileDatabaseError> {
    let has_metadata: bool = transaction.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = 'Metadata')",
        [],
        |row| row.get(0),
    )?;
    if has_metadata {
        let version: Option<i64> = transaction
            .query_row(
                "SELECT value FROM Metadata WHERE key = 'version'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(version) = version.filter(|version| *version >= 10) {
            return Ok(version);
        }
    } else {
        let empty: bool = transaction.query_row(
            "SELECT NOT EXISTS (SELECT 1 FROM sqlite_schema WHERE name NOT LIKE 'sqlite\\_%' ESCAPE '\\')",
            [],
            |row| row.get(0),
        )?;
        if empty {
            return Ok(0);
        }
    }
    Err(io::Error::new(io::ErrorKind::InvalidData, "无法识别已有工具箱数据库版本。").into())
}

fn initialize_version_ten(transaction: &Transaction<'_>) -> rusqlite::Result<()> {
    transaction.execute_batch(
        "CREATE TABLE Metadata (
             key VARCHAR NOT NULL PRIMARY KEY,
             value JSON NOT NULL
         );
         CREATE TABLE Settings (
             key VARCHAR NOT NULL PRIMARY KEY,
             value JSON NOT NULL
         );
         CREATE TABLE SavedPlayers (
             puuid VARCHAR NOT NULL,
             selfPuuid VARCHAR NOT NULL,
             region VARCHAR NOT NULL,
             rsoPlatformId VARCHAR NOT NULL,
             tag VARCHAR,
             updateAt DATETIME NOT NULL,
             lastMetAt DATETIME,
             PRIMARY KEY (puuid, selfPuuid, region, rsoPlatformId)
         );
         CREATE INDEX saved_players_update_at_index ON SavedPlayers (updateAt);
         CREATE INDEX saved_players_last_met_at_index ON SavedPlayers (lastMetAt);
         CREATE TABLE EncounteredGames (
             id INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
             gameId INTEGER NOT NULL,
             puuid VARCHAR NOT NULL,
             selfPuuid VARCHAR NOT NULL,
             region VARCHAR NOT NULL,
             rsoPlatformId VARCHAR NOT NULL,
             updateAt DATETIME NOT NULL
         );
         CREATE INDEX encountered_games_game_id_index ON EncounteredGames (gameId);
         CREATE INDEX encountered_games_puuid_index ON EncounteredGames (puuid);
         CREATE INDEX encountered_games_self_puuid_index ON EncounteredGames (selfPuuid);
         CREATE INDEX encountered_games_region_index ON EncounteredGames (region);
         CREATE INDEX encountered_games_rso_platform_id_index ON EncounteredGames (rsoPlatformId);
         CREATE INDEX encountered_games_update_at_index ON EncounteredGames (updateAt);
         INSERT INTO Metadata (key, value) VALUES ('version', json('10'));",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWNER: &str = "aaaaaaaa-1111-2222-3333-444444444444";
    const OTHER_OWNER: &str = "bbbbbbbb-1111-2222-3333-444444444444";
    const PLAYER: &str = "cccccccc-1111-2222-3333-444444444444";
    const OTHER_PLAYER: &str = "dddddddd-1111-2222-3333-444444444444";

    fn fixture() -> LeagueProfileDatabase {
        let mut connection = Connection::open_in_memory().unwrap();
        let transaction = connection.transaction().unwrap();
        initialize_version_ten(&transaction).unwrap();
        transaction.commit().unwrap();
        LeagueProfileDatabase {
            connection,
            version: 10,
        }
    }

    #[test]
    fn edits_and_clears_only_the_tag_of_a_legacy_player_row() {
        let db = fixture();
        let params = params![PLAYER, OWNER, "TENCENT", "HN1"];
        db.connection
            .execute(
                "INSERT INTO SavedPlayers VALUES (
                    ?1, ?2, ?3, ?4, '旧版备注', '2025-01-01 00:00:00.000', '2025-02-01 01:02:03.000'
                 )",
                params,
            )
            .unwrap();
        db.connection
            .execute(
                "INSERT INTO EncounteredGames (gameId, puuid, selfPuuid, region, rsoPlatformId, updateAt)
                 VALUES (37, ?1, ?2, ?3, ?4, '2025-02-01 01:02:03.000')",
                params,
            )
            .unwrap();
        assert_eq!(
            db.player_note(OWNER, PLAYER, "TENCENT", "HN1")
                .unwrap()
                .as_deref(),
            Some("旧版备注")
        );
        let input = "配合很好\n\t下次可以再组队 ";
        db.set_player_note(OWNER, PLAYER, "TENCENT", "HN1", Some(input))
            .unwrap();
        assert_eq!(
            db.player_note(OWNER, PLAYER, "TENCENT", "HN1")
                .unwrap()
                .as_deref(),
            Some(input)
        );
        db.set_player_note(OWNER, PLAYER, "TENCENT", "HN1", None)
            .unwrap();
        assert_eq!(
            db.player_note(OWNER, PLAYER, "TENCENT", "HN1").unwrap(),
            None
        );
        let row: (Option<String>, String, String) = db
            .connection
            .query_row(
                "SELECT tag, updateAt, lastMetAt FROM SavedPlayers",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(
            row,
            (
                None,
                "2025-01-01 00:00:00.000".into(),
                "2025-02-01 01:02:03.000".into()
            )
        );
        let encounter: (i64, String) = db
            .connection
            .query_row("SELECT gameId, updateAt FROM EncounteredGames", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .unwrap();
        assert_eq!(encounter, (37, "2025-02-01 01:02:03.000".into()));
        assert_eq!(db.version(), 10);
    }

    #[test]
    fn isolates_notes_by_owner_target_region_and_platform() {
        let db = fixture();
        let keys = [
            (OWNER, PLAYER, "TENCENT", "HN1", "original"),
            (OTHER_OWNER, PLAYER, "TENCENT", "HN1", "other owner"),
            (OWNER, OTHER_PLAYER, "TENCENT", "HN1", "other player"),
            (OWNER, PLAYER, "TEST", "HN1", "other region"),
            (OWNER, PLAYER, "TENCENT", "HN2", "other platform"),
            (OWNER, PLAYER, "SG2", "", "legacy empty platform"),
            (OWNER, PLAYER, "SG2", "SG2", "explicit platform"),
        ];
        for (owner, player, region, platform, value) in keys {
            db.set_player_note(owner, player, region, platform, Some(value))
                .unwrap();
        }
        db.set_player_note(OWNER, PLAYER, "TENCENT", "HN1", None)
            .unwrap();
        for (owner, player, region, platform, value) in keys.into_iter().skip(1) {
            assert_eq!(
                db.player_note(owner, player, region, platform)
                    .unwrap()
                    .as_deref(),
                Some(value)
            );
        }
        assert_eq!(
            db.player_note(OWNER, PLAYER, "TENCENT", "HN1").unwrap(),
            None
        );
        assert_eq!(
            db.player_note(OWNER, PLAYER, "TENCENT", "hn2").unwrap(),
            None
        );
        assert_eq!(
            db.player_note(OWNER, &PLAYER.to_ascii_uppercase(), "TENCENT", "HN2")
                .unwrap(),
            None
        );
        let new_row: (String, Option<String>) = db
            .connection
            .query_row(
                "SELECT updateAt, lastMetAt FROM SavedPlayers WHERE puuid = ?1 AND selfPuuid = ?2
                 AND region = 'TENCENT' AND rsoPlatformId = 'HN2'",
                params![PLAYER, OWNER],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert!(!new_row.0.is_empty());
        assert_eq!(new_row.1, None);
    }

    #[test]
    fn clearing_an_absent_note_does_not_create_a_saved_player_or_encounter() {
        let db = fixture();
        db.set_player_note(OWNER, PLAYER, "TENCENT", "HN1", None)
            .unwrap();
        let counts: (i64, i64) = db.connection
            .query_row(
                "SELECT (SELECT count(*) FROM SavedPlayers), (SELECT count(*) FROM EncounteredGames)",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(counts, (0, 0));
    }

    #[test]
    fn accepts_500_unicode_characters_and_rejects_unsafe_notes_or_keys() {
        let db = fixture();
        let note = "🏆".repeat(500);
        db.set_player_note(OWNER, PLAYER, "TENCENT", "HN1", Some(&note))
            .unwrap();
        for invalid in [
            "",
            "nul\0",
            "carriage\rreturn",
            "delete\u{7f}",
            "nel\u{85}",
            &"🏆".repeat(501),
        ] {
            assert!(db
                .set_player_note(OWNER, PLAYER, "TENCENT", "HN1", Some(invalid))
                .is_err());
        }
        for (owner, player, region, platform) in [
            (OWNER, OWNER, "TENCENT", "HN1"),
            (OWNER, &OWNER.to_ascii_uppercase(), "TENCENT", "HN1"),
            ("invalid", PLAYER, "TENCENT", "HN1"),
            (
                OWNER,
                "00000000-0000-0000-0000-000000000000",
                "TENCENT",
                "HN1",
            ),
            (OWNER, PLAYER, "", "HN1"),
            (OWNER, PLAYER, "TENCENT", ""),
            (OWNER, PLAYER, "TENCENT", " HN1"),
            (OWNER, PLAYER, "TENCENT", "HN1\0"),
        ] {
            assert!(db.player_note(owner, player, region, platform).is_err());
            assert!(db
                .set_player_note(owner, player, region, platform, None)
                .is_err());
        }
        assert_eq!(
            db.player_note(OWNER, PLAYER, "TENCENT", "HN1").unwrap(),
            Some(note)
        );
    }
}

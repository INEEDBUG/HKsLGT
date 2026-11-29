pub mod aram_queue;
pub mod auto_select;
pub mod lcu_lockfile;
pub mod league_session;
pub mod profile_database;
pub mod profile_location;
pub mod profile_migration;
pub mod profile_path;
pub mod profile_snapshot;
pub mod resg;
pub mod shell_preferences;
pub mod update;
pub mod window_demand;

/// The local client can anonymize player IDs with an empty or all-zero value.
pub fn known_puuid(puuid: Option<&str>) -> Option<&str> {
    puuid.filter(|puuid| !puuid.is_empty() && *puuid != "00000000-0000-0000-0000-000000000000")
}

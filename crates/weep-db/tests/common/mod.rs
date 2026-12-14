//! What the tests against DuckDB share: its library, found as WEEP finds it.

/// Whether DuckDB's library is here (`weep_db::library`): on the system's
/// library path (`LD_LIBRARY_PATH` may name its folder), or, with
/// `WEEP_TEST_DUCKDB_INSTALL=1`, the pinned release installed through
/// `library::install` into `weep-test-duckdb` under the temporary folder
/// (one download of some 30 MB, kept for the next run). Without either,
/// DuckDB's tests say so and pass without running.
pub fn duckdb() -> bool {
    if std::env::var_os("WEEP_TEST_DUCKDB_INSTALL").is_some_and(|v| v == "1") {
        let own = std::env::temp_dir().join("weep-test-duckdb");
        weep_db::library::set_folder(own.clone());
        if weep_db::library::load().is_err() {
            weep_db::library::install(&own).expect("DuckDB's release installs");
        }
    }
    match weep_db::library::load() {
        Ok(_) => true,
        Err(missing) => {
            eprintln!("skipped, DuckDB's tests: {missing}");
            false
        }
    }
}

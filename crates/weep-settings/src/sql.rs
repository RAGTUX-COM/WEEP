//! The databases pack's keys for a `.sql` file (revisit step 10), all
//! WEEP's own: Fleet has no database tools. The DataGrip extension for VS
//! Code has the same switches under its own names; WEEP's defaults are its.

use crate::Settings;

impl Settings {
    /// `weep.database.runFileOutsideStatement`: `weep/database/run` with the
    /// caret in no statement runs the whole file, up to the first error.
    /// Default false: such a run sends nothing.
    pub fn weep_database_run_file_outside_statement(&self) -> bool {
        self.bool("weep.database.runFileOutsideStatement")
            .unwrap_or(false)
    }

    /// `weep.database.hints.insertValues`: in `INSERT ... VALUES`, the
    /// target column's name before each value. Default true.
    pub fn weep_database_hints_insert_values(&self) -> bool {
        self.bool("weep.database.hints.insertValues")
            .unwrap_or(true)
    }

    /// `weep.database.hints.insertSelect`: in `INSERT ... SELECT`, the
    /// target column's name before each select item. Default true.
    pub fn weep_database_hints_insert_select(&self) -> bool {
        self.bool("weep.database.hints.insertSelect")
            .unwrap_or(true)
    }

    /// `weep.database.hints.star`: after `*` and `t.*`, the columns it
    /// stands for. Default true.
    pub fn weep_database_hints_star(&self) -> bool {
        self.bool("weep.database.hints.star").unwrap_or(true)
    }

    /// `weep.database.hints.setOperations`: in a `UNION`, `INTERSECT` or
    /// `EXCEPT`, the first branch's column names beside the later
    /// branches' items. Default true.
    pub fn weep_database_hints_set_operations(&self) -> bool {
        self.bool("weep.database.hints.setOperations")
            .unwrap_or(true)
    }

    /// `weep.database.hints.innerJoin`: after an inner `JOIN`, how many
    /// rows of each side a row of the other meets. Default true.
    pub fn weep_database_hints_inner_join(&self) -> bool {
        self.bool("weep.database.hints.innerJoin").unwrap_or(true)
    }

    /// `weep.database.hints.leftJoin`: the same after a `LEFT JOIN`.
    pub fn weep_database_hints_left_join(&self) -> bool {
        self.bool("weep.database.hints.leftJoin").unwrap_or(true)
    }

    /// `weep.database.hints.rightJoin`: the same after a `RIGHT JOIN`.
    pub fn weep_database_hints_right_join(&self) -> bool {
        self.bool("weep.database.hints.rightJoin").unwrap_or(true)
    }

    /// `weep.database.hints.fullJoin`: the same after a `FULL JOIN`.
    pub fn weep_database_hints_full_join(&self) -> bool {
        self.bool("weep.database.hints.fullJoin").unwrap_or(true)
    }
}

#[cfg(test)]
mod tests {
    use crate::Settings;

    #[test]
    fn defaults_and_overrides() {
        let s = Settings::parse("{}").unwrap();
        assert!(!s.weep_database_run_file_outside_statement());
        assert!(s.weep_database_hints_insert_values());
        assert!(s.weep_database_hints_insert_select());
        assert!(s.weep_database_hints_star());
        assert!(s.weep_database_hints_set_operations());
        assert!(s.weep_database_hints_inner_join());
        assert!(s.weep_database_hints_left_join());
        assert!(s.weep_database_hints_right_join());
        assert!(s.weep_database_hints_full_join());
        let s = Settings::parse(
            r#"{"weep.database.runFileOutsideStatement": true, "weep.database.hints.star": false,
                "weep.database.hints.setOperations": false, "weep.database.hints.leftJoin": false}"#,
        )
        .unwrap();
        assert!(s.weep_database_run_file_outside_statement());
        assert!(!s.weep_database_hints_star());
        assert!(!s.weep_database_hints_set_operations());
        assert!(s.weep_database_hints_insert_values());
        assert!(!s.weep_database_hints_left_join());
        assert!(s.weep_database_hints_full_join());
    }
}

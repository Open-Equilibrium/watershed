use rusqlite::{Connection, OptionalExtension, Params, Row};

pub(crate) fn failed(error: rusqlite::Error) -> String {
    format!("The Meta-Harness store failed: {error}")
}

pub(crate) trait Database {
    fn changed(&self, sql: &str, params: impl Params) -> Result<usize, String>;

    fn run(&self, sql: &str, params: impl Params) -> Result<(), String> {
        self.changed(sql, params).map(drop)
    }

    fn one<T>(
        &self,
        sql: &str,
        params: impl Params,
        read: impl FnOnce(&Row<'_>) -> rusqlite::Result<T>,
    ) -> Result<T, String>;

    fn found<T>(
        &self,
        sql: &str,
        params: impl Params,
        read: impl FnOnce(&Row<'_>) -> rusqlite::Result<T>,
    ) -> Result<Option<T>, String>;

    fn all<T, C: FromIterator<T>>(
        &self,
        sql: &str,
        params: impl Params,
        read: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
    ) -> Result<C, String>;
}

impl Database for Connection {
    fn changed(&self, sql: &str, params: impl Params) -> Result<usize, String> {
        self.execute(sql, params).map_err(failed)
    }

    fn one<T>(
        &self,
        sql: &str,
        params: impl Params,
        read: impl FnOnce(&Row<'_>) -> rusqlite::Result<T>,
    ) -> Result<T, String> {
        self.query_row(sql, params, read).map_err(failed)
    }

    fn found<T>(
        &self,
        sql: &str,
        params: impl Params,
        read: impl FnOnce(&Row<'_>) -> rusqlite::Result<T>,
    ) -> Result<Option<T>, String> {
        self.query_row(sql, params, read).optional().map_err(failed)
    }

    fn all<T, C: FromIterator<T>>(
        &self,
        sql: &str,
        params: impl Params,
        read: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
    ) -> Result<C, String> {
        let mut query = self.prepare(sql).map_err(failed)?;
        let rows = query.query_map(params, read).map_err(failed)?;
        rows.collect::<Result<_, _>>().map_err(failed)
    }
}

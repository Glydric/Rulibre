//! The SQLite functions a Calibre library depends on.
//!
//! Calibre registers these on every connection it opens, and its *triggers and
//! views call them*: `books_insert_trg` runs `title_sort()` and `uuid4()`, the
//! `meta` view uses `sortconcat`/`concat`, the tag browser views use
//! `books_list_filter`. A plain SQLite client that writes into `books` without
//! them gets `no such function: title_sort`.
//!
//! So Rulibre registers its own implementations with the same names and the
//! same meaning. They are reimplemented from the behaviour those triggers need,
//! not copied from Calibre.

use rusqlite::{
    Connection,
    functions::{Aggregate, Context, FunctionFlags},
};

use super::text;

/// Registers every function a Calibre library's triggers and views reference.
pub fn register(conn: &Connection) -> rusqlite::Result<()> {
    let flags = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC;

    // `title_sort(NEW.title)`: no language argument in the trigger, so the
    // default (English) article list applies, as it does in Calibre.
    conn.create_scalar_function("title_sort", 1, flags, |ctx| {
        let title: String = ctx.get(0)?;
        Ok(text::title_sort(&title, None))
    })?;

    // `author_to_author_sort(name)`, used by some views and templates.
    conn.create_scalar_function("author_to_author_sort", 1, flags, |ctx| {
        let author: String = ctx.get(0)?;
        Ok(text::author_sort(&author))
    })?;

    // `uuid4()`: a fresh random UUID, as `books_insert_trg` writes into
    // `books.uuid`.
    conn.create_scalar_function("uuid4", 0, FunctionFlags::SQLITE_UTF8, |_ctx| {
        Ok(super::uuid::random())
    })?;

    // `books_list_filter(book)` guards the *filtered* tag browser views; those
    // are only created for a restricted library, and a plain "match everything"
    // is the correct behaviour when there is no restriction.
    conn.create_scalar_function("books_list_filter", 1, FunctionFlags::SQLITE_UTF8, |_ctx| {
        Ok(1i64)
    })?;

    // `concat(value)`: joins the values of a group with ", ".
    conn.create_aggregate_function("concat", 1, FunctionFlags::SQLITE_UTF8, Concat(", "))?;
    // `sortconcat(ndx, value)`: joins values ordered by their index.
    conn.create_aggregate_function(
        "sortconcat",
        2,
        FunctionFlags::SQLITE_UTF8,
        SortedConcat(", "),
    )?;
    conn.create_aggregate_function(
        "sortconcat_bar",
        2,
        FunctionFlags::SQLITE_UTF8,
        SortedConcat("|"),
    )?;
    conn.create_aggregate_function(
        "sortconcat_amper",
        2,
        FunctionFlags::SQLITE_UTF8,
        SortedConcat("&"),
    )?;
    // `identifiers_concat(type, value)`: "isbn:1234,doi:10.1/x".
    conn.create_aggregate_function(
        "identifiers_concat",
        2,
        FunctionFlags::SQLITE_UTF8,
        IdentifiersConcat,
    )?;
    // `aum_sortconcat(ndx, author, sort, link)`: the author sort map.
    conn.create_aggregate_function(
        "aum_sortconcat",
        4,
        FunctionFlags::SQLITE_UTF8,
        AumSortedConcat,
    )?;

    Ok(())
}

/// `concat()`: every non-null value, in row order.
#[derive(Default)]
struct Concat(&'static str);

impl Aggregate<Vec<String>, Option<String>> for Concat {
    fn init(&self, _ctx: &mut Context<'_>) -> rusqlite::Result<Vec<String>> {
        Ok(Vec::new())
    }

    fn step(&self, ctx: &mut Context<'_>, acc: &mut Vec<String>) -> rusqlite::Result<()> {
        if let Ok(value) = ctx.get::<String>(0) {
            acc.push(value);
        }
        Ok(())
    }

    fn finalize(
        &self,
        _ctx: &mut Context<'_>,
        acc: Option<Vec<String>>,
    ) -> rusqlite::Result<Option<String>> {
        let Some(values) = acc.filter(|v| !v.is_empty()) else {
            return Ok(None);
        };
        Ok(Some(values.join(self.0)))
    }
}

/// `sortconcat(ndx, value)`: values joined in ascending `ndx` order.
#[derive(Default)]
struct SortedConcat(&'static str);

impl Aggregate<Vec<(i64, String)>, Option<String>> for SortedConcat {
    fn init(&self, _ctx: &mut Context<'_>) -> rusqlite::Result<Vec<(i64, String)>> {
        Ok(Vec::new())
    }

    fn step(&self, ctx: &mut Context<'_>, acc: &mut Vec<(i64, String)>) -> rusqlite::Result<()> {
        let index: i64 = ctx.get(0)?;
        if let Ok(value) = ctx.get::<String>(1) {
            acc.push((index, value));
        }
        Ok(())
    }

    fn finalize(
        &self,
        _ctx: &mut Context<'_>,
        acc: Option<Vec<(i64, String)>>,
    ) -> rusqlite::Result<Option<String>> {
        let Some(mut values) = acc.filter(|v| !v.is_empty()) else {
            return Ok(None);
        };
        values.sort_by_key(|(index, _)| *index);
        let joined = values
            .into_iter()
            .map(|(_, value)| value)
            .collect::<Vec<_>>()
            .join(self.0);
        Ok(Some(joined))
    }
}

/// `identifiers_concat(type, value)`: "isbn:1234,doi:10.1/x".
struct IdentifiersConcat;

impl Aggregate<Vec<String>, String> for IdentifiersConcat {
    fn init(&self, _ctx: &mut Context<'_>) -> rusqlite::Result<Vec<String>> {
        Ok(Vec::new())
    }

    fn step(&self, ctx: &mut Context<'_>, acc: &mut Vec<String>) -> rusqlite::Result<()> {
        let kind: String = ctx.get(0)?;
        let value: String = ctx.get(1)?;
        acc.push(format!("{kind}:{value}"));
        Ok(())
    }

    fn finalize(
        &self,
        _ctx: &mut Context<'_>,
        acc: Option<Vec<String>>,
    ) -> rusqlite::Result<String> {
        Ok(acc.unwrap_or_default().join(","))
    }
}

/// `aum_sortconcat(ndx, author, sort, link)`: `author:::sort:::link` entries,
/// joined with `:#:` in `ndx` order.
struct AumSortedConcat;

impl Aggregate<Vec<(i64, String)>, Option<String>> for AumSortedConcat {
    fn init(&self, _ctx: &mut Context<'_>) -> rusqlite::Result<Vec<(i64, String)>> {
        Ok(Vec::new())
    }

    fn step(&self, ctx: &mut Context<'_>, acc: &mut Vec<(i64, String)>) -> rusqlite::Result<()> {
        let index: i64 = ctx.get(0)?;
        if let Ok(author) = ctx.get::<String>(1) {
            let sort = ctx.get::<String>(2).unwrap_or_default();
            let link = ctx.get::<String>(3).unwrap_or_default();
            acc.push((index, format!("{author}:::{sort}:::{link}")));
        }
        Ok(())
    }

    fn finalize(
        &self,
        _ctx: &mut Context<'_>,
        acc: Option<Vec<(i64, String)>>,
    ) -> rusqlite::Result<Option<String>> {
        let Some(mut values) = acc.filter(|v| !v.is_empty()) else {
            return Ok(None);
        };
        if values.len() == 1 {
            return Ok(values.pop().map(|(_, value)| value));
        }
        values.sort_by_key(|(index, _)| *index);
        Ok(Some(
            values
                .into_iter()
                .map(|(_, value)| value)
                .collect::<Vec<_>>()
                .join(":#:"),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn connection() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        register(&conn).unwrap();
        conn
    }

    #[test]
    fn title_sort_is_available_to_sql() {
        let conn = connection();
        let sorted: String = conn
            .query_row("SELECT title_sort('The Hobbit')", [], |r| r.get(0))
            .unwrap();
        assert_eq!(sorted, "Hobbit, The");
    }

    #[test]
    fn uuid4_looks_like_a_uuid() {
        let conn = connection();
        let uuid: String = conn.query_row("SELECT uuid4()", [], |r| r.get(0)).unwrap();
        assert!(text::looks_like_uuid(&uuid), "{uuid}");
        let other: String = conn.query_row("SELECT uuid4()", [], |r| r.get(0)).unwrap();
        assert_ne!(uuid, other);
    }

    #[test]
    fn concat_joins_in_row_order() {
        let conn = connection();
        let joined: Option<String> = conn
            .query_row(
                "WITH t(v) AS (VALUES ('a'), ('b'), ('c')) SELECT concat(v) FROM t",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(joined.as_deref(), Some("a, b, c"));

        let empty: Option<String> = conn
            .query_row("SELECT concat(v) FROM (SELECT 1 AS v WHERE 0)", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(empty, None);
    }

    #[test]
    fn sortconcat_orders_by_index() {
        let conn = connection();
        let joined: String = conn
            .query_row(
                "WITH t(i, v) AS (VALUES (2, 'second'), (1, 'first'), (3, 'third')) \
                 SELECT sortconcat(i, v) FROM t",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(joined, "first, second, third");
    }

    #[test]
    fn identifiers_concat_pairs_type_and_value() {
        let conn = connection();
        let joined: String = conn
            .query_row(
                "WITH t(k, v) AS (VALUES ('isbn', '123'), ('doi', '10.1/x')) \
                 SELECT identifiers_concat(k, v) FROM t",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(joined, "isbn:123,doi:10.1/x");
    }

    #[test]
    fn aum_sortconcat_keeps_index_order() {
        let conn = connection();
        let joined: String = conn
            .query_row(
                "WITH t(i, a, s, l) AS (VALUES (2, 'B', 'B, B', ''), (1, 'A', 'A, A', '')) \
                 SELECT aum_sortconcat(i, a, s, l) FROM t",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(joined, "A:::A, A::::#:B:::B, B:::");
    }
}

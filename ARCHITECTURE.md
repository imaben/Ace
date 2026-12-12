# Ace Architecture

```
ace-app  ->  ace-ui (GPUI desktop app)
         ->  ace-sync (schema diff, data comparison and execution)
         ->  ace-mcp / ace-bundle / ace-io / ace-store / ace-net
         ->  ace-driver <- ace-mysql | ace-postgres | ace-sqlite
         ->  ace-sql / ace-core
```

The crate layout is stable. New engines should implement `ace-driver` and
extend the dialect-aware helpers in `ace-sql`; do not add a per-engine UI crate.

## Session model

Each main window can hold several `WorkspaceTab`s. A tab is either a connection
form (`ConnectionDraft`) or a live `WorkspaceSession` backed by
`Arc<dyn Connection>`. All database I/O runs on Tokio; the GPUI layer mutates
view state when those tasks complete.

`WorkspaceSession.current_db` is the connected database (`datname` on
PostgreSQL). `WorkspaceSession.current_schema` is the object namespace used for
metadata, DDL qualification, and autocomplete: a MySQL/MariaDB database, the
PostgreSQL schema (`public` by default), or SQLite `main`. Switching database
uses `USE` on MySQL/MariaDB and opens a new connection on PostgreSQL.

## Driver contract

`ace-driver::Connection` covers:

- metadata (databases, tables, columns, indexes, FKs, triggers)
- execute / stream / cancel
- process list, variables, users
- capability flags via `Dialect`

UI never concatenates SQL; it asks `Dialect` or `ace-sql::ddl`. Table and
column forms are described by `ace-sql::schema` and rendered by the GUI;
remaining structure statements (indexes, foreign keys, triggers, rename,
drop/truncate, create/drop database, comments) are also generated per
`EngineKind`.

For PostgreSQL, `list_objects` / `table_meta` take a schema, not a database
name.

## Compatibility

The desktop sync workspace tab reserves two private driver connections. A reviewed
plan owns the connection pair and the metadata used for comparison. Data
comparison merges integer-key pages and retains counts, samples and a digest.
Writes use Connection::execute_bound inside a target transaction per table.
DDL is applied separately and may commit each statement. The sync UI never
executes arbitrary edited preview text.

- Favorites JSON (native) + Sequel Ace/Pro plist import (`ace-io`)
- Session `.ace.json` + `.spf` import
- Bundle `.saBundle` / `command.plist`
- Editor themes (TOML + `.spTheme` stub)

## Current UI surface

The desktop app is a GPUI window (`ace-ui::gui`) with a connection screen and a
multi-tab workspace (structure, content, query, and related tools). An
interactive CLI shell (`ace connect <url>`) still exists beside it and uses
`ace-ui::views` plus `AppState`; that stack is not the GUI session model.

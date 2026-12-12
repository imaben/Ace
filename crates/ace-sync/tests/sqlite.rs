use ace_core::{ConnectionInfo, EngineKind, Value};
use ace_driver::CancelToken;
use ace_sync::{Endpoint, Mode, Pair, Plan};
use std::sync::Arc;

async fn db() -> Endpoint {
    let info = ConnectionInfo {
        engine: EngineKind::Sqlite,
        database: Some(":memory:".into()),
        ..Default::default()
    };
    Endpoint {
        conn: Arc::new(ace_sqlite::SqliteConnection::connect(&info).await.unwrap()),
        schema: "main".into(),
    }
}
async fn sql(db: &Endpoint, s: &str) -> Vec<Vec<Value>> {
    db.conn
        .execute(s, Default::default(), Default::default())
        .await
        .unwrap()
        .rows
}
async fn plan(p: &Pair, m: Mode) -> Plan {
    p.compare(&["order".into()], m, &CancelToken::new(), |_| {})
        .await
        .unwrap()
}
async fn run(p: Plan) {
    p.apply(&CancelToken::new(), |_| {}).await.unwrap()
}

#[tokio::test]
async fn structure_then_data() {
    let (a, b) = (db().await, db().await);
    let p = Pair::new(a.clone(), b.clone()).await.unwrap();
    sql(
        &a,
        "CREATE TABLE [order](id INTEGER PRIMARY KEY AUTOINCREMENT, [desc] TEXT, payload BLOB)",
    )
    .await;
    sql(&a, "CREATE INDEX ix ON [order]([desc] DESC)").await;
    let mut preview = plan(&p, Mode::Structure).await;
    assert_eq!(preview.tables()[0].ddl.len(), 2);
    preview.toggle(0, 0);
    assert!(!preview.pending());
    assert!(preview.sql().is_empty());
    preview.toggle(0, 1);
    assert!(preview.sql().contains("CREATE TABLE"));
    assert!(preview.sql().contains("CREATE INDEX"));
    assert!(b.conn.list_objects("main").await.unwrap().is_empty());
    run(preview).await;
    assert!(!plan(&p, Mode::Structure).await.pending());
    sql(&a, "ALTER TABLE [order] ADD COLUMN note TEXT").await;
    run(plan(&p, Mode::Structure).await).await;
    sql(&a,"WITH RECURSIVE s(x) AS (VALUES(-10) UNION ALL SELECT x+1 FROM s WHERE x<320) INSERT INTO [order] SELECT x,'a''b',X'00FFFF',NULL FROM s").await;
    sql(
        &b,
        "INSERT INTO [order] VALUES (3,'different',NULL,''),(400,'keep',NULL,NULL)",
    )
    .await;
    let preview = plan(&p, Mode::Insert).await;
    let c = preview.tables()[0].counts.as_ref().unwrap();
    assert_eq!((c.insert, c.update, c.keep), (330, 1, 1));
    assert!(c
        .insert_sql
        .as_ref()
        .unwrap()
        .contains("VALUES (?, ?, ?, ?)"));
    assert!(!c.update_sql.as_ref().unwrap().contains("different"));
    run(preview).await;
    assert!(!plan(&p, Mode::Insert).await.pending());
    assert!(plan(&p, Mode::Merge).await.pending());
    run(plan(&p, Mode::Merge).await).await;
    assert!(!plan(&p, Mode::Merge).await.pending());
    assert_eq!(
        sql(&b, "SELECT [desc],payload,note FROM [order] WHERE id=3").await[0],
        vec![
            Value::String("a'b".into()),
            Value::Bytes(vec![0, 255, 255]),
            Value::Null
        ]
    );
    assert_eq!(
        sql(&b, "SELECT [desc] FROM [order] WHERE id=400").await[0][0].as_str(),
        Some("keep")
    );
}

#[tokio::test]
async fn conflicts_cancellation_and_rollback() {
    let (a, b) = (db().await, db().await);
    let p = Pair::new(a.clone(), b.clone()).await.unwrap();
    for end in [&a, &b] {
        sql(
            end,
            "CREATE TABLE [order](id INTEGER PRIMARY KEY,v TEXT UNIQUE ON CONFLICT REPLACE)",
        )
        .await;
    }
    sql(&a, "INSERT INTO [order] VALUES(1,'a'),(2,'b')").await;
    let stale = plan(&p, Mode::Merge).await;
    sql(&b, "INSERT INTO [order] VALUES(3,'b')").await;
    assert!(stale
        .apply(&Default::default(), |_| {})
        .await
        .unwrap_err()
        .to_string()
        .contains("changed"));
    let conflict = plan(&p, Mode::Merge).await;
    assert!(conflict.apply(&Default::default(), |_| {}).await.is_err());
    assert_eq!(
        sql(&b, "SELECT id FROM [order]").await,
        vec![vec![Value::I64(3)]]
    );
    let token = CancelToken::new();
    token.cancel();
    assert!(plan(&p, Mode::Insert)
        .await
        .apply(&token, |_| {})
        .await
        .is_err());
    sql(
        &b,
        "CREATE TRIGGER tr AFTER INSERT ON [order] BEGIN SELECT 1; END",
    )
    .await;
    assert!(plan(&p, Mode::Insert).await.tables()[0].blocked.is_some());
}

#[tokio::test]
async fn rejects_same_connection_and_missing_key() {
    let (a, b) = (db().await, db().await);
    assert!(Pair::new(a.clone(), a.clone()).await.is_err());
    for e in [&a, &b] {
        sql(e, "CREATE TABLE [order](v TEXT)").await;
    }
    let p = Pair::new(a, b).await.unwrap();
    let t = plan(&p, Mode::Merge).await;
    assert!(!t.pending());
    assert!(t.tables()[0].blocked.is_some());
}

#[tokio::test]
async fn foreign_keys_are_ordered_and_cycles_are_blocked() {
    let (a, b) = (db().await, db().await);
    for e in [&a, &b] {
        sql(e, "CREATE TABLE parent(id INTEGER PRIMARY KEY)").await;
        sql(
            e,
            "CREATE TABLE child(id INTEGER PRIMARY KEY,p INTEGER REFERENCES parent(id))",
        )
        .await;
        sql(
            e,
            "CREATE TABLE tree(id INTEGER PRIMARY KEY,p INTEGER REFERENCES tree(id))",
        )
        .await;
    }
    sql(&a, "INSERT INTO parent VALUES(1)").await;
    sql(&a, "INSERT INTO child VALUES(2,1)").await;
    sql(&a, "INSERT INTO tree VALUES(1,NULL)").await;
    let p = Pair::new(a, b.clone()).await.unwrap();
    let preview = p
        .compare(
            &["child".into(), "tree".into(), "parent".into()],
            Mode::Insert,
            &Default::default(),
            |_| {},
        )
        .await
        .unwrap();
    assert_eq!(preview.tables()[0].name, "parent");
    assert!(preview.tables()[2].blocked.is_some());
    run(preview).await;
    assert_eq!(sql(&b, "SELECT p FROM child").await[0][0], Value::I64(1));
    assert!(sql(&b, "SELECT * FROM tree").await.is_empty());
}

#[tokio::test]
async fn stale_ddl_is_not_executed() {
    let (a, b) = (db().await, db().await);
    let p = Pair::new(a.clone(), b.clone()).await.unwrap();
    sql(
        &a,
        "CREATE TABLE [order](id INTEGER PRIMARY KEY, title TEXT)",
    )
    .await;
    sql(&b, "CREATE TABLE [order](id INTEGER PRIMARY KEY)").await;
    let preview = plan(&p, Mode::Structure).await;
    sql(&b, "ALTER TABLE [order] ADD COLUMN private TEXT").await;
    assert!(preview.apply(&Default::default(), |_| {}).await.is_err());
    assert_eq!(
        b.conn
            .table_meta("main", "order")
            .await
            .unwrap()
            .columns
            .len(),
        2
    );
}

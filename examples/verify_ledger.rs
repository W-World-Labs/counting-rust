use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};
fn main() {
    let db = Database::open(std::env::args().nth(1).unwrap()).unwrap();
    let table: TableDefinition<&str, &str> = TableDefinition::new("counting-v1");
    let read = db.begin_read().unwrap();
    let t = read.open_table(table).unwrap();
    for field in ["@", "benchmark"] {
        let k = format!("vcount:r1:counts\0{}", field);
        assert_eq!(t.get(k.as_str()).unwrap().unwrap().value(), "3228");
    }
    for item in t.iter().unwrap() {
        let (key, value) = item.unwrap();
        if key.value().starts_with("vcount:r1:requests\0") && !key.value().ends_with("seq") {
            let row: serde_json::Value = serde_json::from_str(value.value()).unwrap();
            assert!(matches!(
                row["path"].as_str(),
                Some("/" | "/a/benchmark.gif")
            ));
            println!(
                "{}",
                serde_json::json!({"method":row["method"],"status":row["status"],"path":row["path"],"request_id":row["request_id"]})
            );
        }
    }
}

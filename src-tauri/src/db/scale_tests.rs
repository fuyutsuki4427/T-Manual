use super::*;
use std::time::Instant;

fn measure<T>(label: &str, mut operation: impl FnMut() -> T) {
    let mut samples = Vec::new();
    for _ in 0..5 {
        let start = Instant::now();
        let result = operation();
        samples.push(start.elapsed().as_micros());
        std::hint::black_box(result);
    }
    samples.sort();
    println!("{label} median={} us, samples={samples:?}", samples[2]);
}

#[test]
#[ignore = "synthetic performance fixture; run separately with --ignored --nocapture"]
fn library_scale() {
    let dir = TestDir::new();
    let path = dir.path().join("scale.db");
    let db = Database::open(&path).unwrap();
    let conn = db.connection().unwrap();
    let tx = conn.unchecked_transaction().unwrap();
    tx.execute_batch(
        "WITH RECURSIVE seq(i) AS (VALUES(2) UNION ALL SELECT i+1 FROM seq WHERE i<6)
         INSERT INTO platforms(id,name,sort_order,created_at,updated_at)
         SELECT i,'P'||i,i,'a','a' FROM seq;
         WITH RECURSIVE seq(i) AS (VALUES(0) UNION ALL SELECT i+1 FROM seq WHERE i<5999)
         INSERT INTO nodes(id,parent_id,platform_id,sort_order,title,created_at,updated_at)
         SELECT i+1,CASE WHEN i%10<>0 THEN i-i%10+1 END,1+i/1000,
                CASE WHEN i%10=0 THEN i%1000/10 ELSE i%10-1 END,'Chapter '||i,'a','a' FROM seq;
         WITH RECURSIVE seq(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM seq WHERE i<200)
         INSERT INTO presets(id,name,created_at,updated_at) SELECT i,'Preset '||i,'a','a' FROM seq;
         INSERT INTO variable_defs(id,key,label,default_value,created_at,updated_at)
         SELECT id,'v'||id,'V'||id,'A','a','a' FROM presets WHERE id<=40;
         INSERT INTO preset_values SELECT p.id,v.id,'B' FROM presets p CROSS JOIN variable_defs v;",
    )
    .unwrap();
    let picture = [0x7f, 0x00, 0x5c, 0x7d].repeat(1024);
    for i in 1..=2000 {
        let header = format!(r"{{\rtf1\ansi Model {i} {{\pict\bin4096 ");
        let raw = [header.as_bytes(), &picture, b"}}"].concat();
        let hash = hex::encode(Sha256::digest(&raw));
        storage::insert_blob(&tx, &hash, &raw, "a").unwrap();
        tx.execute(
            "INSERT INTO fragments(node_id,lang,raw_rtf,content_hash,parser_version,plain_text,
                                   rtf_meta_json,created_at,updated_at)
             SELECT ?1,code,x'',?2,?3,'Model '||?1,'{\"editable\":true}','a','a'
             FROM languages WHERE code IN ('zh','en','fr')",
            params![i, hash, PARSER_VERSION],
        )
        .unwrap();
    }
    tx.commit().unwrap();
    drop(db);
    let ids: Vec<_> = (1..=300).collect();
    measure("reopen", || Database::open(&path).unwrap());
    let mut db = Database::open(&path).unwrap();
    measure("list nodes", || {
        let nodes = db.list_nodes_for_lang(Some("en")).unwrap();
        assert_eq!(nodes.len(), 6000);
        assert_eq!(nodes[0].available_langs.len(), 3);
        assert_eq!(nodes.iter().filter(|n| n.has_fragment).count(), 2000);
    });
    measure("list presets", || {
        let presets = db.list_presets().unwrap();
        assert_eq!(presets.len(), 200);
        assert!(presets.iter().all(|preset| preset.values.len() == 40));
    });
    measure("preview", || {
        let preview = db.preview_manual_assembly(&ids, Some(1), None).unwrap();
        assert_eq!(preview.total_chapters, 300);
        assert!(preview.ok);
    });
    measure("recapture", || {
        db.save_fragment(1, br"{\rtf1 Updated}", None, vec![], vec![])
            .unwrap();
    });
    let zip = dir.path().join("backup.zip");
    measure("backup", || db.export_backup_zip(&zip).unwrap());
    measure("restore", || db.import_backup_zip(&zip).unwrap());
    println!("db_bytes={}", fs::metadata(path).unwrap().len());
    assert_eq!(db.raw_fragment(1).unwrap(), br"{\rtf1 Updated}");
}

//! Read-only check by the staged CLI after the predecessor creates a managed snapshot.
use super::*;

fn mismatch() -> CoreError {
    err("ERR_STALE_REVISION", "升级备份、收据或台账内容不一致")
}

// Compare rows in key order without loading a whole catalog into memory.
fn compare(live: &Connection, copy: &Connection, sql: &str) -> R<()> {
    let mut a = live.prepare(sql)?;
    let mut b = copy.prepare(sql)?;
    let mut left = a.query([])?;
    let mut right = b.query([])?;
    loop {
        match (left.next()?, right.next()?) {
            (None, None) => return Ok(()),
            (Some(l), Some(r)) => {
                for i in 0..l.as_ref().column_count() {
                    if l.get_ref(i)? != r.get_ref(i)? {
                        return Err(mismatch());
                    }
                }
            }
            _ => return Err(mismatch()),
        }
    }
}

pub(super) fn verify(dir: &Path, id: &str) -> R<Value> {
    let path = snap(dir, id)?;
    let live = connection(dir, false)?;
    live.execute_batch("PRAGMA trusted_schema=OFF; BEGIN")?;
    let (n, manifest, journal, revision): (u64, String, String, i64) = live.query_row(
        "SELECT b.size_bytes,b.manifest_json,j.detail_json,m.global_revision
         FROM backup_records b JOIN operation_journal j ON j.id=b.id AND j.restore_point_id=b.id
         JOIN restore_points p ON p.id=b.id AND p.snapshot_path=b.target_path
         JOIN catalog_meta m ON m.id=1
         WHERE b.id=? AND b.backup_scope='catalog' AND j.operation_type='snapshot'
         AND j.status='completed' AND b.target_path=?",
        params![id, path.to_str().ok_or_else(mismatch)?],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    let receipt: Value = serde_json::from_str(&manifest).map_err(|_| mismatch())?;
    let seal: Value = serde_json::from_str(&journal).map_err(|_| mismatch())?;
    let (size, digest, identity) = digest_bound(&path, None, Some(&seal["identity"]))?;
    if n != size || seal["bytes"] != n || seal["sha256"] != digest
        || receipt["sha256"] != digest || receipt["identity"] != identity
        || receipt["catalog_revision"] != revision || receipt["managed_snapshot"] != true
        || receipt["scope"] != "catalog" || receipt["format"] != "sqlite"
    {
        return Err(mismatch());
    }
    // A sealed WAL-mode snapshot must never acquire SQLite companions.
    let name = path.to_str().ok_or_else(mismatch)?.replace('%', "%25")
        .replace('?', "%3F").replace('#', "%23");
    #[cfg(windows)]
    let name = format!("/{}", name.replace('\\', "/"));
    let copy = Connection::open_with_flags(
        format!("file:{name}?immutable=1"),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    copy.pragma_update(None, "trusted_schema", false)?;
    if migration::validate_header(&copy)? != migration::CURRENT
        || migration::validate_header(&live)? != migration::CURRENT
        || copy.pragma_query_value(None, "quick_check", |r| r.get::<_, String>(0))? != "ok"
    {
        return Err(mismatch());
    }
    for sql in [
        "SELECT global_revision FROM catalog_meta WHERE id=1",
        "SELECT id,quick_note FROM assets ORDER BY id",
        "SELECT provisional_id FROM provisional_shallow_candidates ORDER BY provisional_id",
        "SELECT provisional_id FROM provisional_shallow_file_candidates ORDER BY provisional_id",
        "SELECT * FROM provisional_category_decisions ORDER BY revision",
        "SELECT * FROM provisional_manual_items ORDER BY manual_id",
        "SELECT * FROM provisional_manual_item_decisions ORDER BY revision",
    ] {
        compare(&live, &copy, sql)?;
    }
    if snap(dir, id)? != path || source_identity(&path)? != identity {
        return Err(mismatch());
    }
    Ok(json!({"backup_id":id,"sha256":digest,"bytes":size,"quick_check":"ok","catalog_revision":revision}))
}

"""Anonymous root budget from same-session coverage; stdlib only, read-only."""
import argparse
from collections import Counter
import json
from pathlib import Path
import re
import sqlite3

def collect(db, sessions):
    requested=Counter()
    applied=Counter()
    unknown=Counter()
    seen=set()
    for ref in sessions:
        rid=ref.get("root_id")
        sid=ref.get("scan_id")
        if not all(isinstance(x,str) and re.fullmatch(r"[A-Za-z0-9._:-]{1,128}",x) for x in (rid,sid)):
            raise ValueError("invalid_scope_reference")
        if (rid,sid) in seen:raise ValueError("duplicate_scope_reference")
        seen.add((rid,sid))
        row=db.execute("""SELECT json_extract(s.summary_json,'$.filesystem_budget')
        FROM scan_sessions s
        WHERE s.id=? AND EXISTS(SELECT 1 FROM scan_coverage v WHERE v.scan_id=s.id AND v.root_id=?)
        AND NOT EXISTS(SELECT 1 FROM scan_coverage v WHERE v.scan_id=s.id AND (v.root_id IS NULL OR v.root_id<>?))""",(sid,rid,rid)).fetchone()
        if row is None:
            unknown["session_scope_not_verified"]+=1
            continue
        if row[0] is None:
            unknown["budget_not_recorded"]+=1
            continue
        obj=json.loads(row[0])
        if not isinstance(obj,dict) or obj.get("budget_scope")!="filesystem_only":
            unknown["not_comparable_normal_filesystem_budget"]+=1
            continue
        e,ms,actual=(obj.get(k) for k in ("requested_max_entries","max_ms","effective_max_entries"))
        if not(type(e) is type(ms) is type(actual) is int and 1<=e<=20000 and 1<=ms<=15000 and 0<=actual<=e):
            unknown["budget_record_invalid"]+=1
            continue
        requested[f"{e}_entries_{ms}_ms"]+=1
        applied[f"{actual}_entries_{ms}_ms"]+=1
    return {"schema":"pandian-v55-anonymous-root-budget/1","scope_pairs":len(seen),
        "requested":dict(sorted(requested.items())),"applied":dict(sorted(applied.items())),
        "unknown":dict(sorted(unknown.items())),"counts_use_same_session_root_coverage":True,
        "menu_and_other_providers_not_counted":True}

def main():
    p=argparse.ArgumentParser()
    p.add_argument("--db",type=Path,required=True)
    p.add_argument("--campaign",type=Path,required=True)
    a=p.parse_args()
    try:
        d=a.db.resolve(strict=True)
        if a.db.is_symlink() or d.name!="catalog.sqlite3" or not d.is_file() or any(Path(str(d)+s).exists() for s in ("-wal","-shm","-journal")):
            raise ValueError("requires_closed_catalog")
        if a.campaign.stat().st_size>1024*1024:raise ValueError("campaign_size")
        sessions=json.loads(a.campaign.read_text(encoding="utf-8"))["sessions"]
        if not isinstance(sessions,list) or len(sessions)>10000:raise ValueError("invalid_campaign")
        with sqlite3.connect(d.as_uri()+"?mode=ro",uri=True) as db:
            db.execute("PRAGMA query_only=ON")
            db.execute("BEGIN")
            print(json.dumps(collect(db,sessions),sort_keys=True))
        return 0
    except (ValueError,TypeError,KeyError,sqlite3.Error,OSError):
        print('{"status":"refused","reason":"invalid_local_scope_or_closed_catalog"}')
        return 2
if __name__=="__main__":raise SystemExit(main())

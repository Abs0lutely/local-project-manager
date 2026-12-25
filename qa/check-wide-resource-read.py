from pathlib import Path
import tempfile,sys,json
exe=Path(sys.argv[1]).absolute();q=Path(sys.argv[2]).absolute();sys.path.insert(0,str(q/'pandian-m1-v53-qa/fixture-tests/helpers'));import audit
with tempfile.TemporaryDirectory(prefix="pd-resource-wide-") as t:
 b=Path(t);r=b/'root';r.mkdir()
 for i in range(80):(r/f'weight-{i:03d}.safetensors').write_bytes(b'fixture')
 n=audit.Native(exe,b/'db');rid=n.call('root','add',str(r),'--depth','32')['root_id'];s,*_=n.cycle(rid);sid=s['session_id']
 v=n.call('resource','status',json.dumps({'root_id':rid,'session_id':sid,'include_local_labels':False}))
 size=n.query("SELECT length(json_extract(summary_json,'$.resource_evidence_v68')) FROM scan_sessions WHERE id=?",(sid,))[0][0]
 assert size>8192 and len(v['items'])==80 and v['distinct_logical_bytes']==560 and all(x['label'] is None and x['aliases'] is None for x in v['items'])
 assert n.formal('discovery.list',{'root_id':rid,'session_id':sid,'filter':{}})['total_matches']==0
 print(json.dumps({'actual_resource_rows':80,'receipt_over_8192':True,'receipt_chars':size,'ordinary_discovery_list_still_readable':True,'anonymous_labels_hidden':True,'no_assets':n.query('select count(*) from assets')==[(0,)]},indent=2))

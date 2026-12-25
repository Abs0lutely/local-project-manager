WITH RECURSIVE
args AS (
 SELECT ?1 p, lower(coalesce(json_extract(?1,'$.query'),'')) q,
 lower(coalesce(json_extract(?1,'$.purpose'),'')) purpose,
 coalesce(json_extract(?1,'$.page'),1) page, coalesce(json_extract(?1,'$.page_size'),25) page_size,
 coalesce(json_extract(?1,'$.archive_status'),'active') arch, json_extract(?1,'$.idle_days') idle,
 coalesce(json_extract(?1,'$.usage_status'),'any') usage,
 coalesce(json_extract(?1,'$.favorites_only'),0) favorite,
 coalesce(json_extract(?1,'$.verified_purpose'),0) verified,
 json_extract(?1,'$.min_size_bytes') min_bytes,json_extract(?1,'$.max_size_bytes') max_bytes,
 (json_type(?1,'$.min_size_bytes') IS NOT NULL OR json_type(?1,'$.max_size_bytes') IS NOT NULL) size_requested
),
-- Formal v2 relation orientation: source is parent; target is owned asset.
edges(parent,child) AS MATERIALIZED (
 SELECT DISTINCT source_asset_id,target_asset_id FROM asset_relations
 WHERE relation_type IN ('parent_child','bundled_component') AND target_asset_id IS NOT NULL
),
tops AS MATERIALIZED (
 SELECT a.id FROM assets a WHERE NOT EXISTS(SELECT 1 FROM edges e WHERE e.child=a.id)
),
reach(top,id) AS (
 SELECT id,id FROM tops
 UNION
 SELECT r.top,e.child FROM reach r JOIN edges e ON e.parent=r.id
 LIMIT 1000001
),
attribution AS MATERIALIZED (
 SELECT top,id FROM reach
),
tier AS MATERIALIZED (
 SELECT a.id, x.q,x.purpose,x.usage,x.idle,
   instr(lower(a.display_name),x.q)>0 AND x.q<>'' AS m_name,
   instr(lower(a.primary_purpose),x.q)>0 AND x.q<>'' AS m_purpose,
   x.q<>'' AND EXISTS(SELECT 1 FROM json_each(CASE WHEN json_valid(a.tags_json) THEN a.tags_json ELSE '[]' END) WHERE type='text' AND instr(lower(value),x.q)>0) AS m_tag,
   (coalesce(json_array_length(x.p,'$.delivery_forms'),0)>0 OR coalesce(json_array_length(x.p,'$.health_statuses'),0)>0 OR coalesce(json_array_length(x.p,'$.volumes'),0)>0) AS need_deployment,
   x.p
 FROM assets a CROSS JOIN args x
 WHERE (x.arch<>'active' OR a.archive_status='active')
   AND (x.favorite=0 OR a.is_favorite=1)
   AND (x.verified=0 OR a.purpose_source='user_confirmed')
   AND (x.purpose='' OR instr(lower(a.primary_purpose),x.purpose)>0)
   AND (coalesce(json_array_length(x.p,'$.kinds'),0)=0 OR a.kind IN (SELECT value FROM json_each(x.p,'$.kinds')))
   AND (coalesce(json_array_length(x.p,'$.tags'),0)=0 OR EXISTS(
       SELECT 1 FROM json_each(CASE WHEN json_valid(a.tags_json) THEN a.tags_json ELSE '[]' END)
       WHERE type='text' AND lower(value) IN (SELECT lower(value) FROM json_each(x.p,'$.tags'))))
),
deployed AS MATERIALIZED (
 SELECT d.id, d.asset_id, d.label, d.root_path, d.canonical_path,d.root_dir_file_id,d.volume_id,d.delivery_form,d.revision,d.last_seen_scan_id,d.health_status,
  CASE WHEN length(d.last_verified_run_at) BETWEEN 19 AND 32
       AND replace(substr(d.last_verified_run_at,1,19),' ','T')=strftime('%Y-%m-%dT%H:%M:%S',d.last_verified_run_at,'+0 seconds')
       AND julianday(d.last_verified_run_at) BETWEEN julianday('0001-01-01') AND julianday('now')
       THEN unixepoch(d.last_verified_run_at) END verified_at
 FROM tier t JOIN deployments d ON d.asset_id=t.id
 WHERE d.is_archived=0
   AND (coalesce(json_array_length(t.p,'$.volumes'),0)=0 OR d.volume_id IN (SELECT value FROM json_each(t.p,'$.volumes')))
   AND (coalesce(json_array_length(t.p,'$.health_statuses'),0)=0 OR d.health_status IN (SELECT value FROM json_each(t.p,'$.health_statuses')))
   AND (coalesce(json_array_length(t.p,'$.delivery_forms'),0)=0 OR d.delivery_form IN (SELECT value FROM json_each(t.p,'$.delivery_forms')))
),
usage_state AS MATERIALIZED (
 SELECT asset_id, count(*) total_deployments,count(verified_at) verified_deployments,max(verified_at) latest FROM deployed GROUP BY asset_id
),
-- Only complete point-in-time v5 observations attached to the current
-- exact registered deployment are usable. Never read deployment_files samples.
member_stats AS MATERIALIZED (
 SELECT m.deployment_id,count(*) n,total(m.size_bytes) logical,total(m.alias_count) aliases,
   count(*) FILTER(WHERE m.volume_id<>d.volume_id OR m.alias_count>m.link_count OR m.alias_count<1) bad
 FROM deployed d JOIN deployment_size_members m ON m.deployment_id=d.id CROSS JOIN args x
 WHERE x.size_requested GROUP BY m.deployment_id
),
valid_measure AS MATERIALIZED (
 SELECT d.id,d.asset_id FROM deployed d JOIN deployment_size_observations o ON o.deployment_id=d.id
 LEFT JOIN member_stats m ON m.deployment_id=d.id CROSS JOIN args x
 WHERE x.size_requested AND o.state='complete' AND d.canonical_path IS NOT NULL AND d.root_dir_file_id IS NOT NULL AND d.volume_id IS NOT NULL
  AND d.health_status NOT IN ('offline','not_deployed','partial_missing','suspected_remnant')
  AND o.canonical_path IS d.canonical_path AND o.root_file_id IS d.root_dir_file_id AND o.volume_id IS d.volume_id
  AND o.delivery_form=d.delivery_form AND o.deployment_revision=d.revision AND o.last_seen_scan_id IS d.last_seen_scan_id
  AND o.logical_bytes=coalesce(m.logical,0) AND o.unique_files=coalesce(m.n,0) AND o.file_alias_count=coalesce(m.aliases,0)
  AND coalesce(m.bad,0)=0
),
physical_union AS MATERIALIZED (
 SELECT v.asset_id,m.volume_id,m.file_index,min(m.size_bytes) bytes,min(m.size_bytes)<>max(m.size_bytes) conflict
 FROM valid_measure v JOIN deployment_size_members m ON m.deployment_id=v.id
 GROUP BY v.asset_id,m.volume_id,m.file_index
),
physical_totals AS MATERIALIZED (
 SELECT asset_id,total(bytes) logical,count(*) FILTER(WHERE conflict) conflicts FROM physical_union GROUP BY asset_id
),
size_state AS MATERIALIZED (
 SELECT d.asset_id, CASE WHEN count(*)=count(v.id) AND coalesce(t.conflicts,0)=0 AND coalesce(t.logical,0)<=9007199254740991
  THEN CAST(coalesce(t.logical,0) AS INTEGER) END size_bytes
 FROM deployed d LEFT JOIN valid_measure v ON v.id=d.id LEFT JOIN physical_totals t ON t.asset_id=d.asset_id CROSS JOIN args x
 WHERE x.size_requested GROUP BY d.asset_id
),
text_hits AS MATERIALIZED (
 SELECT t.id,t.m_name,t.m_purpose,t.m_tag,
   t.q<>'' AND EXISTS(SELECT 1 FROM deployed d WHERE d.asset_id=t.id AND (
     (coalesce(d.root_path,'') NOT LIKE 'pandian-local-anonymous:%' AND instr(lower(replace(coalesce(d.root_path,''),char(92),'/')),replace(t.q,char(92),'/'))>0) OR
     (coalesce(d.canonical_path,'') NOT LIKE 'pandian-local-anonymous:%' AND instr(lower(replace(coalesce(d.canonical_path,''),char(92),'/')),replace(t.q,char(92),'/'))>0) OR
     EXISTS(SELECT 1 FROM entrypoints e WHERE e.deployment_id=d.id AND (instr(lower(e.name),t.q)>0 OR
       (coalesce(e.program_path,'') NOT LIKE 'pandian-local-anonymous:%' AND instr(lower(replace(coalesce(e.program_path,''),char(92),'/')),replace(t.q,char(92),'/'))>0))))) AS m_path,
   t.q<>'' AND EXISTS(SELECT 1 FROM deployed d WHERE d.asset_id=t.id AND instr(lower(d.label),t.q)>0) AS m_label,
   t.q, t.idle, t.usage, u.latest, coalesce(u.total_deployments,0) AS d_count,
   (u.total_deployments IS NULL OR u.verified_deployments<>u.total_deployments) AS usage_unknown,
   z.size_bytes, z.size_bytes IS NULL AS size_unknown, x.min_bytes,x.max_bytes,x.size_requested
 FROM tier t LEFT JOIN usage_state u ON u.asset_id=t.id LEFT JOIN size_state z ON z.asset_id=t.id CROSS JOIN args x
 WHERE t.need_deployment=0 OR u.asset_id IS NOT NULL
),
matches AS MATERIALIZED (
 SELECT h.*,
   (h.m_name + 2*h.m_purpose + 4*h.m_tag + 8*h.m_path + 16*h.m_label) AS hit_mask,
   ((h.idle IS NULL OR h.latest<unixepoch('now')-h.idle*86400) AND
     CASE WHEN h.idle IS NOT NULL OR h.usage='verified' THEN NOT h.usage_unknown WHEN h.usage='unknown' THEN h.usage_unknown ELSE 1 END) AS usage_eligible,
   (NOT h.size_requested OR (NOT h.size_unknown AND (h.min_bytes IS NULL OR h.size_bytes>=h.min_bytes) AND (h.max_bytes IS NULL OR h.size_bytes<=h.max_bytes))) AS size_eligible
 FROM text_hits h WHERE h.q='' OR h.m_name OR h.m_purpose OR h.m_tag OR h.m_path OR h.m_label
),
top_hits AS MATERIALIZED (
 SELECT DISTINCT r.top, m.id, m.hit_mask, m.usage_unknown,m.usage_eligible,m.size_unknown,m.size_eligible,m.size_bytes
 FROM matches m JOIN attribution r ON r.id=m.id JOIN assets a ON a.id=r.top CROSS JOIN args x
 WHERE (x.arch='all' OR x.arch=a.archive_status)
),
matched_top AS MATERIALIZED (
 SELECT top, count(*) FILTER (WHERE h.id<>top) child_count,
 count(*) FILTER (WHERE h.id<>top AND a.is_pinned=1) pinned_child_count,
 coalesce(max(hit_mask) FILTER (WHERE h.id=top),0) own_mask,
 max(h.id=top) root_matched
 FROM top_hits h JOIN assets a ON a.id=h.id WHERE usage_eligible AND size_eligible GROUP BY top
),
page_ids AS MATERIALIZED (
 SELECT a.id,a.display_name,a.kind,a.is_pinned,a.archive_status,h.child_count,h.pinned_child_count,h.own_mask,h.root_matched
 FROM matched_top h JOIN assets a ON a.id=h.top
 ORDER BY (a.is_pinned=1 OR h.pinned_child_count>0) DESC,a.is_pinned DESC, a.display_name, a.id
 LIMIT (SELECT page_size FROM args) OFFSET (SELECT (page-1)*page_size FROM args)
),
owner_counts AS MATERIALIZED (
 SELECT id,count(*) possible_top_count FROM attribution GROUP BY id
),
child_rows AS MATERIALIZED (
 SELECT h.top, a.id, a.display_name, a.kind, a.is_pinned,h.hit_mask,
 oc.possible_top_count,
 row_number() OVER(PARTITION BY h.top ORDER BY a.is_pinned DESC,a.display_name,a.id) rank
 FROM top_hits h JOIN page_ids p ON p.id=h.top JOIN assets a ON a.id=h.id JOIN owner_counts oc ON oc.id=h.id
 WHERE h.id<>h.top AND h.usage_eligible AND h.size_eligible
),
child_limited AS (
 SELECT * FROM child_rows WHERE rank<=20
)
SELECT json_object(
 'total_assets',(SELECT count(*) FROM matched_top),
 'total_child_matches',(SELECT count(DISTINCT id) FROM top_hits WHERE id<>top AND usage_eligible AND size_eligible),
  'unknown_usage_assets',(SELECT count(DISTINCT h.top) FROM top_hits h JOIN args x WHERE h.usage_unknown AND h.size_eligible AND x.idle IS NOT NULL),
 'unknown_size_assets',(SELECT count(DISTINCT h.top) FROM top_hits h JOIN args x WHERE h.size_unknown AND x.size_requested),
 'unknown_usage_items',json(coalesce((SELECT json_group_array(json(rec)) FROM (
   SELECT json_object('id',a.id,'display_name',a.display_name,'size_bytes',max(h.size_bytes)) rec FROM top_hits h JOIN assets a ON a.id=h.top CROSS JOIN args x
    WHERE h.usage_unknown AND h.size_eligible AND x.idle IS NOT NULL GROUP BY a.id ORDER BY a.display_name,a.id LIMIT 20)), '[]')),
 'unknown_size_items',json(coalesce((SELECT json_group_array(json(rec)) FROM (
   SELECT json_object('id',a.id,'display_name',a.display_name,'size_bytes',NULL) rec FROM top_hits h JOIN assets a ON a.id=h.top CROSS JOIN args x
    WHERE h.size_unknown AND x.size_requested GROUP BY a.id ORDER BY a.display_name,a.id LIMIT 20)), '[]')),
 'size_basis','linked_logical_bytes_unique_physical_files_within_active_deployments', 

 'unresolved_ownership_assets',(SELECT count(*) FROM assets a JOIN args x WHERE
   (x.arch='all' OR a.archive_status=x.arch) AND NOT EXISTS(SELECT 1 FROM attribution r WHERE r.id=a.id)),
 'ownership_budget_exceeded',(SELECT count(*)>1000000 FROM attribution),
 'page',(SELECT page FROM args),'page_size',(SELECT page_size FROM args),
 'items',json(coalesce((SELECT json_group_array(json(rec)) FROM (
   SELECT json_object('id',p.id,'display_name',p.display_name,'kind',p.kind,'archive_status',p.archive_status,
   'size_bytes',(SELECT size_bytes FROM size_state WHERE asset_id=p.id),'is_pinned',p.is_pinned,'matched_main',p.root_matched,'match_mask',p.own_mask,
   'child_match_count',p.child_count,'pinned_child_count',p.pinned_child_count,'child_matches_truncated',p.child_count>20,
   'child_matches',json(coalesce((SELECT json_group_array(json(child)) FROM (
     SELECT json_object('id',r.id,'display_name',r.display_name,'kind',r.kind,'is_pinned',r.is_pinned,
       'match_mask',r.hit_mask,'top_id',r.top,'possible_top_count',r.possible_top_count) child
     FROM child_limited r WHERE r.top=p.id ORDER BY r.rank
   )), '[]'))) AS rec FROM page_ids p ORDER BY (p.is_pinned=1 OR p.pinned_child_count>0) DESC,p.is_pinned DESC,p.display_name,p.id
 )), '[]'))
)

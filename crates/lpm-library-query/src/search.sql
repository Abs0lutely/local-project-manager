WITH RECURSIVE
args AS (
 SELECT ?1 p, lower(coalesce(json_extract(?1,'$.query'),'')) q,
 lower(coalesce(json_extract(?1,'$.purpose'),'')) purpose,
 coalesce(json_extract(?1,'$.page'),1) page, coalesce(json_extract(?1,'$.page_size'),25) page_size,
 coalesce(json_extract(?1,'$.archive_status'),'active') arch, json_extract(?1,'$.idle_days') idle,
 coalesce(json_extract(?1,'$.usage_status'),'any') usage,
 coalesce(json_extract(?1,'$.favorites_only'),0) favorite,
 coalesce(json_extract(?1,'$.verified_purpose'),0) verified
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
 SELECT d.id, d.asset_id, d.label, d.root_path, d.canonical_path,
  CASE WHEN julianday(d.last_verified_run_at) BETWEEN julianday('0001-01-01') AND julianday('now')
       THEN julianday(d.last_verified_run_at) END verified_at
 FROM tier t JOIN deployments d ON d.asset_id=t.id
 WHERE d.is_archived=0
   AND (coalesce(json_array_length(t.p,'$.volumes'),0)=0 OR d.volume_id IN (SELECT value FROM json_each(t.p,'$.volumes')))
   AND (coalesce(json_array_length(t.p,'$.health_statuses'),0)=0 OR d.health_status IN (SELECT value FROM json_each(t.p,'$.health_statuses')))
   AND (coalesce(json_array_length(t.p,'$.delivery_forms'),0)=0 OR d.delivery_form IN (SELECT value FROM json_each(t.p,'$.delivery_forms')))
),
usage_state AS MATERIALIZED (
 SELECT asset_id, count(*) total_deployments,count(verified_at) verified_deployments,max(verified_at) latest FROM deployed GROUP BY asset_id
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
   (u.total_deployments IS NULL OR u.verified_deployments<>u.total_deployments) AS usage_unknown
 FROM tier t LEFT JOIN usage_state u ON u.asset_id=t.id
 WHERE t.need_deployment=0 OR u.asset_id IS NOT NULL
),
matches AS MATERIALIZED (
 SELECT h.*,
   (h.m_name + 2*h.m_purpose + 4*h.m_tag + 8*h.m_path + 16*h.m_label) AS hit_mask,
   ((h.idle IS NULL OR h.latest<julianday('now')-h.idle) AND
     CASE WHEN h.idle IS NOT NULL OR h.usage='verified' THEN NOT h.usage_unknown WHEN h.usage='unknown' THEN h.usage_unknown ELSE 1 END) AS usage_eligible
 FROM text_hits h WHERE h.q='' OR h.m_name OR h.m_purpose OR h.m_tag OR h.m_path OR h.m_label
),
top_hits AS MATERIALIZED (
 SELECT DISTINCT r.top, m.id, m.hit_mask, m.usage_unknown,m.usage_eligible
 FROM matches m JOIN attribution r ON r.id=m.id JOIN assets a ON a.id=r.top CROSS JOIN args x
 WHERE (x.arch='all' OR x.arch=a.archive_status)
),
matched_top AS MATERIALIZED (
 SELECT top, count(*) FILTER (WHERE h.id<>top) child_count,
 count(*) FILTER (WHERE h.id<>top AND a.is_pinned=1) pinned_child_count,
 coalesce(max(hit_mask) FILTER (WHERE h.id=top),0) own_mask,
 max(h.id=top) root_matched
 FROM top_hits h JOIN assets a ON a.id=h.id WHERE usage_eligible GROUP BY top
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
 WHERE h.id<>h.top AND h.usage_eligible
),
child_limited AS (
 SELECT * FROM child_rows WHERE rank<=20
)
SELECT json_object(
 'total_assets',(SELECT count(*) FROM matched_top),
 'total_child_matches',(SELECT count(DISTINCT id) FROM top_hits WHERE id<>top AND usage_eligible),
 'unknown_usage_assets',(SELECT count(DISTINCT h.top) FROM top_hits h JOIN args x WHERE h.usage_unknown AND x.idle IS NOT NULL),
 'unresolved_ownership_assets',(SELECT count(*) FROM assets a JOIN args x WHERE
   (x.arch='all' OR a.archive_status=x.arch) AND NOT EXISTS(SELECT 1 FROM attribution r WHERE r.id=a.id)),
 'ownership_budget_exceeded',(SELECT count(*)>1000000 FROM attribution),
 'page',(SELECT page FROM args),'page_size',(SELECT page_size FROM args),
 'items',json(coalesce((SELECT json_group_array(json(rec)) FROM (
   SELECT json_object('id',p.id,'display_name',p.display_name,'kind',p.kind,'archive_status',p.archive_status,
   'is_pinned',p.is_pinned,'matched_main',p.root_matched,'match_mask',p.own_mask,
   'child_match_count',p.child_count,'pinned_child_count',p.pinned_child_count,'child_matches_truncated',p.child_count>20,
   'child_matches',json(coalesce((SELECT json_group_array(json(child)) FROM (
     SELECT json_object('id',r.id,'display_name',r.display_name,'kind',r.kind,'is_pinned',r.is_pinned,
       'match_mask',r.hit_mask,'top_id',r.top,'possible_top_count',r.possible_top_count) child
     FROM child_limited r WHERE r.top=p.id ORDER BY r.rank
   )), '[]'))) AS rec FROM page_ids p ORDER BY (p.is_pinned=1 OR p.pinned_child_count>0) DESC,p.is_pinned DESC,p.display_name,p.id
 )), '[]'))
)

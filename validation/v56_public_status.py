"""Read one saved CLI status JSON from stdin, print one allowlisted aggregate, never scan/query a vault/upload."""
import json,sys
LIMIT=2*1024*1024
REASONS=set("""explicit_cancel revalidation_time_budget_reached planned_boundary_prevents_complete_publication root_volume_or_protected_identity_changed scope_rules_or_catalog_changed scope_anchor_changed scope_changed_after_formal_sources catalog_changed_before_formal_stage segment_revalidation_incomplete_or_changed formal_evidence_unavailable selected_formal_sources_incomplete segmented_batch_budget_reached segmented_checkpoint_budget_reached segmented_checkpoint_bytes_exhausted segment_open_failed segment_observation_or_checkpoint_failed blocked_directory_or_scope ready_to_revalidate segment_committed recovered_committed_session directory_identity_or_timestamp_changed directory_changed_after_assembly directory_no_longer_reopens file_identity_size_or_timestamp_changed file_dependency_bytes_changed file_changed_during_assembly file_changed_after_assembly observed_child_policy_changed volume_instance_changed_during_assembly assembly_stop_requested assembly_stop_or_budget assembly_observation_limit assembly_metadata_limit file_dependency_unverifiable file_metadata_unavailable revalidation_detail_available identity_changed write_time_changed change_stamp_changed size_changed attributes_changed multiple_stamp_fields_changed content_changed missing permission_denied link_or_reparse wrong_object_type device_unavailable volume_or_scope_changed checkpoint_incomplete validation_budget_exhausted interrupted read_or_metadata_unavailable unknown saved_rule_fingerprint_changed catalog_revision_changed registered_scope_settings_changed catalog_file_identity_changed catalog_file_identity_unavailable root_anchor_unverifiable""".split())
REASONS.update("rule_build_changed saved_scope_changed catalog_identity_changed catalog_identity_unverified catalog_rules_unverified scope_plan_unverified scope_anchor_unverified root_identity_changed protected_scope_changed batch_budget_reached checkpoint_budget_exhausted".split())
BOUND=set('configured_depth explicit_exclusion rule_or_protected_exclusion cross_mount link_not_followed permission_denied other_skipped'.split())
PHASE=set('checkpoint anchor reopen dependency metadata final_check before_sources after_sources root_anchor'.split())
def obj(v):return v if type(v) is dict else {}
def count(v):return v if type(v) is int and 0<=v<=2**53-1 else None
def tf(v):return v if type(v) is bool else None
def enum(v,a):return v if type(v) is str and v in a else (None if v is None else 'unmapped')
def summarize(v):
 r=obj(obj(v).get('data',v))
 if r.get('mode')!='segmented' or r.get('status') not in ('queued','running','paused','canceling','canceled','completed','failed'):raise ValueError()
 g=obj(r.get('segmented_progress'));d=obj(g.get('revalidation'));at=obj(d.get('attribution'));coverage=obj(d.get('coverage_boundaries'))
 stage=obj(g.get('revalidation_passes')); results=r.get('results',[])
 if type(results) is not list or len(results)>1:raise ValueError()
 final=obj(results[0]) if results else {}
 epoch=obj(g.get('epoch_guard')); budgets=obj(g.get('budgets')); eb=obj(budgets.get('enumeration')); rb=obj(budgets.get('revalidation'))
 out={'schema':'pandian-segmented-independent-summary/1','status':r['status'],'coverage_complete':tf(r.get('coverage_complete')),
 'session_publication_count':int(bool(final.get('session_id'))),'baseline_advanced':tf(obj(final.get('staging')).get('baseline_advanced')),'staged':count(obj(final.get('staging')).get('published_candidates')),
 'segments':{k:count(g.get(k)) for k in ('completed_directories','queued_directories','entries_enumerated','step_count','coverage_gaps')},
 'budgets':{'max_ms_per_step':count(eb.get('max_ms_per_step')),'max_entries_per_step':count(eb.get('max_entries_per_step')),'batch_max_entries':count(eb.get('batch_max_entries')),'max_ms_per_revalidation_pass':count(rb.get('max_ms_per_pass')),'revalidation_passes':count(rb.get('passes')),'explicit_override':tf(rb.get('explicit_override'))},
 'epoch_guard_reason':enum(epoch.get('reason'),REASONS),'epoch_guard_stage':enum(epoch.get('stage'),PHASE),
 'public_reason':enum(g.get('reason'),REASONS),'revalidation_failure_reason':enum(d.get('reason'),REASONS),'failed_stage':enum(d.get('stage'),PHASE),
 'object_attribution':{'reason':enum(at.get('reason'),REASONS),'subject':enum(at.get('subject'),{'root','checkpoint','directory','file','scan'}),'phase':enum(at.get('phase'),PHASE)},
 'boundary_counts':{k:count(coverage[k]) for k in sorted(coverage.keys() & BOUND)},'has_unmapped_boundary':bool(coverage.keys()-BOUND),
 'passes':{k:{f:(tf(obj(stage[k]).get(f)) if f=='complete' else count(obj(stage[k]).get(f))) for f in ('complete','elapsed_ms','directories_checked','files_checked')} for k in ('before_sources','after_sources') if k in stage}}
 return out
def main():
 try:
  raw=sys.stdin.buffer.read(LIMIT+1)
  if len(raw)>LIMIT:raise ValueError()
  data=json.loads(raw.decode('utf-8-sig'))
  print(json.dumps(summarize(data),ensure_ascii=True,sort_keys=True))
 except (UnicodeError,ValueError,TypeError,RecursionError):print('{"error":"invalid_or_oversized_local_status"}');return 2
 return 0
if __name__=='__main__':raise SystemExit(main())

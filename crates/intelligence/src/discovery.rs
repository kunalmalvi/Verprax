use std::collections::{BTreeMap, BTreeSet};
use verprax_domain::{
    BehaviourEdge, BehaviourGraph, BehaviourNode, CanonicalEvent, DiscoveredWorkflow,
    EnvironmentId, EventStatus, EvidenceClass, GraphNodeKind, ProjectId, RelationshipKind,
    WorkflowId,
};

/// Groups correlated spans by trace_id into repeatable, runtime-observed execution workflows.
/// Never claims inferred steps as directly observed.
pub fn discover_workflows(
    project_id: ProjectId,
    environment_id: EnvironmentId,
    events: &[CanonicalEvent],
) -> Vec<DiscoveredWorkflow> {
    let mut traces: BTreeMap<&str, Vec<&CanonicalEvent>> = BTreeMap::new();
    for event in events {
        if event.project_id == project_id && event.environment_id == environment_id {
            traces.entry(&event.trace_id).or_default().push(event);
        }
    }

    type WorkflowRun = (String, u64, bool, BTreeSet<String>);
    let mut grouped: BTreeMap<Vec<String>, Vec<WorkflowRun>> = BTreeMap::new();

    for (trace_id, mut spans) in traces {
        spans.sort_by_key(|s| s.timestamp);
        let steps: Vec<String> = spans
            .iter()
            .map(|s| format!("{}:{}", s.service_name, s.operation_name))
            .collect();
        let total_ms: u64 = spans.iter().map(|s| s.duration_ms).max().unwrap_or(0);
        let has_error = spans.iter().any(|s| s.status != EventStatus::Success);
        let services: BTreeSet<String> = spans.iter().map(|s| s.service_name.clone()).collect();

        grouped.entry(steps).or_default().push((
            trace_id.to_string(),
            total_ms,
            has_error,
            services,
        ));
    }

    grouped
        .into_iter()
        .map(|(steps, runs)| {
            let count = runs.len() as u64;
            let error_count = runs.iter().filter(|r| r.2).count() as f64;
            let mut durations: Vec<u64> = runs.iter().map(|r| r.1).collect();
            durations.sort_unstable();
            let p95_idx = ((durations.len() as f64) * 0.95).ceil() as usize;
            let p95_duration_ms = durations
                .get(p95_idx.saturating_sub(1))
                .copied()
                .unwrap_or(0);

            let mut services = BTreeSet::new();
            let mut trace_ids = Vec::new();
            for (tid, _, _, svc_set) in runs {
                trace_ids.push(tid);
                services.extend(svc_set);
            }

            let name = steps
                .first()
                .map(|s| format!("Workflow: {s}"))
                .unwrap_or_else(|| "Unnamed Workflow".into());

            DiscoveredWorkflow {
                id: WorkflowId::new(),
                project_id,
                environment_id,
                name,
                steps,
                services: services.into_iter().collect(),
                evidence_class: EvidenceClass::RuntimeObserved,
                confirmed_by_human: false,
                observation_count: count,
                error_rate: if count > 0 {
                    error_count / count as f64
                } else {
                    0.0
                },
                p95_duration_ms,
                sample_trace_ids: trace_ids.into_iter().take(10).collect(),
            }
        })
        .collect()
}

/// Constructs a typed system behaviour graph with explicit edge provenance from spans.
pub fn build_behaviour_graph(project_id: ProjectId, events: &[CanonicalEvent]) -> BehaviourGraph {
    let mut nodes: BTreeMap<String, BehaviourNode> = BTreeMap::new();
    let mut edges: BTreeMap<(String, String, &'static str), BehaviourEdge> = BTreeMap::new();
    let mut span_by_id: BTreeMap<&str, &CanonicalEvent> = BTreeMap::new();

    for ev in events.iter().filter(|e| e.project_id == project_id) {
        span_by_id.insert(&ev.span_id, ev);

        let svc_id = format!("svc:{}", ev.service_name);
        nodes
            .entry(svc_id.clone())
            .or_insert_with(|| BehaviourNode {
                id: svc_id.clone(),
                label: ev.service_name.clone(),
                kind: GraphNodeKind::Service,
                evidence_class: ev.evidence_class,
                service: Some(ev.service_name.clone()),
                trace_refs: vec![ev.trace_id.clone()],
            });

        let op_id = format!("op:{}:{}", ev.service_name, ev.operation_name);
        let entry = nodes.entry(op_id.clone()).or_insert_with(|| BehaviourNode {
            id: op_id.clone(),
            label: ev.operation_name.clone(),
            kind: GraphNodeKind::Operation,
            evidence_class: ev.evidence_class,
            service: Some(ev.service_name.clone()),
            trace_refs: vec![],
        });
        if !entry.trace_refs.contains(&ev.trace_id) && entry.trace_refs.len() < 10 {
            entry.trace_refs.push(ev.trace_id.clone());
        }

        let part_key = (op_id.clone(), svc_id.clone(), "PART_OF");
        let part_edge = edges.entry(part_key).or_insert_with(|| BehaviourEdge {
            id: format!("edge:{}->{}", op_id, svc_id),
            source: op_id.clone(),
            target: svc_id.clone(),
            relation: RelationshipKind::PartOf,
            evidence_class: ev.evidence_class,
            observation_count: 0,
            trace_refs: vec![],
        });
        part_edge.observation_count += 1;
    }

    for ev in events.iter().filter(|e| e.project_id == project_id) {
        if let Some(parent_id) = &ev.parent_span_id
            && let Some(parent) = span_by_id.get(parent_id.as_str())
        {
            let src = format!("op:{}:{}", parent.service_name, parent.operation_name);
            let dst = format!("op:{}:{}", ev.service_name, ev.operation_name);
            if src != dst {
                let key = (src.clone(), dst.clone(), "CALLS");
                let edge = edges.entry(key).or_insert_with(|| BehaviourEdge {
                    id: format!("edge:{}->{}", src, dst),
                    source: src.clone(),
                    target: dst.clone(),
                    relation: RelationshipKind::Calls,
                    evidence_class: EvidenceClass::RuntimeObserved,
                    observation_count: 0,
                    trace_refs: vec![],
                });
                edge.observation_count += 1;
                if !edge.trace_refs.contains(&ev.trace_id) && edge.trace_refs.len() < 10 {
                    edge.trace_refs.push(ev.trace_id.clone());
                }
            }
        }
    }

    BehaviourGraph {
        project_id,
        nodes: nodes.into_values().collect(),
        edges: edges.into_values().collect(),
    }
}

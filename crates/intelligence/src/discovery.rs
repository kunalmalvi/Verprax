use std::collections::{BTreeMap, BTreeSet};
use verprax_core::crypto::sha256_hex;
use verprax_core::json::Value;
use verprax_core::vjson;
use verprax_domain::{
    BehaviourEdge, BehaviourGraph, BehaviourNode, CanonicalEvent, DiscoveredWorkflow, EventStatus,
    EvidenceClass, GraphNodeKind, RelationshipKind,
};

/// Reconstructed hierarchical trace view with critical path, self-time, and root-cause error span.
#[derive(Debug, Clone)]
pub struct TraceTimeline {
    pub trace_id: String,
    pub total_duration_ms: u64,
    pub span_count: usize,
    pub error_count: usize,
    pub services: Vec<String>,
    pub critical_path: Vec<String>,
    pub root_cause_error_span: Option<TraceSpanNode>,
    pub spans: Vec<TraceSpanNode>,
}

#[derive(Debug, Clone)]
pub struct TraceSpanNode {
    pub span_id: String,
    pub parent_span_id: Option<String>,
    pub service_name: String,
    pub operation_name: String,
    pub normalized_operation: String,
    pub depth: usize,
    pub duration_ms: u64,
    pub self_time_ms: u64,
    pub status: EventStatus,
    pub timestamp: String,
    pub attributes: BTreeMap<String, Value>,
}

impl TraceSpanNode {
    pub fn to_json(&self) -> Value {
        vjson!({
            "span_id": (&self.span_id),
            "parent_span_id": (self.parent_span_id.clone()),
            "service_name": (&self.service_name),
            "operation_name": (&self.operation_name),
            "normalized_operation": (&self.normalized_operation),
            "depth": (self.depth),
            "duration_ms": (self.duration_ms),
            "self_time_ms": (self.self_time_ms),
            "status": (self.status.as_str()),
            "timestamp": (&self.timestamp),
            "attributes": (Value::Object(self.attributes.clone()))
        })
    }
}

impl TraceTimeline {
    pub fn to_json(&self) -> Value {
        let spans: Vec<Value> = self.spans.iter().map(TraceSpanNode::to_json).collect();
        vjson!({
            "trace_id": (&self.trace_id),
            "total_duration_ms": (self.total_duration_ms),
            "span_count": (self.span_count),
            "error_count": (self.error_count),
            "services": (self.services.clone()),
            "critical_path": (self.critical_path.clone()),
            "root_cause_error_span": (self.root_cause_error_span.as_ref().map(TraceSpanNode::to_json)),
            "spans": (spans)
        })
    }
}

/// Builds a true parent->child hierarchical timeline, computes self-time, critical path,
/// and identifies the deepest (leaf-most) error span as the probable root-cause span.
pub fn build_trace_timeline(trace_id: &str, events: &[CanonicalEvent]) -> Option<TraceTimeline> {
    let mut trace_events: Vec<&CanonicalEvent> =
        events.iter().filter(|e| e.trace_id == trace_id).collect();
    if trace_events.is_empty() {
        return None;
    }
    trace_events.sort_by_key(|e| (e.timestamp_unix_ms, &e.span_id));

    let by_id: BTreeMap<&str, &CanonicalEvent> = trace_events
        .iter()
        .map(|e| (e.span_id.as_str(), *e))
        .collect();

    let mut children: BTreeMap<&str, Vec<&CanonicalEvent>> = BTreeMap::new();
    let mut roots: Vec<&CanonicalEvent> = Vec::new();
    for ev in &trace_events {
        if let Some(ref pid) = ev.parent_span_id
            && by_id.contains_key(pid.as_str())
            && pid.as_str() != ev.span_id.as_str()
        {
            children.entry(pid.as_str()).or_default().push(*ev);
        } else {
            roots.push(*ev);
        }
    }

    let mut nodes: Vec<TraceSpanNode> = Vec::with_capacity(trace_events.len());
    let mut visited: BTreeSet<&str> = BTreeSet::new();
    for root in &roots {
        flatten_tree(root, 0, &children, &mut visited, &mut nodes);
    }
    // Include any orphan/cycle spans safely
    for ev in &trace_events {
        if visited.insert(ev.span_id.as_str()) {
            nodes.push(TraceSpanNode {
                span_id: ev.span_id.clone(),
                parent_span_id: ev.parent_span_id.clone(),
                service_name: ev.service_name.clone(),
                operation_name: ev.operation_name.clone(),
                normalized_operation: ev.normalized_operation.clone(),
                depth: 0,
                duration_ms: ev.duration_ms,
                self_time_ms: ev.duration_ms,
                status: ev.status,
                timestamp: ev.timestamp.clone(),
                attributes: ev.attributes.clone(),
            });
        }
    }

    let critical_path = roots
        .iter()
        .map(|r| find_critical_path(r, &children, 0))
        .max_by_key(|(dur, _)| *dur)
        .map(|(_, path)| path)
        .unwrap_or_default();

    // Leaf-most error span (max depth, then earliest timestamp) is usually the origin of failure.
    let root_cause_error_span = nodes
        .iter()
        .filter(|n| n.status != EventStatus::Success)
        .max_by_key(|n| (n.depth, std::cmp::Reverse(&n.timestamp)))
        .cloned();

    let total_duration_ms = nodes.iter().map(|n| n.duration_ms).max().unwrap_or(0);
    let error_count = nodes
        .iter()
        .filter(|n| n.status != EventStatus::Success)
        .count();
    let services: Vec<String> = nodes
        .iter()
        .map(|n| n.service_name.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();

    Some(TraceTimeline {
        trace_id: trace_id.to_string(),
        total_duration_ms,
        span_count: nodes.len(),
        error_count,
        services,
        critical_path,
        root_cause_error_span,
        spans: nodes,
    })
}

fn flatten_tree<'a>(
    ev: &'a CanonicalEvent,
    depth: usize,
    children: &BTreeMap<&'a str, Vec<&'a CanonicalEvent>>,
    visited: &mut BTreeSet<&'a str>,
    out: &mut Vec<TraceSpanNode>,
) {
    if depth > 64 || !visited.insert(ev.span_id.as_str()) {
        return;
    }
    let child_dur_sum: u64 = children
        .get(ev.span_id.as_str())
        .map(|cs| cs.iter().map(|c| c.duration_ms).sum())
        .unwrap_or(0);
    let self_time_ms = ev.duration_ms.saturating_sub(child_dur_sum);
    out.push(TraceSpanNode {
        span_id: ev.span_id.clone(),
        parent_span_id: ev.parent_span_id.clone(),
        service_name: ev.service_name.clone(),
        operation_name: ev.operation_name.clone(),
        normalized_operation: ev.normalized_operation.clone(),
        depth,
        duration_ms: ev.duration_ms,
        self_time_ms,
        status: ev.status,
        timestamp: ev.timestamp.clone(),
        attributes: ev.attributes.clone(),
    });
    if let Some(kids) = children.get(ev.span_id.as_str()) {
        for kid in kids {
            flatten_tree(kid, depth + 1, children, visited, out);
        }
    }
}

fn find_critical_path(
    ev: &CanonicalEvent,
    children: &BTreeMap<&str, Vec<&CanonicalEvent>>,
    depth: usize,
) -> (u64, Vec<String>) {
    let label = format!("{}:{}", ev.service_name, ev.normalized_operation);
    if depth > 32 {
        return (ev.duration_ms, vec![label]);
    }
    let Some(kids) = children.get(ev.span_id.as_str()) else {
        return (ev.duration_ms, vec![label]);
    };
    let best = kids
        .iter()
        .map(|k| find_critical_path(k, children, depth + 1))
        .max_by_key(|(d, _)| *d);
    match best {
        Some((kid_dur, mut path)) => {
            let mut full = Vec::with_capacity(path.len() + 1);
            full.push(label);
            full.append(&mut path);
            (ev.duration_ms.max(kid_dur), full)
        }
        None => (ev.duration_ms, vec![label]),
    }
}

/// Groups correlated spans by `trace_id` using normalized route names into repeatable workflows
/// with exact p50 / p95 / p99 latencies and critical paths.
pub fn discover_workflows(
    workspace_id: &str,
    events: &[CanonicalEvent],
) -> Vec<DiscoveredWorkflow> {
    let mut trace_ids: BTreeSet<&str> = BTreeSet::new();
    for ev in events {
        if workspace_id.is_empty() || ev.workspace_id == workspace_id {
            trace_ids.insert(ev.trace_id.as_str());
        }
    }

    type WorkflowRun = (String, u64, bool, BTreeSet<String>, Vec<String>);
    let mut grouped: BTreeMap<Vec<String>, Vec<WorkflowRun>> = BTreeMap::new();

    for tid in trace_ids {
        let Some(tl) = build_trace_timeline(tid, events) else {
            continue;
        };
        let steps: Vec<String> = tl
            .spans
            .iter()
            .map(|s| format!("{}:{}", s.service_name, s.normalized_operation))
            .collect();
        let has_error = tl.error_count > 0;
        let services: BTreeSet<String> = tl.services.into_iter().collect();
        grouped.entry(steps).or_default().push((
            tid.to_string(),
            tl.total_duration_ms,
            has_error,
            services,
            tl.critical_path,
        ));
    }

    let mut workflows: Vec<DiscoveredWorkflow> = grouped
        .into_iter()
        .map(|(steps, runs)| {
            let count = runs.len() as u64;
            let error_count = runs.iter().filter(|r| r.2).count() as u64;
            let mut durations: Vec<u64> = runs.iter().map(|r| r.1).collect();
            durations.sort_unstable();
            let p50 = percentile(&durations, 0.50);
            let p95 = percentile(&durations, 0.95);
            let p99 = percentile(&durations, 0.99);

            let mut services = BTreeSet::new();
            let mut trace_ids = Vec::new();
            let mut critical_path = Vec::new();
            for (tid, _, _, svc_set, cp) in runs {
                if critical_path.is_empty() {
                    critical_path = cp;
                }
                if trace_ids.len() < 10 {
                    trace_ids.push(tid);
                }
                services.extend(svc_set);
            }

            let entry_operation = steps.first().cloned().unwrap_or_else(|| "unknown".into());
            let name = format!("Workflow: {entry_operation}");
            let id = format!(
                "wf-{}",
                &sha256_hex(format!("{workspace_id}:{}", steps.join("->")).as_bytes())[..12]
            );

            DiscoveredWorkflow {
                id,
                name,
                entry_operation,
                steps,
                services: services.into_iter().collect(),
                critical_path,
                evidence_class: EvidenceClass::RuntimeObserved,
                confirmed_by_human: false,
                observation_count: count,
                error_count,
                error_rate: if count > 0 {
                    error_count as f64 / count as f64
                } else {
                    0.0
                },
                p50_duration_ms: p50,
                p95_duration_ms: p95,
                p99_duration_ms: p99,
                sample_trace_ids: trace_ids,
            }
        })
        .collect();

    workflows.sort_by(|a, b| {
        b.error_count
            .cmp(&a.error_count)
            .then_with(|| b.observation_count.cmp(&a.observation_count))
            .then_with(|| a.name.cmp(&b.name))
    });
    workflows
}

fn percentile(sorted: &[u64], p: f64) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let idx = ((sorted.len() as f64) * p).ceil() as usize;
    sorted
        .get(idx.saturating_sub(1).min(sorted.len() - 1))
        .copied()
        .unwrap_or(0)
}

/// Builds a typed system behaviour graph with call counts, error counts, and max latencies on edges.
pub fn build_behaviour_graph(workspace_id: &str, events: &[CanonicalEvent]) -> BehaviourGraph {
    let mut nodes: BTreeMap<String, BehaviourNode> = BTreeMap::new();
    let mut edges: BTreeMap<(String, String, &'static str), BehaviourEdge> = BTreeMap::new();
    let mut span_by_id: BTreeMap<&str, &CanonicalEvent> = BTreeMap::new();

    let scoped: Vec<&CanonicalEvent> = events
        .iter()
        .filter(|e| workspace_id.is_empty() || e.workspace_id == workspace_id)
        .collect();

    for ev in &scoped {
        span_by_id.insert(ev.span_id.as_str(), ev);
        let is_err = u64::from(ev.status != EventStatus::Success);

        let svc_id = format!("svc:{}", ev.service_name);
        let svc_node = nodes
            .entry(svc_id.clone())
            .or_insert_with(|| BehaviourNode {
                id: svc_id.clone(),
                label: ev.service_name.clone(),
                kind: GraphNodeKind::Service,
                evidence_class: ev.evidence_class,
                service: Some(ev.service_name.clone()),
                error_count: 0,
                call_count: 0,
                trace_refs: vec![],
            });
        svc_node.call_count += 1;
        svc_node.error_count += is_err;
        if svc_node.trace_refs.len() < 10 && !svc_node.trace_refs.contains(&ev.trace_id) {
            svc_node.trace_refs.push(ev.trace_id.clone());
        }

        let op_id = format!("op:{}:{}", ev.service_name, ev.normalized_operation);
        let op_node = nodes.entry(op_id.clone()).or_insert_with(|| BehaviourNode {
            id: op_id.clone(),
            label: ev.normalized_operation.clone(),
            kind: GraphNodeKind::Operation,
            evidence_class: ev.evidence_class,
            service: Some(ev.service_name.clone()),
            error_count: 0,
            call_count: 0,
            trace_refs: vec![],
        });
        op_node.call_count += 1;
        op_node.error_count += is_err;
        if op_node.trace_refs.len() < 10 && !op_node.trace_refs.contains(&ev.trace_id) {
            op_node.trace_refs.push(ev.trace_id.clone());
        }

        let part_key = (op_id.clone(), svc_id.clone(), "PART_OF");
        let part_edge = edges.entry(part_key).or_insert_with(|| BehaviourEdge {
            id: format!("edge:{op_id}->{svc_id}"),
            source: op_id.clone(),
            target: svc_id.clone(),
            relation: RelationshipKind::PartOf,
            evidence_class: ev.evidence_class,
            observation_count: 0,
            error_count: 0,
            max_duration_ms: 0,
            trace_refs: vec![],
        });
        part_edge.observation_count += 1;
        part_edge.error_count += is_err;
        part_edge.max_duration_ms = part_edge.max_duration_ms.max(ev.duration_ms);
    }

    for ev in &scoped {
        if let Some(ref parent_id) = ev.parent_span_id
            && let Some(parent) = span_by_id.get(parent_id.as_str())
        {
            let src = format!("op:{}:{}", parent.service_name, parent.normalized_operation);
            let dst = format!("op:{}:{}", ev.service_name, ev.normalized_operation);
            if src != dst {
                let key = (src.clone(), dst.clone(), "CALLS");
                let edge = edges.entry(key).or_insert_with(|| BehaviourEdge {
                    id: format!("edge:{src}->{dst}"),
                    source: src.clone(),
                    target: dst.clone(),
                    relation: RelationshipKind::Calls,
                    evidence_class: EvidenceClass::RuntimeObserved,
                    observation_count: 0,
                    error_count: 0,
                    max_duration_ms: 0,
                    trace_refs: vec![],
                });
                edge.observation_count += 1;
                edge.error_count += u64::from(ev.status != EventStatus::Success);
                edge.max_duration_ms = edge.max_duration_ms.max(ev.duration_ms);
                if edge.trace_refs.len() < 10 && !edge.trace_refs.contains(&ev.trace_id) {
                    edge.trace_refs.push(ev.trace_id.clone());
                }
            }
        }
    }

    BehaviourGraph {
        workspace_id: workspace_id.to_string(),
        nodes: nodes.into_values().collect(),
        edges: edges.into_values().collect(),
    }
}

/// Detected runtime anomaly such as an N+1 query burst, high error rate, or tail-latency spike.
#[derive(Debug, Clone)]
pub struct RuntimeAnomaly {
    pub kind: String, // n_plus_one | high_error_rate | latency_outlier | dependency_cycle
    pub severity: String,
    pub service_or_workflow: String,
    pub summary: String,
    pub evidence_trace_ids: Vec<String>,
}

impl RuntimeAnomaly {
    pub fn to_json(&self) -> Value {
        vjson!({
            "kind": (&self.kind),
            "severity": (&self.severity),
            "service_or_workflow": (&self.service_or_workflow),
            "summary": (&self.summary),
            "evidence_trace_ids": (&self.evidence_trace_ids)
        })
    }
}

#[derive(Debug, Clone)]
pub struct ServiceHealth {
    pub service: String,
    pub call_count: u64,
    pub error_count: u64,
    pub error_rate: f64,
    pub p50_ms: u64,
    pub p95_ms: u64,
    pub p99_ms: u64,
}

impl ServiceHealth {
    pub fn to_json(&self) -> Value {
        vjson!({
            "service": (&self.service),
            "call_count": (self.call_count),
            "error_count": (self.error_count),
            "error_rate": ((self.error_rate * 10000.0).round() / 10000.0),
            "p50_ms": (self.p50_ms),
            "p95_ms": (self.p95_ms),
            "p99_ms": (self.p99_ms)
        })
    }
}

/// Computes per-service call counts, error rates, and p50/p95/p99 latencies from observed spans.
pub fn compute_service_health(workspace_id: &str, events: &[CanonicalEvent]) -> Vec<ServiceHealth> {
    let mut by_svc: BTreeMap<&str, (u64, u64, Vec<u64>)> = BTreeMap::new();
    for ev in events {
        if !workspace_id.is_empty() && ev.workspace_id != workspace_id {
            continue;
        }
        let entry = by_svc
            .entry(ev.service_name.as_str())
            .or_insert_with(|| (0, 0, Vec::new()));
        entry.0 += 1;
        if ev.status != EventStatus::Success {
            entry.1 += 1;
        }
        entry.2.push(ev.duration_ms);
    }
    by_svc
        .into_iter()
        .map(|(svc, (calls, errs, mut durs))| {
            durs.sort_unstable();
            ServiceHealth {
                service: svc.to_string(),
                call_count: calls,
                error_count: errs,
                error_rate: if calls > 0 {
                    errs as f64 / calls as f64
                } else {
                    0.0
                },
                p50_ms: percentile(&durs, 0.50),
                p95_ms: percentile(&durs, 0.95),
                p99_ms: percentile(&durs, 0.99),
            }
        })
        .collect()
}

/// Detects N+1 duplicate child-span bursts, high error-rate services, latency outliers, and CALLS cycles.
pub fn detect_runtime_anomalies(
    workspace_id: &str,
    events: &[CanonicalEvent],
) -> Vec<RuntimeAnomaly> {
    let mut anomalies = Vec::new();
    let scoped: Vec<&CanonicalEvent> = events
        .iter()
        .filter(|e| workspace_id.is_empty() || e.workspace_id == workspace_id)
        .collect();
    if scoped.is_empty() {
        return anomalies;
    }

    // 1. N+1 / duplicate child-span bursts (>= 4 identical service:operation calls in one trace)
    let mut per_trace_op: BTreeMap<(&str, String), usize> = BTreeMap::new();
    for ev in &scoped {
        let key = (
            ev.trace_id.as_str(),
            format!("{}:{}", ev.service_name, ev.normalized_operation),
        );
        *per_trace_op.entry(key).or_insert(0) += 1;
    }
    let mut reported_n1: BTreeSet<String> = BTreeSet::new();
    for ((tid, op_key), count) in per_trace_op {
        if count >= 4 && reported_n1.insert(op_key.clone()) {
            anomalies.push(RuntimeAnomaly {
                kind: "n_plus_one".into(),
                severity: if count >= 10 { "high" } else { "medium" }.into(),
                service_or_workflow: op_key.clone(),
                summary: format!(
                    "Repeated operation '{op_key}' executed {count}x within single trace '{tid}' (possible N+1 query or retry storm)."
                ),
                evidence_trace_ids: vec![tid.to_string()],
            });
        }
    }

    // 2. High error rate & severe tail-latency outlier per service
    let health = compute_service_health(workspace_id, events);
    for sh in health {
        if sh.call_count >= 3 && sh.error_rate >= 0.2 {
            let traces: Vec<String> = scoped
                .iter()
                .filter(|e| e.service_name == sh.service && e.status != EventStatus::Success)
                .take(5)
                .map(|e| e.trace_id.clone())
                .collect();
            anomalies.push(RuntimeAnomaly {
                kind: "high_error_rate".into(),
                severity: if sh.error_rate >= 0.5 {
                    "critical"
                } else {
                    "high"
                }
                .into(),
                service_or_workflow: sh.service.clone(),
                summary: format!(
                    "Service '{}' has {:.1}% error rate ({}/{} calls failed).",
                    sh.service,
                    sh.error_rate * 100.0,
                    sh.error_count,
                    sh.call_count
                ),
                evidence_trace_ids: traces,
            });
        }
        if sh.call_count >= 5 && sh.p99_ms > 100 && sh.p99_ms > sh.p50_ms.saturating_mul(3) {
            anomalies.push(RuntimeAnomaly {
                kind: "latency_outlier".into(),
                severity: "medium".into(),
                service_or_workflow: sh.service.clone(),
                summary: format!(
                    "Service '{}' shows severe tail latency spike (p50={}ms, p95={}ms, p99={}ms).",
                    sh.service, sh.p50_ms, sh.p95_ms, sh.p99_ms
                ),
                evidence_trace_ids: vec![],
            });
        }
    }

    // 3. Cycles in observed CALLS graph
    let graph = build_behaviour_graph(workspace_id, events);
    for cycle in detect_dependency_cycles(&graph) {
        anomalies.push(RuntimeAnomaly {
            kind: "dependency_cycle".into(),
            severity: "high".into(),
            service_or_workflow: cycle.join(" -> "),
            summary: format!("Observed cyclic call chain: {}", cycle.join(" -> ")),
            evidence_trace_ids: vec![],
        });
    }

    // 4. Zero-PII JSON response shape drift & duplicate mutation bursts (from `verprax record`)
    let mut seen_drift_ops: BTreeSet<String> = BTreeSet::new();
    let mut seen_dup_ops: BTreeSet<String> = BTreeSet::new();
    for ev in &scoped {
        if ev
            .attributes
            .get("response.shape_drifted")
            .and_then(Value::as_bool)
            == Some(true)
        {
            let op_key = format!("{}:{}", ev.service_name, ev.normalized_operation);
            if seen_drift_ops.insert(op_key.clone()) {
                let prev = ev
                    .attributes
                    .get("response.shape_prev_dna")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown");
                let cur = ev
                    .attributes
                    .get("response.shape_dna")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown");
                anomalies.push(RuntimeAnomaly {
                    kind: "api_shape_drift".into(),
                    severity: "high".into(),
                    service_or_workflow: op_key.clone(),
                    summary: format!(
                        "Breaking JSON response shape drift on '{op_key}': {prev} -> {cur}"
                    ),
                    evidence_trace_ids: vec![ev.trace_id.clone()],
                });
            }
        }
        if ev
            .attributes
            .get("proxy.duplicate_mutation_burst")
            .and_then(Value::as_bool)
            == Some(true)
        {
            let op_key = format!("{}:{}", ev.service_name, ev.normalized_operation);
            if seen_dup_ops.insert(op_key.clone()) {
                let pair = ev
                    .attributes
                    .get("proxy.duplicate_status_pair")
                    .and_then(Value::as_str)
                    .unwrap_or("?->?");
                anomalies.push(RuntimeAnomaly {
                    kind: "non_idempotent_burst".into(),
                    severity: "high".into(),
                    service_or_workflow: op_key.clone(),
                    summary: format!(
                        "Identical mutating request replayed within 5s on '{op_key}' (status pair {pair}); verify idempotency protection."
                    ),
                    evidence_trace_ids: vec![ev.trace_id.clone()],
                });
            }
        }
    }

    anomalies
}

/// Detects directed cycles in the observed `CALLS` edges of a `BehaviourGraph` via DFS.
pub fn detect_dependency_cycles(graph: &BehaviourGraph) -> Vec<Vec<String>> {
    let mut adj: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for edge in &graph.edges {
        if edge.relation == RelationshipKind::Calls {
            adj.entry(edge.source.as_str())
                .or_default()
                .push(edge.target.as_str());
        }
    }
    let mut state: BTreeMap<&str, u8> = BTreeMap::new(); // 0=unvisited, 1=visiting, 2=done
    let mut stack: Vec<&str> = Vec::new();
    let mut cycles: Vec<Vec<String>> = Vec::new();
    let mut seen_keys: BTreeSet<String> = BTreeSet::new();

    for &node in adj.keys() {
        if state.get(node).copied().unwrap_or(0) == 0 {
            dfs_cycle(
                node,
                &adj,
                &mut state,
                &mut stack,
                &mut cycles,
                &mut seen_keys,
            );
        }
    }
    cycles.truncate(10);
    cycles
}

fn dfs_cycle<'a>(
    node: &'a str,
    adj: &BTreeMap<&'a str, Vec<&'a str>>,
    state: &mut BTreeMap<&'a str, u8>,
    stack: &mut Vec<&'a str>,
    cycles: &mut Vec<Vec<String>>,
    seen_keys: &mut BTreeSet<String>,
) {
    state.insert(node, 1);
    stack.push(node);
    if let Some(neighbors) = adj.get(node) {
        for &next in neighbors {
            match state.get(next).copied().unwrap_or(0) {
                0 => dfs_cycle(next, adj, state, stack, cycles, seen_keys),
                1 => {
                    if let Some(pos) = stack.iter().position(|&n| n == next) {
                        let mut cyc: Vec<String> =
                            stack[pos..].iter().map(|s| (*s).to_string()).collect();
                        cyc.push(next.to_string());
                        let key = cyc.join("->");
                        if seen_keys.insert(key) && cycles.len() < 10 {
                            cycles.push(cyc);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    stack.pop();
    state.insert(node, 2);
}

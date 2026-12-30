use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use verprax_core::crypto::{crc32, sha256_hex, short_id};
use verprax_core::fs_util::{FileLockGuard, atomic_write_bytes, default_data_dir};
use verprax_core::json::Value;
use verprax_core::time::{now_rfc3339, parse_rfc3339_to_unix_ms, rfc3339_days_ago};
use verprax_core::vjson;
use verprax_domain::{
    AuditEntry, BehaviourMemoryEntry, CanonicalEvent, EvidenceClass, StoreDiagnostics,
    StoredContract, StoredScenario, VerificationRecord, WorkspaceRecord,
};

pub const STORE_SCHEMA_VERSION: u32 = 2;
const COMPACT_AFTER_RECORDS: usize = 2_000;
const COMPACT_AFTER_BYTES: u64 = 4 * 1024 * 1024;
const MAX_EVENTS_PER_WORKSPACE: usize = 10_000;
const MAX_AUDIT_ENTRIES: usize = 5_000;
const GENESIS_RECEIPT_HASH: &str =
    "0000000000000000000000000000000000000000000000000000000000000000";

/// Tamper-evident hash-chained execution receipt sealing a `VerificationRecord`.
#[derive(Debug, Clone)]
pub struct ExecutionReceipt {
    pub seq: u64,
    pub verification_id: String,
    pub workspace_id: String,
    pub command_sha256: String,
    pub status: String,
    pub exit_code: Option<i32>,
    pub evidence_class: String,
    pub artifact_sha256: Option<String>,
    pub git_commit: Option<String>,
    pub recorded_at: String,
    pub prev_receipt_sha256: String,
    pub receipt_sha256: String,
}

impl ExecutionReceipt {
    fn compute_hash(&self) -> String {
        let exit_s = self.exit_code.map(|c| c.to_string()).unwrap_or_default();
        let art_s = self.artifact_sha256.as_deref().unwrap_or("");
        let git_s = self.git_commit.as_deref().unwrap_or("");
        let canonical = format!(
            "v1|{}|{}|{}|{}|{}|{exit_s}|{}|{art_s}|{git_s}|{}|{}",
            self.seq,
            self.verification_id,
            self.workspace_id,
            self.command_sha256,
            self.status,
            self.evidence_class,
            self.recorded_at,
            self.prev_receipt_sha256
        );
        sha256_hex(canonical.as_bytes())
    }

    pub fn seal_from_record(seq: u64, prev_hash: &str, ver: &VerificationRecord) -> Self {
        let mut receipt = Self {
            seq,
            verification_id: ver.id.clone(),
            workspace_id: ver.workspace_id.clone(),
            command_sha256: sha256_hex(ver.command_or_scenario.as_bytes()),
            status: ver.status.clone(),
            exit_code: ver.exit_code,
            evidence_class: ver.evidence_class.as_str().to_string(),
            artifact_sha256: ver.artifact_sha256.clone(),
            git_commit: ver.git_commit.clone(),
            recorded_at: ver.recorded_at.clone(),
            prev_receipt_sha256: prev_hash.to_string(),
            receipt_sha256: String::new(),
        };
        receipt.receipt_sha256 = receipt.compute_hash();
        receipt
    }

    pub fn to_json(&self) -> Value {
        vjson!({
            "seq": (self.seq),
            "verification_id": (&self.verification_id),
            "workspace_id": (&self.workspace_id),
            "command_sha256": (&self.command_sha256),
            "status": (&self.status),
            "exit_code": (self.exit_code.map(|c| c as i64)),
            "evidence_class": (&self.evidence_class),
            "artifact_sha256": (self.artifact_sha256.clone()),
            "git_commit": (self.git_commit.clone()),
            "recorded_at": (&self.recorded_at),
            "prev_receipt_sha256": (&self.prev_receipt_sha256),
            "receipt_sha256": (&self.receipt_sha256)
        })
    }

    pub fn from_json(v: &Value) -> Option<Self> {
        Some(Self {
            seq: v.get_u64("seq")?,
            verification_id: v.get_str("verification_id")?.to_string(),
            workspace_id: v.get_str("workspace_id")?.to_string(),
            command_sha256: v.get_str("command_sha256")?.to_string(),
            status: v.get_str("status")?.to_string(),
            exit_code: v.get_i64("exit_code").map(|x| x as i32),
            evidence_class: v.get_str("evidence_class")?.to_string(),
            artifact_sha256: v.get_str("artifact_sha256").map(String::from),
            git_commit: v.get_str("git_commit").map(String::from),
            recorded_at: v.get_str("recorded_at")?.to_string(),
            prev_receipt_sha256: v.get_str("prev_receipt_sha256")?.to_string(),
            receipt_sha256: v.get_str("receipt_sha256")?.to_string(),
        })
    }
}

/// Result of cryptographically verifying the entire receipt hash chain against stored records.
#[derive(Debug, Clone)]
pub struct ReceiptChainReport {
    pub ok: bool,
    pub receipt_count: usize,
    pub head_sha256: String,
    pub tampered_at_seq: Option<u64>,
    pub tampered_verification_id: Option<String>,
    pub reason: Option<String>,
}

impl ReceiptChainReport {
    pub fn to_json(&self) -> Value {
        vjson!({
            "ok": (self.ok),
            "receipt_count": (self.receipt_count as i64),
            "head_sha256": (&self.head_sha256),
            "tampered_at_seq": (self.tampered_at_seq),
            "tampered_verification_id": (self.tampered_verification_id.clone()),
            "reason": (self.reason.clone())
        })
    }
}

#[derive(Debug, Clone)]
struct StoreState {
    schema_version: u32,
    snapshot_generation: u64,
    workspaces: BTreeMap<String, WorkspaceRecord>,
    workspace_by_root: BTreeMap<String, String>,
    events: Vec<CanonicalEvent>,
    event_fingerprints: BTreeSet<String>,
    memory: BTreeMap<String, BehaviourMemoryEntry>,
    contracts: BTreeMap<String, StoredContract>,
    scenarios: BTreeMap<String, StoredScenario>,
    verifications: Vec<VerificationRecord>,
    receipts: Vec<ExecutionReceipt>,
    audit_logs: Vec<AuditEntry>,
    retention_runs: Vec<Value>,
}

impl Default for StoreState {
    fn default() -> Self {
        Self {
            schema_version: STORE_SCHEMA_VERSION,
            snapshot_generation: 0,
            workspaces: BTreeMap::new(),
            workspace_by_root: BTreeMap::new(),
            events: Vec::new(),
            event_fingerprints: BTreeSet::new(),
            memory: BTreeMap::new(),
            contracts: BTreeMap::new(),
            scenarios: BTreeMap::new(),
            verifications: Vec::new(),
            receipts: Vec::new(),
            audit_logs: Vec::new(),
            retention_runs: Vec::new(),
        }
    }
}

impl StoreState {
    fn apply_mutation(&mut self, op: &Value) {
        let Some(kind) = op.get_str("op") else {
            return;
        };
        let Some(data) = op.get("data") else {
            return;
        };
        match kind {
            "upsert_workspace" => {
                if let Some(ws) = WorkspaceRecord::from_json(data) {
                    if let Some(existing_id) = self.workspace_by_root.get(&ws.root_path).cloned() {
                        if let Some(existing) = self.workspaces.get_mut(&existing_id) {
                            existing.slug = ws.slug;
                            existing.name = ws.name;
                            existing.git_root = ws.git_root;
                            existing.git_branch = ws.git_branch;
                            existing.git_commit = ws.git_commit;
                            existing.languages = ws.languages;
                            existing.frameworks = ws.frameworks;
                            existing.monorepo_packages = ws.monorepo_packages;
                            existing.test_commands = ws.test_commands;
                            existing.last_indexed_at = ws.last_indexed_at;
                        }
                    } else {
                        self.workspace_by_root
                            .insert(ws.root_path.clone(), ws.id.clone());
                        self.workspaces.insert(ws.id.clone(), ws);
                    }
                }
            }
            "insert_event" => {
                if let Some(ev) = CanonicalEvent::from_json(data) {
                    let fp = format!("{}::{}", ev.workspace_id, ev.fingerprint);
                    if self.event_fingerprints.insert(fp) {
                        self.events.push(ev);
                    }
                }
            }
            "upsert_memory" => {
                if let Some(mem) = BehaviourMemoryEntry::from_json(data) {
                    self.memory.insert(mem.id.clone(), mem);
                }
            }
            "upsert_contract" => {
                if let Some(ctr) = StoredContract::from_json(data) {
                    self.contracts.insert(ctr.id.clone(), ctr);
                }
            }
            "upsert_scenario" => {
                if let Some(scn) = StoredScenario::from_json(data) {
                    self.scenarios.insert(scn.id.clone(), scn);
                }
            }
            "insert_verification" => {
                if let Some(ver) = VerificationRecord::from_json(data) {
                    let prev_hash = self
                        .receipts
                        .last()
                        .map(|r| r.receipt_sha256.as_str())
                        .unwrap_or(GENESIS_RECEIPT_HASH);
                    let seq = self.receipts.len() as u64 + 1;
                    let receipt = ExecutionReceipt::seal_from_record(seq, prev_hash, &ver);
                    self.receipts.push(receipt);
                    self.verifications.push(ver);
                }
            }
            "insert_audit" => {
                if let Some(aud) = AuditEntry::from_json(data) {
                    self.audit_logs.push(aud);
                    if self.audit_logs.len() > MAX_AUDIT_ENTRIES {
                        let excess = self.audit_logs.len() - MAX_AUDIT_ENTRIES;
                        self.audit_logs.drain(0..excess);
                    }
                }
            }
            "prune_events" => {
                if let (Some(ws_id), Some(cutoff)) =
                    (data.get_str("workspace_id"), data.get_str("cutoff_iso"))
                {
                    let cutoff_ms = parse_rfc3339_to_unix_ms(cutoff).unwrap_or(0);
                    let mut kept = Vec::with_capacity(self.events.len());
                    for ev in self.events.drain(..) {
                        let ev_ms = if ev.timestamp_unix_ms > 0 {
                            ev.timestamp_unix_ms
                        } else {
                            parse_rfc3339_to_unix_ms(&ev.timestamp).unwrap_or(i64::MAX)
                        };
                        if ev.workspace_id == ws_id && ev_ms < cutoff_ms {
                            self.event_fingerprints
                                .remove(&format!("{}::{}", ev.workspace_id, ev.fingerprint));
                        } else {
                            kept.push(ev);
                        }
                    }
                    self.events = kept;
                    self.retention_runs.push(data.clone());
                }
            }
            "trim_events" => {
                if let (Some(ws_id), Some(max_keep)) =
                    (data.get_str("workspace_id"), data.get_u64("max_keep"))
                {
                    let max_keep = max_keep as usize;
                    let mut ws_indices: Vec<(i64, usize)> = self
                        .events
                        .iter()
                        .enumerate()
                        .filter(|(_, e)| e.workspace_id == ws_id)
                        .map(|(i, e)| (e.timestamp_unix_ms, i))
                        .collect();
                    if ws_indices.len() > max_keep {
                        ws_indices.sort_by_key(|&(ts, idx)| (ts, idx));
                        let drop_count = ws_indices.len() - max_keep;
                        let drop_set: BTreeSet<usize> = ws_indices
                            .into_iter()
                            .take(drop_count)
                            .map(|(_, i)| i)
                            .collect();
                        let mut kept = Vec::with_capacity(self.events.len() - drop_set.len());
                        for (i, ev) in self.events.drain(..).enumerate() {
                            if drop_set.contains(&i) {
                                self.event_fingerprints
                                    .remove(&format!("{}::{}", ev.workspace_id, ev.fingerprint));
                            } else {
                                kept.push(ev);
                            }
                        }
                        self.events = kept;
                    }
                }
            }
            _ => {}
        }
    }

    fn to_snapshot_json(&self) -> Value {
        let workspaces: Vec<Value> = self
            .workspaces
            .values()
            .map(WorkspaceRecord::to_json)
            .collect();
        let events: Vec<Value> = self.events.iter().map(CanonicalEvent::to_json).collect();
        let memory: Vec<Value> = self
            .memory
            .values()
            .map(BehaviourMemoryEntry::to_json)
            .collect();
        let contracts: Vec<Value> = self
            .contracts
            .values()
            .map(StoredContract::to_json)
            .collect();
        let scenarios: Vec<Value> = self
            .scenarios
            .values()
            .map(StoredScenario::to_json)
            .collect();
        let verifications: Vec<Value> = self
            .verifications
            .iter()
            .map(VerificationRecord::to_json)
            .collect();
        let receipts: Vec<Value> = self
            .receipts
            .iter()
            .map(ExecutionReceipt::to_json)
            .collect();
        let audit_logs: Vec<Value> = self.audit_logs.iter().map(AuditEntry::to_json).collect();
        vjson!({
            "schema_version": (self.schema_version),
            "snapshot_generation": (self.snapshot_generation),
            "workspaces": (workspaces),
            "events": (events),
            "memory": (memory),
            "contracts": (contracts),
            "scenarios": (scenarios),
            "verifications": (verifications),
            "receipts": (receipts),
            "audit_logs": (audit_logs),
            "retention_runs": (self.retention_runs.clone())
        })
    }

    fn from_snapshot_json(v: &Value) -> Result<Self, String> {
        let mut s = Self::default();
        let ver = v.get_u64("schema_version").unwrap_or(1) as u32;
        if ver > STORE_SCHEMA_VERSION {
            return Err(format!(
                "store schema version {ver} is newer than supported version {STORE_SCHEMA_VERSION}"
            ));
        }
        s.schema_version = STORE_SCHEMA_VERSION;
        s.snapshot_generation = v.get_u64("snapshot_generation").unwrap_or(0);

        if let Some(arr) = v.get_array("workspaces") {
            for item in arr {
                if let Some(ws) = WorkspaceRecord::from_json(item) {
                    s.workspace_by_root
                        .insert(ws.root_path.clone(), ws.id.clone());
                    s.workspaces.insert(ws.id.clone(), ws);
                }
            }
        }
        if let Some(arr) = v.get_array("events") {
            for item in arr {
                if let Some(ev) = CanonicalEvent::from_json(item) {
                    let fp = format!("{}::{}", ev.workspace_id, ev.fingerprint);
                    if s.event_fingerprints.insert(fp) {
                        s.events.push(ev);
                    }
                }
            }
        }
        if let Some(arr) = v.get_array("memory") {
            for item in arr {
                if let Some(m) = BehaviourMemoryEntry::from_json(item) {
                    s.memory.insert(m.id.clone(), m);
                }
            }
        }
        if let Some(arr) = v.get_array("contracts") {
            for item in arr {
                if let Some(c) = StoredContract::from_json(item) {
                    s.contracts.insert(c.id.clone(), c);
                }
            }
        }
        if let Some(arr) = v.get_array("scenarios") {
            for item in arr {
                if let Some(sc) = StoredScenario::from_json(item) {
                    s.scenarios.insert(sc.id.clone(), sc);
                }
            }
        }
        if let Some(arr) = v.get_array("verifications") {
            for item in arr {
                if let Some(vr) = VerificationRecord::from_json(item) {
                    s.verifications.push(vr);
                }
            }
        }
        if let Some(arr) = v.get_array("receipts") {
            for item in arr {
                if let Some(rc) = ExecutionReceipt::from_json(item) {
                    s.receipts.push(rc);
                }
            }
        }
        if let Some(arr) = v.get_array("audit_logs") {
            for item in arr {
                if let Some(au) = AuditEntry::from_json(item) {
                    s.audit_logs.push(au);
                }
            }
        }
        if let Some(arr) = v.get_array("retention_runs") {
            s.retention_runs = arr.to_vec();
        }
        Ok(s)
    }

    fn verify_receipt_chain(&self) -> ReceiptChainReport {
        // Legacy snapshots written before receipt chaining existed stay readable cleanly.
        if self.receipts.is_empty() && self.verifications.is_empty() {
            return ReceiptChainReport {
                ok: true,
                receipt_count: 0,
                head_sha256: GENESIS_RECEIPT_HASH.into(),
                tampered_at_seq: None,
                tampered_verification_id: None,
                reason: None,
            };
        }
        if self.receipts.is_empty() && !self.verifications.is_empty() {
            return ReceiptChainReport {
                ok: true,
                receipt_count: 0,
                head_sha256: GENESIS_RECEIPT_HASH.into(),
                tampered_at_seq: None,
                tampered_verification_id: None,
                reason: Some(format!(
                    "legacy snapshot contains {} pre-receipt verification record(s)",
                    self.verifications.len()
                )),
            };
        }
        let ver_by_id: BTreeMap<&str, &VerificationRecord> = self
            .verifications
            .iter()
            .map(|v| (v.id.as_str(), v))
            .collect();
        let mut expected_prev = GENESIS_RECEIPT_HASH;
        let mut seen_ids = BTreeSet::new();
        for (idx, rc) in self.receipts.iter().enumerate() {
            let expected_seq = idx as u64 + 1;
            if rc.seq != expected_seq {
                return ReceiptChainReport {
                    ok: false,
                    receipt_count: self.receipts.len(),
                    head_sha256: expected_prev.into(),
                    tampered_at_seq: Some(rc.seq),
                    tampered_verification_id: Some(rc.verification_id.clone()),
                    reason: Some(format!(
                        "sequence break: expected seq={expected_seq}, found seq={}",
                        rc.seq
                    )),
                };
            }
            if rc.prev_receipt_sha256 != expected_prev {
                return ReceiptChainReport {
                    ok: false,
                    receipt_count: self.receipts.len(),
                    head_sha256: expected_prev.into(),
                    tampered_at_seq: Some(rc.seq),
                    tampered_verification_id: Some(rc.verification_id.clone()),
                    reason: Some("prev_receipt_sha256 chain link broken".into()),
                };
            }
            let recomputed = rc.compute_hash();
            if recomputed != rc.receipt_sha256 {
                return ReceiptChainReport {
                    ok: false,
                    receipt_count: self.receipts.len(),
                    head_sha256: expected_prev.into(),
                    tampered_at_seq: Some(rc.seq),
                    tampered_verification_id: Some(rc.verification_id.clone()),
                    reason: Some("receipt_sha256 digest mismatch".into()),
                };
            }
            let Some(ver) = ver_by_id.get(rc.verification_id.as_str()) else {
                return ReceiptChainReport {
                    ok: false,
                    receipt_count: self.receipts.len(),
                    head_sha256: rc.receipt_sha256.clone(),
                    tampered_at_seq: Some(rc.seq),
                    tampered_verification_id: Some(rc.verification_id.clone()),
                    reason: Some("sealed verification record missing from store".into()),
                };
            };
            let cmd_sha = sha256_hex(ver.command_or_scenario.as_bytes());
            if ver.status != rc.status
                || ver.exit_code != rc.exit_code
                || ver.artifact_sha256 != rc.artifact_sha256
                || ver.evidence_class.as_str() != rc.evidence_class
                || ver.git_commit != rc.git_commit
                || cmd_sha != rc.command_sha256
            {
                return ReceiptChainReport {
                    ok: false,
                    receipt_count: self.receipts.len(),
                    head_sha256: rc.receipt_sha256.clone(),
                    tampered_at_seq: Some(rc.seq),
                    tampered_verification_id: Some(rc.verification_id.clone()),
                    reason: Some(format!(
                        "verification record '{}' was modified after sealing",
                        rc.verification_id
                    )),
                };
            }
            seen_ids.insert(rc.verification_id.as_str());
            expected_prev = rc.receipt_sha256.as_str();
        }
        // Detect unsealed verification records injected directly into storage
        if let Some(extra) = self
            .verifications
            .iter()
            .find(|v| !seen_ids.contains(v.id.as_str()))
        {
            return ReceiptChainReport {
                ok: false,
                receipt_count: self.receipts.len(),
                head_sha256: expected_prev.into(),
                tampered_at_seq: None,
                tampered_verification_id: Some(extra.id.clone()),
                reason: Some(format!(
                    "unsealed verification record '{}' found outside receipt chain",
                    extra.id
                )),
            };
        }
        ReceiptChainReport {
            ok: true,
            receipt_count: self.receipts.len(),
            head_sha256: expected_prev.into(),
            tampered_at_seq: None,
            tampered_verification_id: None,
            reason: None,
        }
    }

    fn verify_invariants(&self) -> bool {
        // Every workspace_by_root entry points to an existing workspace with matching root_path
        for (root, id) in &self.workspace_by_root {
            if !self
                .workspaces
                .get(id)
                .is_some_and(|w| &w.root_path == root)
            {
                return false;
            }
        }
        self.event_fingerprints.len() == self.events.len() && self.verify_receipt_chain().ok
    }
}

struct InnerStore {
    state: StoreState,
    wal_records: usize,
    wal_bytes: u64,
    corrupted_wal_records_skipped: usize,
    last_disk_signature: (u64, u128, u64, u128), // (snap_len, snap_mtime_ns, wal_len, wal_mtime_ns)
}

/// Thread-safe, cross-process-locked, crash-safe embedded store backed by atomic snapshots + CRC32 WAL.
/// Requires zero external databases, zero C libraries, and zero third-party crates.
#[derive(Clone)]
pub struct LocalStore {
    data_dir: Option<PathBuf>,
    inner: Arc<Mutex<InnerStore>>,
}

impl std::fmt::Debug for LocalStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalStore")
            .field("data_dir", &self.data_dir)
            .finish()
    }
}

impl LocalStore {
    pub fn open_local(custom_dir: Option<PathBuf>) -> io::Result<Self> {
        let dir = custom_dir.unwrap_or_else(default_data_dir);
        fs::create_dir_all(&dir)?;
        let _lock = FileLockGuard::acquire(&dir.join("verprax.lock"), 5_000)?;
        let loaded = load_from_dir(&dir)?;
        Ok(Self {
            data_dir: Some(dir),
            inner: Arc::new(Mutex::new(loaded)),
        })
    }

    pub fn open_in_memory() -> Self {
        Self {
            data_dir: None,
            inner: Arc::new(Mutex::new(InnerStore {
                state: StoreState::default(),
                wal_records: 0,
                wal_bytes: 0,
                corrupted_wal_records_skipped: 0,
                last_disk_signature: (0, 0, 0, 0),
            })),
        }
    }

    pub fn data_dir_display(&self) -> String {
        self.data_dir
            .as_ref()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|| ":memory:".into())
    }

    fn with_read<R, F: FnOnce(&StoreState) -> R>(&self, f: F) -> R {
        self.refresh_if_external_change();
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        f(&guard.state)
    }

    fn refresh_if_external_change(&self) {
        let Some(ref dir) = self.data_dir else {
            return;
        };
        let sig = disk_signature(dir);
        let needs_reload = self
            .inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .last_disk_signature
            != sig;
        if needs_reload
            && let Ok(_lock) = FileLockGuard::acquire(&dir.join("verprax.lock"), 2_000)
            && let Ok(reloaded) = load_from_dir(dir)
        {
            *self.inner.lock().unwrap_or_else(|e| e.into_inner()) = reloaded;
        }
    }

    fn commit_ops(&self, ops: &[Value]) -> io::Result<()> {
        if ops.is_empty() {
            return Ok(());
        }
        let Some(ref dir) = self.data_dir else {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            for op in ops {
                guard.state.apply_mutation(op);
            }
            return Ok(());
        };

        let _lock = FileLockGuard::acquire(&dir.join("verprax.lock"), 5_000)?;
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        // Reload latest committed state if another process wrote while we were idle
        if guard.last_disk_signature != disk_signature(dir)
            && let Ok(reloaded) = load_from_dir(dir)
        {
            *guard = reloaded;
        }

        let wal_path = dir.join("wal.log");
        let mut wal_file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&wal_path)?;
        let mut added_bytes = 0u64;
        for op in ops {
            let line = encode_wal_frame(op);
            wal_file.write_all(line.as_bytes())?;
            added_bytes += line.len() as u64;
            guard.state.apply_mutation(op);
        }
        wal_file.sync_all()?;
        drop(wal_file);

        guard.wal_records += ops.len();
        guard.wal_bytes += added_bytes;

        if guard.wal_records >= COMPACT_AFTER_RECORDS || guard.wal_bytes >= COMPACT_AFTER_BYTES {
            compact_locked(dir, &mut guard)?;
        } else {
            guard.last_disk_signature = disk_signature(dir);
        }
        Ok(())
    }

    pub fn upsert_workspace(&self, ws: WorkspaceRecord) -> io::Result<String> {
        let existing_id = self.with_read(|s| s.workspace_by_root.get(&ws.root_path).cloned());
        let id = existing_id.unwrap_or_else(|| ws.id.clone());
        let op = vjson!({
            "op": "upsert_workspace",
            "data": (ws.to_json())
        });
        self.commit_ops(&[op])?;
        Ok(id)
    }

    pub fn get_workspace(&self, workspace_id: &str) -> Option<WorkspaceRecord> {
        self.with_read(|s| s.workspaces.get(workspace_id).cloned())
    }

    pub fn list_workspaces(&self) -> Vec<WorkspaceRecord> {
        self.with_read(|s| s.workspaces.values().cloned().collect())
    }

    pub fn insert_telemetry_events(
        &self,
        workspace_id: &str,
        environment_name: &str,
        events: &[CanonicalEvent],
    ) -> io::Result<usize> {
        let existing_fps: BTreeSet<String> = self.with_read(|s| {
            s.event_fingerprints
                .iter()
                .filter(|fp| fp.starts_with(&format!("{workspace_id}::")))
                .cloned()
                .collect()
        });

        let mut ops = Vec::new();
        let mut seen_batch = BTreeSet::new();
        for ev in events {
            let mut copy = ev.clone();
            copy.workspace_id = workspace_id.to_string();
            copy.environment_name = environment_name.to_string();
            if copy.fingerprint.is_empty() {
                copy.fingerprint = format!(
                    "{}:{}:{}:{}",
                    environment_name, copy.trace_id, copy.span_id, copy.operation_name
                );
            }
            let full_fp = format!("{workspace_id}::{}", copy.fingerprint);
            if !existing_fps.contains(&full_fp) && seen_batch.insert(full_fp) {
                ops.push(vjson!({
                    "op": "insert_event",
                    "data": (copy.to_json())
                }));
            }
        }
        let count = ops.len();
        self.commit_ops(&ops)?;

        // Bound retained events per workspace by pruning expired telemetry first,
        // then deterministically trimming oldest events if bursts exceed MAX_EVENTS_PER_WORKSPACE.
        let total = self.count_workspace_events(workspace_id);
        if total > MAX_EVENTS_PER_WORKSPACE {
            let _ = self.prune_expired_telemetry(workspace_id, 30);
            if self.count_workspace_events(workspace_id) > MAX_EVENTS_PER_WORKSPACE {
                let trim_op = vjson!({
                    "op": "trim_events",
                    "data": {
                        "workspace_id": workspace_id,
                        "max_keep": (MAX_EVENTS_PER_WORKSPACE as u64)
                    }
                });
                let _ = self.commit_ops(&[trim_op]);
            }
        }
        Ok(count)
    }

    pub fn list_events(&self, workspace_id: &str, limit: usize) -> Vec<CanonicalEvent> {
        let cap = limit.clamp(1, 1000);
        self.with_read(|s| {
            let mut out: Vec<CanonicalEvent> = s
                .events
                .iter()
                .filter(|e| e.workspace_id == workspace_id)
                .cloned()
                .collect();
            out.sort_by_key(|a| std::cmp::Reverse(a.timestamp_unix_ms));
            out.truncate(cap);
            out
        })
    }

    pub fn get_trace_events(&self, workspace_id: &str, trace_id: &str) -> Vec<CanonicalEvent> {
        self.with_read(|s| {
            let mut out: Vec<CanonicalEvent> = s
                .events
                .iter()
                .filter(|e| e.workspace_id == workspace_id && e.trace_id == trace_id)
                .cloned()
                .collect();
            out.sort_by_key(|e| e.timestamp_unix_ms);
            out
        })
    }

    pub fn count_workspace_events(&self, workspace_id: &str) -> usize {
        self.with_read(|s| {
            s.events
                .iter()
                .filter(|e| e.workspace_id == workspace_id)
                .count()
        })
    }

    pub fn upsert_behaviour_memory(&self, entry: &BehaviourMemoryEntry) -> io::Result<()> {
        let op = vjson!({
            "op": "upsert_memory",
            "data": (entry.to_json())
        });
        self.commit_ops(&[op])
    }

    pub fn list_behaviour_memory(&self, workspace_id: &str) -> Vec<BehaviourMemoryEntry> {
        self.with_read(|s| {
            let mut out: Vec<BehaviourMemoryEntry> = s
                .memory
                .values()
                .filter(|m| m.workspace_id == workspace_id)
                .cloned()
                .collect();
            out.sort_by(|a, b| {
                a.stale
                    .cmp(&b.stale)
                    .then_with(|| b.updated_at.cmp(&a.updated_at))
            });
            out
        })
    }

    pub fn search_behaviour_memory(
        &self,
        workspace_id: &str,
        query: Option<&str>,
        limit: usize,
    ) -> Vec<BehaviourMemoryEntry> {
        let cap = limit.clamp(1, 50);
        let entries = self.list_behaviour_memory(workspace_id);
        let q = query.unwrap_or("").trim().to_ascii_lowercase();
        if q.is_empty() {
            return entries.into_iter().take(cap).collect();
        }
        let terms: Vec<&str> = q
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|t| t.len() >= 2)
            .collect();
        let mut scored: Vec<(usize, BehaviourMemoryEntry)> = entries
            .into_iter()
            .filter_map(|m| {
                let hay = format!("{} {} {}", m.kind, m.title, m.summary).to_ascii_lowercase();
                let score = if terms.is_empty() {
                    usize::from(hay.contains(&q))
                } else {
                    terms.iter().filter(|t| hay.contains(**t)).count()
                };
                (score > 0).then_some((score, m))
            })
            .collect();
        scored.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.stale.cmp(&b.1.stale))
                .then_with(|| b.1.updated_at.cmp(&a.1.updated_at))
        });
        scored.into_iter().take(cap).map(|(_, m)| m).collect()
    }

    pub fn upsert_contract(&self, contract: &StoredContract) -> io::Result<()> {
        let op = vjson!({
            "op": "upsert_contract",
            "data": (contract.to_json())
        });
        self.commit_ops(&[op])
    }

    pub fn list_contracts(&self, workspace_id: &str) -> Vec<StoredContract> {
        self.with_read(|s| {
            let mut out: Vec<StoredContract> = s
                .contracts
                .values()
                .filter(|c| c.workspace_id == workspace_id)
                .cloned()
                .collect();
            out.sort_by(|a, b| {
                a.contract_key
                    .cmp(&b.contract_key)
                    .then_with(|| b.version.cmp(&a.version))
            });
            out
        })
    }

    pub fn upsert_scenario(&self, scenario: &StoredScenario) -> io::Result<()> {
        let op = vjson!({
            "op": "upsert_scenario",
            "data": (scenario.to_json())
        });
        self.commit_ops(&[op])
    }

    pub fn list_scenarios(&self, workspace_id: &str) -> Vec<StoredScenario> {
        self.with_read(|s| {
            let mut out: Vec<StoredScenario> = s
                .scenarios
                .values()
                .filter(|sc| sc.workspace_id == workspace_id)
                .cloned()
                .collect();
            out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
            out.truncate(100);
            out
        })
    }

    /// Persists a verification record enforcing truthful provenance:
    /// self-reported harness submissions stay `HarnessReported` unless corroborated by
    /// a verified on-disk artifact SHA-256 (`ArtifactCorrelated`) or direct telemetry (`RuntimeObserved`).
    pub fn record_verification_result(&self, record: &VerificationRecord) -> io::Result<String> {
        let mut copy = record.clone();
        copy.evidence_class = if copy.evidence_class == EvidenceClass::RuntimeObserved {
            EvidenceClass::RuntimeObserved
        } else if !copy.artifact_refs.is_empty() && copy.artifact_sha256.is_some() {
            EvidenceClass::ArtifactCorrelated
        } else {
            EvidenceClass::HarnessReported
        };
        let id = copy.id.clone();
        let op = vjson!({
            "op": "insert_verification",
            "data": (copy.to_json())
        });
        self.commit_ops(&[op])?;
        Ok(id)
    }

    pub fn list_verification_results(
        &self,
        workspace_id: &str,
        limit: usize,
    ) -> Vec<VerificationRecord> {
        let cap = limit.clamp(1, 100);
        self.with_read(|s| {
            let mut out: Vec<VerificationRecord> = s
                .verifications
                .iter()
                .filter(|v| v.workspace_id == workspace_id)
                .cloned()
                .collect();
            out.sort_by(|a, b| b.recorded_at.cmp(&a.recorded_at));
            out.truncate(cap);
            out
        })
    }

    pub fn record_audit(
        &self,
        workspace_id: Option<&str>,
        actor: &str,
        action: &str,
        target: &str,
        outcome: &str,
        details: Value,
    ) -> io::Result<()> {
        let entry = AuditEntry {
            id: short_id("aud"),
            workspace_id: workspace_id.map(String::from),
            actor: actor.to_string(),
            action: action.to_string(),
            target: target.to_string(),
            outcome: outcome.to_string(),
            details,
            created_at: now_rfc3339(),
        };
        let op = vjson!({
            "op": "insert_audit",
            "data": (entry.to_json())
        });
        self.commit_ops(&[op])
    }

    pub fn prune_expired_telemetry(
        &self,
        workspace_id: &str,
        retention_days: i64,
    ) -> io::Result<usize> {
        let cutoff = rfc3339_days_ago(retention_days.max(1));
        let cutoff_ms = parse_rfc3339_to_unix_ms(&cutoff).unwrap_or(0);
        let deleted = self.with_read(|s| {
            s.events
                .iter()
                .filter(|e| {
                    let ms = if e.timestamp_unix_ms > 0 {
                        e.timestamp_unix_ms
                    } else {
                        parse_rfc3339_to_unix_ms(&e.timestamp).unwrap_or(i64::MAX)
                    };
                    e.workspace_id == workspace_id && ms < cutoff_ms
                })
                .count()
        });
        let op = vjson!({
            "op": "prune_events",
            "data": {
                "id": (short_id("ret")),
                "workspace_id": workspace_id,
                "cutoff_iso": cutoff,
                "deleted_events": deleted,
                "executed_at": (now_rfc3339())
            }
        });
        self.commit_ops(&[op])?;
        if let Some(ref dir) = self.data_dir {
            let _lock = FileLockGuard::acquire(&dir.join("verprax.lock"), 5_000)?;
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            compact_locked(dir, &mut guard)?;
        }
        Ok(deleted)
    }

    /// Creates a consistent, checksummed JSON snapshot backup (refuses to overwrite existing files).
    pub fn backup_to_path(&self, destination: &Path) -> io::Result<()> {
        if destination.exists() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!(
                    "refusing to overwrite existing backup at '{}'",
                    destination.display()
                ),
            ));
        }
        let payload = self.with_read(|s| s.to_snapshot_json().to_json_pretty());
        let checksum = crc32(payload.as_bytes());
        let wrapped = vjson!({
            "format": "verprax-backup-v1",
            "crc32_hex": (format!("{checksum:08x}")),
            "created_at": (now_rfc3339()),
            "payload": (Value::parse(&payload).unwrap_or(Value::Null))
        });
        atomic_write_bytes(destination, wrapped.to_json_pretty().as_bytes())
    }

    /// Validates checksum & schema of a backup snapshot and restores it atomically.
    pub fn restore_from_path(&self, source: &Path) -> io::Result<StoreDiagnostics> {
        let raw = fs::read_to_string(source)?;
        let doc = Value::parse(&raw)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
        let (state_val, checksum_ok) = if doc.get_str("format") == Some("verprax-backup-v1") {
            let payload = doc.get("payload").ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidData, "backup missing payload")
            })?;
            let claimed = doc.get_str("crc32_hex").unwrap_or("");
            let pretty = payload.to_json_pretty();
            let actual = format!("{:08x}", crc32(pretty.as_bytes()));
            (payload, claimed.eq_ignore_ascii_case(&actual))
        } else {
            (&doc, true)
        };
        if !checksum_ok {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "backup CRC32 checksum mismatch; refusing to restore",
            ));
        }
        let state = StoreState::from_snapshot_json(state_val)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        if !state.verify_invariants() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "backup failed structural integrity invariants",
            ));
        }

        if let Some(ref dir) = self.data_dir {
            let _lock = FileLockGuard::acquire(&dir.join("verprax.lock"), 5_000)?;
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.state = state;
            compact_locked(dir, &mut guard)?;
        } else {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.state = state;
        }
        Ok(self.diagnostics())
    }

    /// Cryptographically verifies the hash-chained execution receipt ledger against stored records.
    pub fn verify_receipt_chain(&self) -> ReceiptChainReport {
        self.with_read(StoreState::verify_receipt_chain)
    }

    pub fn diagnostics(&self) -> StoreDiagnostics {
        self.refresh_if_external_change();
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let s = &guard.state;
        StoreDiagnostics {
            data_dir: self.data_dir_display(),
            integrity_ok: s.verify_invariants(),
            schema_version: s.schema_version,
            snapshot_generation: s.snapshot_generation,
            wal_records: guard.wal_records,
            wal_bytes: guard.wal_bytes,
            corrupted_wal_records_skipped: guard.corrupted_wal_records_skipped,
            workspace_count: s.workspaces.len(),
            telemetry_event_count: s.events.len(),
            memory_count: s.memory.len(),
            contract_count: s.contracts.len(),
            scenario_count: s.scenarios.len(),
            verification_count: s.verifications.len(),
            audit_count: s.audit_logs.len(),
        }
    }
}

fn encode_wal_frame(op: &Value) -> String {
    let payload = op.to_json_string();
    let checksum = crc32(payload.as_bytes());
    format!("{checksum:08x}|{payload}\n")
}

fn decode_wal_frame(line: &str) -> Option<Value> {
    let trimmed = line.trim_end_matches(['\r', '\n']);
    let (crc_hex, json_str) = trimmed.split_once('|')?;
    let expected = u32::from_str_radix(crc_hex, 16).ok()?;
    let actual = crc32(json_str.as_bytes());
    if expected != actual {
        return None;
    }
    Value::parse(json_str).ok()
}

fn file_sig(path: &Path) -> (u64, u128) {
    match fs::metadata(path) {
        Ok(m) => {
            let nanos = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            (m.len(), nanos)
        }
        Err(_) => (0, 0),
    }
}

fn disk_signature(dir: &Path) -> (u64, u128, u64, u128) {
    let (sl, sm) = file_sig(&dir.join("snapshot.json"));
    let (wl, wm) = file_sig(&dir.join("wal.log"));
    (sl, sm, wl, wm)
}

fn load_from_dir(dir: &Path) -> io::Result<InnerStore> {
    let snap_path = dir.join("snapshot.json");
    let mut state = if snap_path.is_file() {
        let raw = fs::read_to_string(&snap_path)?;
        let val = Value::parse(&raw).map_err(|e| {
            io::Error::new(io::ErrorKind::InvalidData, format!("corrupt snapshot: {e}"))
        })?;
        StoreState::from_snapshot_json(&val)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?
    } else {
        StoreState::default()
    };

    let wal_path = dir.join("wal.log");
    let mut wal_records = 0usize;
    let mut wal_bytes = 0u64;
    let mut corrupted_skipped = 0usize;
    if wal_path.is_file() {
        let raw_wal = fs::read_to_string(&wal_path)?;
        wal_bytes = raw_wal.len() as u64;
        for line in raw_wal.lines() {
            if line.trim().is_empty() {
                continue;
            }
            match decode_wal_frame(line) {
                Some(op) => {
                    state.apply_mutation(&op);
                    wal_records += 1;
                }
                None => {
                    // Safely ignore torn/corrupted WAL tail entries caused by crashes
                    corrupted_skipped += 1;
                }
            }
        }
    }

    Ok(InnerStore {
        state,
        wal_records,
        wal_bytes,
        corrupted_wal_records_skipped: corrupted_skipped,
        last_disk_signature: disk_signature(dir),
    })
}

fn compact_locked(dir: &Path, guard: &mut InnerStore) -> io::Result<()> {
    guard.state.snapshot_generation += 1;
    let snap_bytes = guard.state.to_snapshot_json().to_json_string();
    atomic_write_bytes(&dir.join("snapshot.json"), snap_bytes.as_bytes())?;
    atomic_write_bytes(&dir.join("wal.log"), b"")?;
    let manifest = vjson!({
        "engine": "verprax-wal-store",
        "schema_version": (STORE_SCHEMA_VERSION),
        "snapshot_generation": (guard.state.snapshot_generation),
        "updated_at": (now_rfc3339())
    });
    atomic_write_bytes(
        &dir.join("manifest.json"),
        manifest.to_json_pretty().as_bytes(),
    )?;
    guard.wal_records = 0;
    guard.wal_bytes = 0;
    guard.corrupted_wal_records_skipped = 0;
    guard.last_disk_signature = disk_signature(dir);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_store_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let d = std::env::temp_dir().join(format!(
            "verprax-store-{tag}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn duplicate_slugs_persist_separately_and_recover_from_corrupt_wal_tail() {
        let dir = temp_store_dir("wal");
        let store = LocalStore::open_local(Some(dir.clone())).unwrap();
        let ws1 = WorkspaceRecord {
            id: "ws-aaa".into(),
            slug: "api".into(),
            name: "api".into(),
            root_path: "/team-a/api".into(),
            git_root: None,
            git_branch: Some("main".into()),
            git_commit: Some("111".into()),
            languages: vec!["Rust".into()],
            frameworks: vec![],
            monorepo_packages: vec![],
            test_commands: vec!["cargo test".into()],
            allowed_replay_hosts: vec!["localhost".into()],
            retention_days: 30,
            last_indexed_at: now_rfc3339(),
            created_at: now_rfc3339(),
        };
        let ws2 = WorkspaceRecord {
            id: "ws-bbb".into(),
            root_path: "/team-b/api".into(),
            ..ws1.clone()
        };
        assert_ne!(
            store.upsert_workspace(ws1).unwrap(),
            store.upsert_workspace(ws2).unwrap()
        );
        drop(store);

        // Simulate a torn/corrupted WAL tail frame from a sudden crash
        let mut f = OpenOptions::new()
            .append(true)
            .open(dir.join("wal.log"))
            .unwrap();
        writeln!(f, "deadbeef|{{\"op\":\"insert_event\",\"data\":{{BROKEN").unwrap();
        drop(f);

        let reopened = LocalStore::open_local(Some(dir.clone())).unwrap();
        let diag = reopened.diagnostics();
        assert!(diag.integrity_ok);
        assert_eq!(diag.workspace_count, 2);
        assert_eq!(diag.corrupted_wal_records_skipped, 1);

        // Backup + CRC32-verified restore round-trip
        let bk = dir.join("backup.json");
        reopened.backup_to_path(&bk).unwrap();
        assert!(reopened.backup_to_path(&bk).is_err());

        let restored_dir = temp_store_dir("restored");
        let restored = LocalStore::open_local(Some(restored_dir.clone())).unwrap();
        let rdiag = restored.restore_from_path(&bk).unwrap();
        assert!(rdiag.integrity_ok);
        assert_eq!(rdiag.workspace_count, 2);

        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&restored_dir);
    }

    #[test]
    fn enforces_truthful_provenance() {
        let store = LocalStore::open_in_memory();
        let base = VerificationRecord {
            id: "ver-1".into(),
            workspace_id: "ws-1".into(),
            source: "harness_test".into(),
            command_or_scenario: "cargo test".into(),
            working_directory: None,
            test_framework: Some("cargo-test".into()),
            status: "passed".into(),
            exit_code: Some(0),
            duration_ms: 42,
            git_branch: Some("main".into()),
            git_commit: Some("abc".into()),
            summary: "ok".into(),
            redacted_output: String::new(),
            affected_files: vec![],
            artifact_refs: vec![],
            artifact_sha256: None,
            artifact_tests_total: None,
            artifact_tests_failed: None,
            failing_test_names: vec![],
            evidence_class: EvidenceClass::HarnessReported,
            recorded_at: now_rfc3339(),
        };
        store.record_verification_result(&base).unwrap();
        let corr = VerificationRecord {
            id: "ver-2".into(),
            artifact_refs: vec!["junit.xml".into()],
            artifact_sha256: Some("a".repeat(64)),
            ..base
        };
        store.record_verification_result(&corr).unwrap();
        let list = store.list_verification_results("ws-1", 10);
        assert_eq!(
            list.iter()
                .find(|v| v.id == "ver-1")
                .unwrap()
                .evidence_class,
            EvidenceClass::HarnessReported
        );
        assert_eq!(
            list.iter()
                .find(|v| v.id == "ver-2")
                .unwrap()
                .evidence_class,
            EvidenceClass::ArtifactCorrelated
        );
    }

    #[test]
    fn detects_tampered_verification_record_in_receipt_chain() {
        let dir = temp_store_dir("receipt");
        let store = LocalStore::open_local(Some(dir.clone())).unwrap();
        let ver = VerificationRecord {
            id: "ver-real-1".into(),
            workspace_id: "ws-1".into(),
            source: "cli_verify".into(),
            command_or_scenario: "cargo test".into(),
            working_directory: None,
            test_framework: Some("cargo-test".into()),
            status: "failed".into(),
            exit_code: Some(101),
            duration_ms: 55,
            git_branch: Some("main".into()),
            git_commit: Some("deadbeef".into()),
            summary: "1 failed".into(),
            redacted_output: String::new(),
            affected_files: vec![],
            artifact_refs: vec!["stdout+stderr:verprax-verify".into()],
            artifact_sha256: Some("b".repeat(64)),
            artifact_tests_total: Some(2),
            artifact_tests_failed: Some(1),
            failing_test_names: vec!["dup_check".into()],
            evidence_class: EvidenceClass::ArtifactCorrelated,
            recorded_at: now_rfc3339(),
        };
        store.record_verification_result(&ver).unwrap();
        let ok_rep = store.verify_receipt_chain();
        assert!(ok_rep.ok);
        assert_eq!(ok_rep.receipt_count, 1);

        // Compact to snapshot.json and tamper with verifications[0].status ("failed" -> "passed")
        let _ = store.prune_expired_telemetry("ws-1", 30).unwrap();
        drop(store);

        let snap_path = dir.join("snapshot.json");
        let raw = fs::read_to_string(&snap_path).unwrap();
        let tampered = raw.replacen("\"status\":\"failed\"", "\"status\":\"passed\"", 1);
        assert_ne!(raw, tampered);
        fs::write(&snap_path, tampered).unwrap();

        let reopened = LocalStore::open_local(Some(dir.clone())).unwrap();
        let bad_rep = reopened.verify_receipt_chain();
        assert!(!bad_rep.ok);
        assert_eq!(bad_rep.tampered_at_seq, Some(1));
        assert_eq!(
            bad_rep.tampered_verification_id.as_deref(),
            Some("ver-real-1")
        );
        assert!(!reopened.diagnostics().integrity_ok);

        let _ = fs::remove_dir_all(&dir);
    }
}

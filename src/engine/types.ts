export type EnvironmentKind =
  | 'local'
  | 'development'
  | 'testing'
  | 'staging'
  | 'production'
  | 'custom';

export type EvidenceClass =
  | 'observed'
  | 'declared'
  | 'simulated'
  | 'inferred'
  | 'unknown';

export type EventStatus = 'success' | 'error' | 'timeout' | 'cancelled';

export interface Project {
  id: string;
  slug: string;
  name: string;
  repositoryUrl: string;
  languages: string[];
  retentionDays: number;
  allowedReplayHosts: string[];
  createdAt: string;
}

export interface EnvironmentRecord {
  id: string;
  projectId: string;
  name: string;
  kind: EnvironmentKind;
  captureBodies: boolean;
  replayPermitted: boolean;
}

export interface CanonicalEvent {
  eventId: string;
  schemaVersion: string;
  projectId: string;
  environmentId: string;
  eventType: string;
  source: string;
  timestamp: string;
  traceId: string;
  spanId: string;
  parentSpanId: string | null;
  serviceName: string;
  operationName: string;
  durationMs: number;
  status: EventStatus;
  evidenceClass: EvidenceClass;
  attributes: Record<string, string | number | boolean>;
  redactedFields?: string[];
  versionTag?: string;
}

export interface DiscoveredWorkflow {
  id: string;
  projectId: string;
  environmentId: string;
  name: string;
  steps: string[];
  services: string[];
  evidenceClass: EvidenceClass;
  confirmedByHuman: boolean;
  rejected?: boolean;
  observationCount: number;
  errorRate: number;
  p95DurationMs: number;
  sampleTraceIds: string[];
  versionTag?: string;
}

export type GraphNodeKind =
  | 'service'
  | 'operation'
  | 'workflow'
  | 'contract'
  | 'dependency';

export type RelationshipKind =
  | 'CALLS'
  | 'DEPENDS_ON'
  | 'READS'
  | 'WRITES'
  | 'PART_OF'
  | 'VERIFIED_BY';

export interface BehaviourNode {
  id: string;
  label: string;
  kind: GraphNodeKind;
  evidenceClass: EvidenceClass;
  service?: string;
  traceRefs: string[];
  x: number;
  y: number;
}

export interface BehaviourEdge {
  id: string;
  source: string;
  target: string;
  relation: RelationshipKind;
  evidenceClass: EvidenceClass;
  observationCount: number;
  traceRefs: string[];
}

export interface BehaviourGraph {
  projectId: string;
  nodes: BehaviourNode[];
  edges: BehaviourEdge[];
}

export interface RealityContractRecord {
  id: string;
  projectId: string;
  contractKey: string;
  name: string;
  version: number;
  rawYaml: string;
  schemaValid: boolean;
  runtimeVerified: boolean;
  errors: string[];
  warnings: string[];
  mappedServices: string[];
  updatedAt: string;
}

export type ScenarioCategory =
  | 'normal_operation'
  | 'boundary_condition'
  | 'invalid_input'
  | 'missing_data'
  | 'duplicate_operation'
  | 'concurrent_execution'
  | 'network_interruption'
  | 'timeout'
  | 'dependency_failure'
  | 'database_failure'
  | 'partial_transaction_failure'
  | 'recovery'
  | 'authentication_failure'
  | 'permission_failure'
  | 'unexpected_state_transition'
  | 'performance_threshold'
  | 'historical_incident_reproduction';

export interface ScenarioRecord {
  id: string;
  projectId: string;
  title: string;
  category: ScenarioCategory;
  sourceWorkflow: string;
  targetEnvironmentId: string;
  riskLevel: 'low' | 'medium' | 'high';
  approved: boolean;
  evidenceClass: EvidenceClass;
  steps: string[];
  assertions: string[];
  prohibitedSideEffects: string[];
  lastRunStatus?: 'passed' | 'failed' | 'blocked';
  httpMethod?: string;
  targetUrl?: string;
  requestHeaders?: Record<string, string>;
  requestBody?: string;
  expectedStatus?: number;
  maxLatencyMs?: number;
  expectedBodySubstring?: string;
  prohibitedBodySubstring?: string;
}

export interface ExecutionRun {
  id: string;
  projectId: string;
  environmentId: string;
  environmentName: string;
  runKind: 'scenario' | 'http_replay' | 'browser_replay' | 'mcp_tool' | 'contract_check';
  title: string;
  status: 'passed' | 'failed' | 'blocked';
  timestamp: string;
  durationMs: number;
  summary: string;
  evidenceRefs: string[];
  missingInputs?: string[];
  approximateNotice?: string;
}

export type RegressionClassification =
  | 'confirmed_regression'
  | 'potential_regression'
  | 'expected_difference'
  | 'inconclusive';

export interface BehaviourFinding {
  id: string;
  classification: RegressionClassification;
  summary: string;
  workflowName: string;
  baselineValue: string;
  candidateValue: string;
  evidenceTraceIds: string[];
  confidenceNotes: string;
}

export interface ChangeAssessment {
  changeRef: string;
  affectedServices: string[];
  affectedWorkflows: string[];
  relatedContracts: string[];
  historicalFailures: string[];
  suggestedScenarios: string[];
  unverifiedAssumptions: string[];
  disclaimer: string;
}

export interface RedactionPolicy {
  blockedKeys: string[];
  redactEmails: boolean;
  redactBearerTokens: boolean;
}

export interface ApiTokenRecord {
  id: string;
  name: string;
  prefix: string;
  scopes: string[];
  projectId: string | null;
  createdAt: string;
  lastUsedAt: string | null;
  revokedAt: string | null;
}

export interface AuditEntry {
  id: string;
  projectId: string | null;
  actor: string;
  action: string;
  target: string;
  outcome: string;
  details: Record<string, unknown>;
  createdAt: string;
}

export interface AuthStatus {
  initialized: boolean;
  mode: 'env_passcode' | 'claimed_password' | 'unclaimed_first_run';
  adminEmail: string | null;
}

export interface WorkspaceSnapshot {
  project: Project;
  environments: EnvironmentRecord[];
  events: CanonicalEvent[];
  workflows: DiscoveredWorkflow[];
  graph: BehaviourGraph;
  contracts: RealityContractRecord[];
  scenarios: ScenarioRecord[];
  runs: ExecutionRun[];
  findings: BehaviourFinding[];
  redactionPolicy: RedactionPolicy;
}

export type NavSectionId =
  | 'overview'
  | 'projects'
  | 'behaviour-map'
  | 'workflows'
  | 'runtime-explorer'
  | 'scenarios'
  | 'reality-replay'
  | 'contracts'
  | 'comparisons'
  | 'regressions'
  | 'integrations'
  | 'agent-connections'
  | 'execution-history'
  | 'settings';

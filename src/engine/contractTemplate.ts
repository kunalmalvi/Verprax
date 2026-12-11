export const STARTER_CONTRACT_TEMPLATE = `schema_version: "1.0"

contract:
  id: "service-health-contract"
  name: "Service Health & Redaction Invariant"
  version: 1
  description: "Verifies core endpoint responsiveness and strict redaction of sensitive headers."

scope:
  services:
    - api-gateway
  environments:
    - test
    - staging

requirements:
  - id: "health-endpoint-ok"
    preconditions:
      - "Target environment is running and host is present in the project replay allowlist."
    actions:
      - operation: "GET /api/v1/health"
    expected:
      - "Returns HTTP 200 within configured latency threshold."
    prohibited:
      - "Authorization headers or tokens appear unredacted in telemetry."
    severity: "high"

verification:
  methods:
    - api
    - state_assertion`;

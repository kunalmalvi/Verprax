# Verprax Generic MCP Integration Guide

Any MCP-compatible client or custom agent supporting protocol versions `2025-06-18`, `2025-03-26`, or `2024-11-05` can connect to Verprax with zero manual project setup:

- **Primary Local Transport (STDIO):** `verprax serve --transport stdio` (Rust native binary) or `npm run --silent mcp:stdio` (Node.js runtime).
- **Optional Remote Transport (Streamable HTTP):** `POST /mcp`, `GET /mcp` (SSE), `DELETE /mcp` (session teardown), and `GET /.well-known/mcp.json`.
- **Automatic Onboarding:** Verprax delivers full autonomous workflow guidance in `initialize.result.instructions`, exposes 32 strict-schema tools (`additionalProperties: false` + standard MCP annotations), `verprax://workspace/*` resources, and 7 workflow prompts.

# Naming Rationale — Verprax

## Why Verprax

**Verprax** (`VER-praks`) fuses two classical roots directly aligned with runtime software truth:
- **Ver-** (*veritas*): verified truth, factual evidence, provenance.
- **-prax** (*praxis*): actual execution, real-world operation, observable practice.

Together, **Verprax** signifies *"verified runtime practice"* — establishing an independent, global developer infrastructure brand that stands apart from descriptive monitoring tools.

## Rebrandability Architecture

All Rust crates read brand metadata from `brand/brand.toml` via the `verprax-brand` crate (`include_str!("../../../brand/brand.toml")`). CLI help strings, MCP server instructions, default contract filenames (`verprax.reality.yaml`), configuration directory paths (`.verprax/`), and environment prefixes (`VERPRAX_`) derive from this single configuration source.

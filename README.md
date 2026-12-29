---
type: Reference
title: "knowledge — OKF Knowledge Bundle"
description: "Entry point for the Seduce0068/knowledge OKF bundle: repository scope, document index, local verification, and license."
tags:
  - knowledge
  - okf
  - documentation
generated:
  by: agent:dsh
  at: "2026-12-29T15:23:20+09:00"
verified: []
status: stable
stale_after: "2027-06-29T00:00:00+09:00"
---

# knowledge

`Seduce0068/knowledge` is a public OKF knowledge bundle for curated reference material and agent-consumable notes.

## Scope

- Public reference/knowledge content organized as OKF Markdown.
- Source material is curated into this repository structure; host-specific private data should not be committed.

## Start here

- [index.md](index.md) — top-level index and bundle structure
- [AGENTS.md](AGENTS.md) — repository conventions and local verification steps
- [concepts/](concepts/) — domain knowledge concepts
- [skills/](skills/) — agent skill definitions
- [rag/README.md](rag/README.md) — RAG corpus generation/evaluation playbook

## Local verification

```bash
rust-script scripts/verify_okf.rs .
rust-script scripts/check_links.rs --skip-missing-references .
```

If available in your environment, also run Markdown lint (`.markdownlint.json`) and secret scanning before pushing changes.

## License

`AGPL-3.0-or-later` (see [LICENSE](LICENSE)).

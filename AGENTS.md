---
type: Playbook
title: "AGENTS.md for knowledge"
description: "Seduce0068/knowledge のリポジトリ構成、OKF フロントマター規約、およびローカル検証手順。"
tags:
  - agents
  - knowledge
  - okf
generated:
  by: gemini
  at: "2026-12-18T04:50:00+09:00"
verified: []
status: stable
stale_after: "2027-06-18T00:00:00+09:00"
---

# AGENTS.md — knowledge

共通規約はグローバル `~/.agents/AGENTS.md` を継承する。本ファイルは `Seduce0068/knowledge` 固有の構成・OKF 規約・検証手順を記述する。

## 主要エントリポイント

- `index.md`: ナレッジバンドルのトップレベル索引
- `concepts/`: 技術リファレンス・ガイド（OKF コンセプト文書）
- `skills/`: エージェント向けスキル定義（OKF `type: Skill`）
- `scripts/verify_okf.rs`: 全 Markdown の OKF フロントマター適合検証
- `scripts/check_links.rs`: `sources[].resource` の `file://` パス検証
- `scripts/sync_sources.rs`: `~/references/` ミラーからの `last_modified` 同期
- `rag/`: RAG コーパス生成スクリプト

## OKF フロントマター規約

`index.md`・`log.md`・`rag/corpus/` を除くすべての `.md` ファイルには OKF フロントマターを必須とする。

- **必須フィールド**: `type`（例: `Concept`, `Skill`, `Playbook`, `Reference`）
- **推奨・検証対象フィールド**: `title`, `description`, `tags`（1 件以上）, `generated`（`by` と RFC 3339 タイムスタンプ `at`）, `verified`, `status`（`draft` | `stable` | `deprecated`）, `stale_after`（RFC 3339 タイムスタンプ）
- **参照パス**: `sources[].resource` にホスト固有の絶対パスを書かず、`file://<home>/references/...` または `file://~/references/...` 形式を使う。
- **秘密情報の禁止**: 公開・同期対象に認証情報や個人トークンを含めない。

## ローカル検証

変更後は以下を実行して OKF 適合性とリンク整合性を確認する。

```bash
rust-script scripts/verify_okf.rs .
rust-script scripts/check_links.rs --skip-missing-references .
```

Markdown リント（`.markdownlint.json` 準拠）やシークレットスキャン（`betterleaks`）が導入されている環境では併せて実行する。

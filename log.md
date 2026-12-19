# Knowledge Bundle Update Log

## 2026-12-19
* **CI / RAG**: `sync-sources` ジョブで `rag/build_corpus.py` を再実行するよう修正し、`last_modified` 同期後の `rag/manifest.json` 鮮度ドリフトを防止
* **Scripts / OKF**: `verify_okf.rs` に予約ファイル（`index.md` / `log.md`）の OKF v0.3 §11.3 検証を追加、`check_links.rs` にバンドル内 `/...` ソース参照の実在・脱出検証を追加、`index.md` に `AGENTS.md` への導線を追記

## 2026-12-17
* **CI / Security**: `.betterleaksignore` の古い SHA を履歴に一致させ、`ci.yml` へ Betterleaks 全履歴スキャン・`timeout-minutes`・キャッシュ順序修正・`pyyaml==6.0.2` ピン留め・Rust スクリプト単体テスト実行を追加
* **Scripts / OKF**: `sync_sources.rs` の `Option` シリアライズ時の `null` 出力抑止と `create_new` 原子書込み化、`verify_okf.rs` の `sources[].last_modified` / `verified[].at` 検証追加、3 スクリプトへの `.git` 除外と単体テスト追加、`index.md` の OKF v0.3 予約ファイル整合および `rag/README.md` 導線追加

## 2026-12-04
* **CI**: `markdownlint` の失敗を握り潰さない状態で通るよう、既存の `.markdownlint.json` に合わせて Markdown を整形（表の区切り、コードフェンス前後の空行、リスト記号、末尾改行）

## 2026-10-14
* **Initialization**: Created OKF v0.2 bundle structure at `~/knowledge/`
* **Creation**: Added root `index.md` with `okf_version: "0.2"` and concept catalog
* **Creation**: Added this `log.md` for change tracking
* **Creation**: Added concept `concepts/languages/rust-nomicon.md` referencing `~/references/languages/rust-advanced/nomicon/`
* **Creation**: Added concept `concepts/languages/rust-async-book.md` referencing `~/references/languages/rust-advanced/async-book/`
* **Creation**: Added concept `concepts/languages/rust-by-example.md` referencing `~/references/languages/rust-advanced/rust-by-example/`
* **Creation**: Added skill definition `skills/rust-advanced.md` aggregating all three Rust references

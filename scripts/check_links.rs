//! ```cargo
//! [dependencies]
//! serde = { version = "1.0", features = ["derive"] }
//! serde_yaml = "0.9"
//! walkdir = "2"
//! anyhow = "1.0"
//! ```

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

#[derive(Debug, Deserialize, Serialize)]
struct SourceEntry {
    id: String,
    resource: String,
    title: Option<String>,
    author: Option<String>,
    last_modified: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    usage_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    usage_window: Option<UsageWindow>,
}

#[derive(Debug, Deserialize, Serialize)]
struct UsageWindow {
    from: String,
    to: String,
}

#[derive(Debug, Deserialize, Serialize)]
struct Frontmatter {
    #[serde(rename = "type")]
    type_: String,
    #[serde(flatten)]
    extra: HashMap<String, serde_yaml::Value>,
    sources: Option<Vec<SourceEntry>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LinkCheckResult {
    Valid,
    Skipped,
    Broken,
}

fn main() -> Result<()> {
    // Roots come from CLI arguments or environment variables; no host-specific
    // absolute path is embedded in the script.
    let mut skip_missing_references = false;
    let mut positional: Vec<PathBuf> = Vec::new();
    for arg in std::env::args_os().skip(1) {
        if arg == "--skip-missing-references" {
            skip_missing_references = true;
        } else if arg.to_str().is_some_and(|s| s.starts_with('-')) {
            anyhow::bail!("unknown option: {}", arg.to_string_lossy());
        } else {
            positional.push(PathBuf::from(arg));
        }
    }
    if positional.len() > 2 {
        anyhow::bail!("expected at most 2 positional arguments: [knowledge_root] [references_root]");
    }
    let mut args = positional.into_iter();
    let knowledge_root = args
        .next()
        .or_else(|| {
            std::env::var_os("KNOWLEDGE_ROOT")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        })
        .context("set KNOWLEDGE_ROOT or pass the knowledge root as the first argument")?;
    let references_root = args
        .next()
        .or_else(|| {
            std::env::var_os("REFERENCES_ROOT")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        })
        .unwrap_or_else(|| {
            knowledge_root
                .parent()
                .map(|parent| parent.join("references"))
                .unwrap_or_else(|| knowledge_root.join("references"))
        });

    let mut scanned_files = 0;
    let mut total_links = 0;
    let mut valid_links = 0;
    let mut skipped_links = 0;
    let mut broken_links = 0;
    let mut errors = Vec::new();
    let mut skipped_notes = Vec::new();

    for entry in WalkDir::new(&knowledge_root)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| e.file_name().to_str() != Some(".git"))
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file() && e.path().extension().is_some_and(|ext| ext == "md"))
    {
        let path = entry.path();
        let rel_path = path.strip_prefix(&knowledge_root)?;

        // ルートの特別ファイルと RAG 用生成コーパス（frontmatter 除去済み）は除外する。
        if rel_path == Path::new("index.md")
            || rel_path == Path::new("log.md")
            || rel_path.starts_with("rag/corpus")
        {
            continue;
        }
        scanned_files += 1;

        let content =
            fs::read_to_string(path).with_context(|| format!("Reading {}", path.display()))?;

        let (frontmatter_str, _) = extract_frontmatter(&content)?;
        let fm: Frontmatter = serde_yaml::from_str(&frontmatter_str)
            .with_context(|| format!("Parsing frontmatter in {}", path.display()))?;

        if let Some(sources) = fm.sources {
            for source in sources {
                let check_res = if source.resource.starts_with("file://") {
                    total_links += 1;
                    Some(check_file_url(
                        &source.resource,
                        &references_root,
                        skip_missing_references,
                    ))
                } else if source.resource.starts_with('/') {
                    total_links += 1;
                    Some(check_in_bundle_path(&source.resource, &knowledge_root))
                } else {
                    None
                };

                if let Some(result) = check_res {
                    match result {
                        Ok(LinkCheckResult::Valid) => {
                            valid_links += 1;
                        }
                        Ok(LinkCheckResult::Skipped) => {
                            skipped_links += 1;
                            skipped_notes.push(format!(
                                "⏭️  {}: {} -> {} (external references mirror unavailable)",
                                rel_path.display(),
                                source.id,
                                source.resource
                            ));
                        }
                        Ok(LinkCheckResult::Broken) => {
                            broken_links += 1;
                            errors.push(format!(
                                "❌ {}: {} -> {}",
                                rel_path.display(),
                                source.id,
                                source.resource
                            ));
                        }
                        Err(e) => {
                            broken_links += 1;
                            errors.push(format!(
                                "⚠️  {}: {} -> {} ({})",
                                rel_path.display(),
                                source.id,
                                source.resource,
                                e
                            ));
                        }
                    }
                }
            }
        }
    }

    // Fail closed: a missing or empty root must not look like a clean run.
    if scanned_files == 0 {
        anyhow::bail!(
            "no Markdown files found under {}; check KNOWLEDGE_ROOT",
            knowledge_root.display()
        );
    }

    println!("\n=== Link Check Summary ===");
    println!("Total local/in-bundle links: {}", total_links);
    println!("✅ Valid: {}", valid_links);
    if skipped_links > 0 {
        println!("⏭️  Skipped: {}", skipped_links);
    }
    println!("❌ Broken: {}", broken_links);

    if !skipped_notes.is_empty() {
        println!("\nSkipped links:");
        for note in &skipped_notes {
            println!("  {}", note);
        }
    }

    if !errors.is_empty() {
        println!("\nBroken links:");
        for err in &errors {
            println!("  {}", err);
        }
        std::process::exit(1);
    }

    Ok(())
}

fn extract_frontmatter(content: &str) -> Result<(String, String)> {
    let content = content.strip_prefix('\u{feff}').unwrap_or(content);
    let lines: Vec<&str> = content.lines().collect();
    if lines.is_empty() || lines[0] != "---" {
        return Ok((String::new(), content.to_string()));
    }
    let end_idx = lines[1..]
        .iter()
        .position(|l| *l == "---")
        .context("No closing --- for frontmatter")?
        + 1;
    let frontmatter = lines[1..end_idx].join("\n");
    let body = lines[end_idx + 1..].join("\n");
    Ok((frontmatter, body))
}

fn check_file_url(
    resource: &str,
    references_root: &Path,
    skip_missing_references: bool,
) -> Result<LinkCheckResult> {
    let path_str = resource
        .strip_prefix("file://")
        .context("Not a file:// URL")?;

    let (rel_str, is_external_reference) = match path_str
        .strip_prefix("<home>/references/")
        .or_else(|| path_str.strip_prefix("~/references/"))
    {
        Some(rel) => {
            if rel.is_empty() {
                anyhow::bail!("empty relative path after references prefix");
            }
            (rel, true)
        }
        None => {
            if path_str.is_empty() {
                anyhow::bail!("empty path in reference link");
            }
            (path_str, false)
        }
    };

    let rel_path = Path::new(rel_str);
    if rel_path.is_absolute()
        || rel_path.components().any(|c| {
            matches!(
                c,
                std::path::Component::ParentDir
                    | std::path::Component::RootDir
                    | std::path::Component::Prefix(_)
            )
        })
    {
        anyhow::bail!("invalid path component in reference link: {}", rel_str);
    }
    let absolute_path = references_root.join(rel_path);

    if !absolute_path.exists() {
        return Ok(if is_external_reference && skip_missing_references {
            LinkCheckResult::Skipped
        } else {
            LinkCheckResult::Broken
        });
    }

    // Fail-closed symlink containment: every resolvable target must stay under references_root.
    let canon = absolute_path
        .canonicalize()
        .with_context(|| format!("canonicalizing reference link: {}", rel_str))?;
    let root_canon = references_root
        .canonicalize()
        .with_context(|| format!("canonicalizing references root: {}", references_root.display()))?;
    if !canon.starts_with(&root_canon) {
        anyhow::bail!("reference link escapes references root: {}", rel_str);
    }

    Ok(LinkCheckResult::Valid)
}

fn check_in_bundle_path(resource: &str, knowledge_root: &Path) -> Result<LinkCheckResult> {
    let rel_str = resource
        .strip_prefix('/')
        .context("Not an in-bundle /... path")?;
    if rel_str.is_empty() {
        anyhow::bail!("empty in-bundle path");
    }
    let rel_path = Path::new(rel_str);
    if rel_path.is_absolute()
        || rel_path.components().any(|c| {
            matches!(
                c,
                std::path::Component::ParentDir
                    | std::path::Component::RootDir
                    | std::path::Component::Prefix(_)
            )
        })
    {
        anyhow::bail!("invalid path component in in-bundle link: {}", resource);
    }
    let candidate = knowledge_root.join(rel_path);
    if !candidate.exists() {
        return Ok(LinkCheckResult::Broken);
    }
    let canon = candidate
        .canonicalize()
        .with_context(|| format!("canonicalizing in-bundle link: {}", resource))?;
    let root_canon = knowledge_root
        .canonicalize()
        .with_context(|| format!("canonicalizing knowledge root: {}", knowledge_root.display()))?;
    if !canon.starts_with(&root_canon) {
        anyhow::bail!("in-bundle link escapes knowledge root: {}", resource);
    }
    Ok(LinkCheckResult::Valid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_file_url_respects_skip_flag_and_blocks_traversal() {
        let missing_root = Path::new("/tmp/nonexistent-refs-root-test");
        assert_eq!(
            check_file_url("file://<home>/references/foo/bar.md", missing_root, true).unwrap(),
            LinkCheckResult::Skipped
        );
        assert_eq!(
            check_file_url("file://<home>/references/foo/bar.md", missing_root, false).unwrap(),
            LinkCheckResult::Broken
        );
        assert!(
            check_file_url("file://<home>/references/../../etc/passwd", missing_root, true).is_err()
        );
    }

    #[test]
    fn check_in_bundle_path_validates_existence_and_blocks_traversal() {
        let root = std::env::temp_dir().join(format!("knowledge-link-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("concepts")).unwrap();
        fs::write(root.join("concepts/sample.md"), "# sample\n").unwrap();

        assert_eq!(
            check_in_bundle_path("/concepts/sample.md", &root).unwrap(),
            LinkCheckResult::Valid
        );
        assert_eq!(
            check_in_bundle_path("/concepts/missing.md", &root).unwrap(),
            LinkCheckResult::Broken
        );
        assert!(check_in_bundle_path("/../etc/passwd", &root).is_err());
        assert!(check_in_bundle_path("/", &root).is_err());

        let _ = fs::remove_dir_all(&root);
    }
}

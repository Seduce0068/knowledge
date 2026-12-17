//! ```cargo
//! [dependencies]
//! serde = { version = "1.0", features = ["derive"] }
//! serde_yaml = "0.9"
//! walkdir = "2"
//! anyhow = "1.0"
//! chrono = { version = "0.4", features = ["serde"] }
//! ```

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

#[derive(Debug, Deserialize, Serialize)]
struct Frontmatter {
    #[serde(rename = "type")]
    type_: String,
    title: Option<String>,
    description: Option<String>,
    resource: Option<String>,
    tags: Option<Vec<String>>,
    status: Option<String>,
    generated: Option<Generated>,
    verified: Option<serde_yaml::Value>,
    stale_after: Option<String>,
    sources: Option<Vec<serde_yaml::Value>>,
    #[serde(flatten)]
    extra: HashMap<String, serde_yaml::Value>,
}

#[derive(Debug, Deserialize, Serialize)]
struct Generated {
    by: String,
    at: String,
}


/// file:// URL を解決し、references_root 配下に収まることを検証する（check_links と同一規則）。
fn resolve_file_url(path_str: &str, references_root: &Path) -> Result<PathBuf> {
    let rel_str = match path_str
        .strip_prefix("<home>/references/")
        .or_else(|| path_str.strip_prefix("~/references/"))
    {
        Some(rel) => {
            if rel.is_empty() {
                anyhow::bail!("empty relative path after references prefix");
            }
            rel
        }
        None => {
            if path_str.is_empty() {
                anyhow::bail!("empty path in file:// resource");
            }
            path_str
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

    let candidate = references_root.join(rel_path);
    if candidate.exists() {
        let canon = candidate
            .canonicalize()
            .with_context(|| format!("canonicalizing reference link: {}", rel_str))?;
        let root_canon = references_root
            .canonicalize()
            .with_context(|| format!("canonicalizing references root: {}", references_root.display()))?;
        if !canon.starts_with(&root_canon) {
            anyhow::bail!("reference link escapes references root: {}", rel_str);
        }
    }
    Ok(candidate)
}

fn main() -> Result<()> {
    // Root comes from the first CLI argument or KNOWLEDGE_ROOT; no host-specific
    // absolute path is embedded in the script.
    let knowledge_root = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("KNOWLEDGE_ROOT")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        })
        .context("set KNOWLEDGE_ROOT or pass the knowledge root as the first argument")?;

    let references_root = std::env::var_os("REFERENCES_ROOT")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            knowledge_root
                .parent()
                .map(|parent| parent.join("references"))
                .unwrap_or_else(|| knowledge_root.join("references"))
        });

    let mut total_files = 0;
    let mut errors = Vec::new();
    let mut warnings = Vec::new();

    for entry in WalkDir::new(&knowledge_root)
        .sort_by_file_name()
        .into_iter()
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

        total_files += 1;
        let content =
            fs::read_to_string(path).with_context(|| format!("Reading {}", path.display()))?;

        let (frontmatter_str, _) = extract_frontmatter(&content)?;

        if frontmatter_str.trim().is_empty() {
            errors.push(format!("{} : Missing frontmatter", rel_path.display()));
            continue;
        }

        let fm: Frontmatter = serde_yaml::from_str(&frontmatter_str)
            .with_context(|| format!("Parsing frontmatter in {}", path.display()))?;

        // Required: type
        if fm.type_.trim().is_empty() {
            errors.push(format!(
                "{} : Missing required 'type' field",
                rel_path.display()
            ));
        }

        // Recommended fields
        if fm.title.is_none() {
            warnings.push(format!(
                "{} : Missing recommended 'title'",
                rel_path.display()
            ));
        }
        if fm.description.is_none() {
            warnings.push(format!(
                "{} : Missing recommended 'description'",
                rel_path.display()
            ));
        }
        if fm.tags.as_ref().map_or(true, |t| t.is_empty()) {
            warnings.push(format!(
                "{} : Missing recommended 'tags'",
                rel_path.display()
            ));
        }
        if fm.generated.is_none() {
            warnings.push(format!(
                "{} : Missing 'generated' (provenance)",
                rel_path.display()
            ));
        } else if let Some(gen) = &fm.generated {
            if gen.by.trim().is_empty() || gen.at.trim().is_empty() {
                errors.push(format!(
                    "{} : 'generated.by' and 'generated.at' required",
                    rel_path.display()
                ));
            }
            // Validate RFC 3339 timestamp
            if !is_rfc3339(&gen.at) {
                errors.push(format!(
                    "{} : 'generated.at' not RFC 3339: {}",
                    rel_path.display(),
                    gen.at
                ));
            }
        }
        if fm.stale_after.is_none() {
            warnings.push(format!(
                "{} : Missing 'stale_after' (freshness)",
                rel_path.display()
            ));
        } else if let Some(sa) = &fm.stale_after {
            if !is_rfc3339(sa) {
                errors.push(format!(
                    "{} : 'stale_after' not RFC 3339: {}",
                    rel_path.display(),
                    sa
                ));
            }
        }
        if fm.verified.is_none() {
            warnings.push(format!(
                "{} : Missing 'verified' (trust tier unverified)",
                rel_path.display()
            ));
        }

        // Sources validation
        if let Some(sources) = &fm.sources {
            for (idx, source) in sources.iter().enumerate() {
                let source_map = source.as_mapping().context("Source must be a mapping")?;

                let has_id = source_map.iter().any(|(k, _)| k.as_str() == Some("id"));
                let has_resource = source_map
                    .iter()
                    .any(|(k, _)| k.as_str() == Some("resource"));

                if !has_resource {
                    errors.push(format!(
                        "{} : sources[{}].resource required",
                        rel_path.display(),
                        idx
                    ));
                }
                if !has_id && source_map.len() > 1 {
                    warnings.push(format!(
                        "{} : sources[{}].id recommended for attribution",
                        rel_path.display(),
                        idx
                    ));
                }

                // Validate file:// paths exist
                if let Some(resource_val) = source_map.iter().find_map(|(k, v)| {
                    if k.as_str() == Some("resource") {
                        v.as_str()
                    } else {
                        None
                    }
                }) {
                    if let Some(path_str) = resource_val.strip_prefix("file://") {
                        match resolve_file_url(path_str, &references_root) {
                            Ok(check_path) => {
                                if !check_path.exists() {
                                    warnings.push(format!(
                                        "{} : sources[{}].resource '{}' not found locally",
                                        rel_path.display(),
                                        idx,
                                        resource_val
                                    ));
                                }
                            }
                            Err(err) => {
                                errors.push(format!(
                                    "{} : sources[{}].resource '{}' invalid ({})",
                                    rel_path.display(),
                                    idx,
                                    resource_val,
                                    err
                                ));
                            }
                        }
                    }
                }
            }
        }

        // Status validation
        if let Some(status) = &fm.status {
            if !matches!(status.as_str(), "draft" | "stable" | "deprecated") {
                errors.push(format!(
                    "{} : Invalid status '{}' (must be draft|stable|deprecated)",
                    rel_path.display(),
                    status
                ));
            }
        }
    }

    // Fail closed: a missing or empty root must not report a clean pass.
    if total_files == 0 {
        anyhow::bail!(
            "no Markdown files found under {}; check KNOWLEDGE_ROOT",
            knowledge_root.display()
        );
    }

    println!("=== OKF Conformance Check ===");
    println!("Files checked: {}", total_files);
    println!("Errors: {}", errors.len());
    println!("Warnings: {}", warnings.len());

    if !warnings.is_empty() {
        println!("\nWarnings:");
        for w in &warnings {
            println!("  ⚠️  {}", w);
        }
    }

    if !errors.is_empty() {
        println!("\nErrors:");
        for e in &errors {
            println!("  ❌ {}", e);
        }
        std::process::exit(1);
    }

    println!("\n✅ All OKF conformance checks passed");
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

fn is_rfc3339(s: &str) -> bool {
    // Basic RFC 3339 validation - must have timezone offset
    chrono::DateTime::parse_from_rfc3339(s).is_ok()
}

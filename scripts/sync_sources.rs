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
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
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
    title: Option<String>,
    description: Option<String>,
    resource: Option<String>,
    tags: Option<Vec<String>>,
    status: Option<String>,
    generated: Option<Generated>,
    verified: Option<serde_yaml::Value>,
    stale_after: Option<String>,
    sources: Option<Vec<SourceEntry>>,
    // Allow extra fields
    #[serde(flatten)]
    extra: HashMap<String, serde_yaml::Value>,
}

#[derive(Debug, Deserialize, Serialize)]
struct Generated {
    by: String,
    at: String,
}

struct ResolvedSource {
    path: PathBuf,
    is_external_reference: bool,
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
        .or_else(|| std::env::var_os("KNOWLEDGE_ROOT").map(PathBuf::from))
        .context("set KNOWLEDGE_ROOT or pass the knowledge root as the first argument")?;
    let references_root = args
        .next()
        .or_else(|| std::env::var_os("REFERENCES_ROOT").map(PathBuf::from))
        .unwrap_or_else(|| {
            knowledge_root
                .parent()
                .map(|parent| parent.join("references"))
                .unwrap_or_else(|| knowledge_root.join("references"))
        });

    let mut scanned_files = 0;
    let mut updated_count = 0;
    let mut skipped_sources = 0;
    let mut error_count = 0;

    for entry in WalkDir::new(&knowledge_root)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().map_or(false, |ext| ext == "md"))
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

        match process_file(path, &references_root, skip_missing_references) {
            Ok(skipped) => {
                updated_count += 1;
                skipped_sources += skipped;
            }
            Err(e) => {
                // `{:#}` prints the full context chain, including the failing
                // source id, instead of only the outermost context.
                eprintln!("⚠️  {}: {:#}", rel_path.display(), e);
                error_count += 1;
            }
        }
    }

    // Fail closed: a missing or empty root must not look like a clean sync.
    if scanned_files == 0 {
        anyhow::bail!(
            "no Markdown files found under {}; check KNOWLEDGE_ROOT",
            knowledge_root.display()
        );
    }

    if skipped_sources > 0 {
        println!(
            "✅ Synced {} files ({} skipped sources), {} errors",
            updated_count, skipped_sources, error_count
        );
    } else {
        println!("✅ Synced {} files, {} errors", updated_count, error_count);
    }

    // Per-file failures must not be reported as a successful sync.
    if error_count > 0 {
        anyhow::bail!("{} file(s) failed to sync; see errors above", error_count);
    }

    Ok(())
}

fn process_file(
    file_path: &Path,
    references_root: &Path,
    skip_missing_references: bool,
) -> Result<usize> {
    let content = fs::read_to_string(file_path)
        .with_context(|| format!("Reading {}", file_path.display()))?;

    // Extract frontmatter
    let (frontmatter, body) = extract_frontmatter(&content)?;
    let mut fm: Frontmatter = serde_yaml::from_str(&frontmatter)
        .with_context(|| format!("Parsing frontmatter in {}", file_path.display()))?;

    let mut modified = false;
    let mut skipped_sources = 0;

    if let Some(sources) = &mut fm.sources {
        for source in sources.iter_mut() {
            // Git history lookups only apply to local `file://` mirrors.
            // Remote URLs and in-bundle references keep their recorded values.
            if !source.resource.starts_with("file://") {
                continue;
            }

            let source_context = || format!("source {} ({})", source.id, source.resource);
            let resolved =
                resolve_file_url(&source.resource, references_root).with_context(source_context)?;

            if !resolved.path.exists() {
                if resolved.is_external_reference && skip_missing_references {
                    println!(
                        "⏭️  {}: {} -> {} (external references mirror unavailable)",
                        file_path.display(),
                        source.id,
                        source.resource
                    );
                    skipped_sources += 1;
                    continue;
                }
                anyhow::bail!(
                    "source {} ({}): source path does not exist: {}",
                    source.id,
                    source.resource,
                    resolved.path.display()
                );
            }

            if let Some(new_modified) =
                fetch_git_last_modified(&resolved.path).with_context(source_context)?
            {
                if source.last_modified.as_deref() != Some(&new_modified) {
                    println!(
                        "  📝 {}: {} -> {}",
                        source.id,
                        source.last_modified.as_deref().unwrap_or("null"),
                        new_modified
                    );
                    source.last_modified = Some(new_modified);
                    modified = true;
                }
            }
            // Optionally update usage_count from git log --oneline count.
            // Only update usage_count for local file:// sources, preserve upstream estimates.
            if let Some(count) =
                fetch_git_usage_count(&resolved.path).with_context(source_context)?
            {
                if source.usage_count != Some(count) {
                    source.usage_count = Some(count);
                    modified = true;
                }
            }
        }
    }

    if modified {
        let new_frontmatter = serde_yaml::to_string(&fm)?;
        let mut new_content = format!("---\n{}---\n{}", new_frontmatter, body);
        // Keep the file's trailing newline so markdownlint (MD047) stays happy.
        if content.ends_with('\n') && !new_content.ends_with('\n') {
            new_content.push('\n');
        }
        write_atomic(file_path, &new_content)
            .with_context(|| format!("Writing {}", file_path.display()))?;
        println!("✅ Updated: {}", file_path.display());
    }

    Ok(skipped_sources)
}

/// Write `content` to `path` atomically.
///
/// The data is written to a temporary file in the same directory, flushed to
/// disk, and then renamed over the destination. A crash or error therefore
/// leaves either the old file or the complete new file, never a partial write.
fn write_atomic(path: &Path, content: &str) -> Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .with_context(|| format!("No file name for {}", path.display()))?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let temp_path = parent.join(format!(
        ".{}.tmp-{}-{}",
        file_name.to_string_lossy(),
        std::process::id(),
        nanos
    ));

    let result = (|| -> Result<()> {
        let mut file = fs::File::create(&temp_path)
            .with_context(|| format!("Creating {}", temp_path.display()))?;
        file.write_all(content.as_bytes())
            .with_context(|| format!("Writing {}", temp_path.display()))?;
        file.sync_all()
            .with_context(|| format!("Syncing {}", temp_path.display()))?;
        drop(file);
        // Same-directory rename is atomic on POSIX filesystems.
        fs::rename(&temp_path, path).with_context(|| format!("Replacing {}", path.display()))?;
        Ok(())
    })();

    if result.is_err() {
        // Best-effort cleanup; the original file is untouched.
        let _ = fs::remove_file(&temp_path);
    }
    result
}

fn extract_frontmatter(content: &str) -> Result<(String, String)> {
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

fn fetch_git_last_modified(path: &Path) -> Result<Option<String>> {
    // Get the git repo root
    let repo_root = find_git_root(path)?;
    let rel_path = path.strip_prefix(&repo_root).unwrap_or(path);

    let output = Command::new("git")
        .arg("-C")
        .arg(&repo_root)
        .arg("log")
        .arg("-1")
        .arg("--format=%cI")
        .arg("--")
        .arg(rel_path)
        .output()?;

    if output.status.success() {
        let timestamp = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if !timestamp.is_empty() {
            return Ok(Some(timestamp));
        }
    }
    Ok(None)
}

fn fetch_git_usage_count(path: &Path) -> Result<Option<u64>> {
    let repo_root = find_git_root(path)?;
    let rel_path = path.strip_prefix(&repo_root).unwrap_or(path);

    let output = Command::new("git")
        .arg("-C")
        .arg(&repo_root)
        .arg("log")
        .arg("--oneline")
        .arg("--")
        .arg(rel_path)
        .output()?;

    if output.status.success() {
        let count = String::from_utf8_lossy(&output.stdout).lines().count() as u64;
        if count > 0 {
            return Ok(Some(count));
        }
    }
    Ok(None)
}

fn resolve_file_url(resource: &str, references_root: &Path) -> Result<ResolvedSource> {
    let path_str = resource
        .strip_prefix("file://")
        .context("Not a file:// URL")?;

    if let Some(rel_str) = path_str
        .strip_prefix("<home>/references/")
        .or_else(|| path_str.strip_prefix("~/references/"))
    {
        if rel_str.is_empty() {
            anyhow::bail!("empty relative path after references prefix");
        }
        let rel_path = Path::new(rel_str);
        if rel_path.components().any(|c| {
            matches!(
                c,
                std::path::Component::ParentDir
                    | std::path::Component::RootDir
                    | std::path::Component::Prefix(_)
            )
        }) {
            anyhow::bail!("invalid path component in reference link: {}", rel_str);
        }
        return Ok(ResolvedSource {
            path: references_root.join(rel_path),
            is_external_reference: true,
        });
    }

    let rel_path = Path::new(path_str);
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
        anyhow::bail!("invalid path component in reference link: {}", path_str);
    }
    let absolute_path = references_root.join(rel_path);
    if absolute_path.exists()
        && let (Ok(canon), Ok(root_canon)) =
            (absolute_path.canonicalize(), references_root.canonicalize())
        && !canon.starts_with(&root_canon)
    {
        anyhow::bail!("reference link escapes references root: {}", path_str);
    }
    Ok(ResolvedSource {
        path: absolute_path,
        is_external_reference: false,
    })
}

fn find_git_root(path: &Path) -> Result<PathBuf> {
    let mut current = path.to_path_buf();
    if current.is_file() {
        current = current
            .parent()
            .context("No parent directory")?
            .to_path_buf();
    }
    loop {
        if current.join(".git").exists() {
            return Ok(current);
        }
        if !current.pop() {
            break;
        }
    }
    anyhow::bail!("No .git directory found for {}", path.display())
}

//! Positive literal-name projection of the existing project rules. This does
//! not evaluate the rules, their negative conditions, confidence or signals.
use super::{glob_compile, Result};
use regex::Regex;
use serde_json::Value;

pub const MANIFEST_AND_ENTRY: &str = "project.manifest-and-entry";
pub const MANIFEST_REVIEW: &str = "project.manifest-review";
pub const REPOSITORY_AND_ENTRY: &str = "project.repository-with-entry";
pub const WORKSPACE_SENTINEL: &str = "workspace.sentinel";

pub struct ProjectNamePolicy {
    manifests: Vec<String>,
    engineering: Vec<Regex>,
    entry_paths: Vec<String>,
    repository_entry_paths: Vec<String>,
    manifest_review: Vec<String>,
}

fn direct_list(rule: &Value, clause: usize, op: &str) -> Result<Vec<String>> {
    let positive = rule["when"]["all"]
        .get(clause)
        .ok_or("missing project name clause")?;
    // Select only the explicitly positive clauses of the three known
    // builtin rules. Never project NOT or content/service predicates.
    let value = positive
        .get(op)
        .or_else(|| {
            positive
                .get("any")?
                .as_array()?
                .iter()
                .find_map(|item| item.get(op))
        })
        .ok_or("missing project name predicate")?;
    let values: Vec<String> =
        serde_json::from_value(value.clone()).map_err(|_| "invalid project name list")?;
    if values.is_empty() || values.iter().any(|v| v.is_empty()) {
        return Err("empty project name predicate");
    }
    Ok(values)
}

impl ProjectNamePolicy {
    pub fn from_builtin() -> Result<Self> {
        let pack: Value = serde_json::from_str(include_str!("rules.json"))
            .map_err(|_| "invalid builtin rules")?;
        let rules = pack["rules"].as_array().ok_or("missing builtin rules")?;
        let rule = |id: &str| {
            rules
                .iter()
                .find(|r| r["id"] == id)
                .ok_or("missing builtin project rule")
        };
        let manifest = rule(MANIFEST_AND_ENTRY)?;
        let review = rule(MANIFEST_REVIEW)?;
        let repository = rule(REPOSITORY_AND_ENTRY)?;
        let engineering = direct_list(manifest, 0, "file_matches_glob")?
            .iter()
            .map(|p| glob_compile(p))
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            manifests: direct_list(manifest, 0, "file_exists_any")?,
            engineering,
            entry_paths: direct_list(manifest, 1, "file_exists_any")?,
            repository_entry_paths: direct_list(repository, 1, "file_exists_any")?,
            manifest_review: direct_list(review, 0, "file_exists_any")?,
        })
    }

    pub fn is_manifest_name(&self, name: &str) -> bool {
        self.manifests.iter().any(|m| m == name)
    }
    pub fn is_manifest_review_name(&self, name: &str) -> bool {
        self.manifest_review.iter().any(|m| m == name)
    }
    pub fn is_engineering_name(&self, name: &str) -> bool {
        // The original patterns are direct child file globs.
        !name.contains('/') && self.engineering.iter().any(|glob| glob.is_match(name))
    }
    pub fn entry_paths(&self) -> &[String] {
        &self.entry_paths
    }
    pub fn is_repository_entry_path(&self, relative: &str) -> bool {
        self.repository_entry_paths.iter().any(|p| p == relative)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn r5_project_names_are_from_the_builtin_positive_predicates() {
        let p = ProjectNamePolicy::from_builtin().unwrap();
        for name in [
            "package.json",
            "Cargo.toml",
            "pyproject.toml",
            "go.mod",
            "CMakeLists.txt",
        ] {
            assert!(p.is_manifest_name(name) && p.is_manifest_review_name(name));
        }
        for name in ["a.csproj", "SOLUTION.SLN", "main.slnx"] {
            assert!(p.is_engineering_name(name));
        }
        assert!(!p.is_engineering_name("nested/a.csproj"));
        assert!(!p.is_manifest_name("README.md"));
        assert!(!p.is_manifest_name("package.json.bak"));
        assert!(p.entry_paths().iter().any(|name| name == "src/main.rs"));
        assert!(p.entry_paths().iter().any(|name| name == "Program.cs"));
        assert!(p.is_repository_entry_path("src/main.rs"));
        assert!(!p.is_repository_entry_path("Program.cs"));
    }
}

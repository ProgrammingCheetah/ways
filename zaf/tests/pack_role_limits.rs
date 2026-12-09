//! The pack's tool limits per role are the ones in its agent files. Outside the ways repository,
//! where the pack is not beside the crate, nothing runs.

use std::path::Path;

use zaf::manifest::RoleSection;

#[test]
fn pack_role_limits_match_the_agent_files() {
    let agents = Path::new(env!("CARGO_MANIFEST_DIR")).join("../plugins/teams/agents");
    if !agents.is_dir() {
        return;
    }
    for role in ["planning", "challenger", "release", "designer"] {
        let text = std::fs::read_to_string(agents.join(format!("{role}.md")))
            .unwrap_or_else(|error| panic!("the {role} agent file reads: {error}"));
        let front = text
            .strip_prefix("---\n")
            .and_then(|rest| rest.split_once("\n---\n"))
            .map(|(front, _)| front)
            .unwrap_or_else(|| panic!("{role}.md has no frontmatter"));
        let named: Vec<&str> = front
            .lines()
            .find_map(|line| line.strip_prefix("disallowedTools:"))
            .map(|line| line.split(',').map(str::trim).collect())
            .unwrap_or_default();
        assert_eq!(
            RoleSection::pack_tool_limits(role),
            named.as_slice(),
            "the pack's limit for {role} differs from its agent file"
        );
    }
}

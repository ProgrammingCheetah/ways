use super::*;
use crate::domain::{Instance, RoleName};

/// A `[board]` that names its login.
fn board() -> BoardSection {
    toml::from_str("kind = \"github-issues\"\nlogin = \"zuri\"\n").expect("a board section")
}

#[test]
fn authored_takes_the_login_and_names_the_instance() {
    let board = board();
    // Nothing builds a brokered caller until the launcher (#1415), so the test does.
    let instance: Instance = "programmer instance 3 on #12".parse().expect("an instance");
    let brokered = authored(&board, &Caller::Brokered(instance));
    assert_eq!(
        brokered,
        Authored {
            login: Login::from("zuri"),
            instance: Some(InstanceName::from("programmer instance 3 on #12")),
        }
    );
    for caller in [Caller::Engineer, Caller::Role(RoleName::from("programmer"))] {
        assert_eq!(
            authored(&board, &caller),
            Authored {
                login: Login::from("zuri"),
                instance: None,
            },
            "{caller:?} names no instance"
        );
    }
}

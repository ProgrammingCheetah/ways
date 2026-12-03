use super::*;

const KEY: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

fn call_through(reason: String) -> ToolResult {
    Forwarder::new(Vec::new(), Err(reason)).call(
        ToolCall {
            tool: "board".to_owned(),
            args: vec!["ready".to_owned()],
            stdin: None,
            json: false,
            more: false,
        },
        &Cancel::new(),
    )
}

#[test]
fn mcp_forwards_only_with_a_key_and_a_broker() {
    let key = || Some(OsString::from(KEY));
    let broker = || Some(OsString::from("/state/broker.sock"));
    assert!(
        forwarding(None, None, None).is_none(),
        "the Engineer's own session"
    );
    assert!(forwarding(key(), None, None).is_none());
    assert!(forwarding(None, broker(), None).is_none());
    assert!(matches!(forwarding(key(), broker(), None), Some(Ok(_))));
    let instance = Some(OsString::from("programmer instance 3 on #1415"));
    assert!(matches!(forwarding(key(), broker(), instance), Some(Ok(_))));
}

#[test]
fn mcp_with_a_bad_key_refuses_and_never_runs_locally() {
    let broker = Some(OsString::from("/state/broker.sock"));
    for bad in ["", "not a key", &KEY.to_uppercase()] {
        let client = forwarding(Some(OsString::from(bad)), broker.clone(), None);
        let Some(Err(reason)) = client else {
            panic!("`{bad}` is forwarded or run locally");
        };
        assert!(reason.contains("ZAF_KEY"), "{reason}");
        let result = call_through(reason);
        assert_eq!(result.exit, 1, "{}", result.text);
        assert!(result.text.contains("not a launch key"), "{}", result.text);
    }
}

/// An instance that `zaf launch` did not start has no launch key: every call is refused, never
/// run here and never forwarded (D10, QA C4). Half a key is no key.
#[test]
fn mcp_with_instance_but_no_key_refuses() {
    let key = || Some(OsString::from(KEY));
    let broker = || Some(OsString::from("/state/broker.sock"));
    for instance in ["programmer instance 3 on #1415", "", "local"] {
        let instance = || Some(OsString::from(instance));
        for (key, broker) in [(None, None), (key(), None), (None, broker())] {
            let Some(Err(reason)) = forwarding(key, broker, instance()) else {
                panic!("an instance with no launch key is forwarded or run locally");
            };
            assert!(reason.contains("ZAF_INSTANCE"), "{reason}");
            assert!(reason.contains("zaf launch"), "{reason}");
            let result = call_through(reason);
            assert_eq!(result.exit, 1, "{}", result.text);
            assert!(
                result.text.contains("refuses every call"),
                "{}",
                result.text
            );
            assert!(
                result.text.contains("not started by `zaf launch`"),
                "{}",
                result.text
            );
        }
    }
}

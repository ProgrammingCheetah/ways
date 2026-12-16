use super::*;

fn names(output: &str) -> Vec<String> {
    failing_tests(output)
        .iter()
        .map(ToString::to_string)
        .collect()
}

const CARGO: &str = r#"
running 4 tests
test m::good ... ok
test m::bad ... FAILED
test m::quiet - should panic ... FAILED

failures:

---- m::bad stdout ----
thread 'm::bad' panicked at src/lib.rs:6:22:
no

failures:
    m::bad
    m::quiet

test result: FAILED. 1 passed; 2 failed; 0 ignored; 0 measured; 0 filtered out

running 1 test
test src/lib.rs - f (line 1) ... FAILED
"#;

/// What `cargo test -q` leaves: the summary and no line per test.
const CARGO_QUIET: &str = "running 2 tests\n.F\nfailures:\n\nfailures:\n    m::bad\n\n\
                           test result: FAILED. 1 passed; 1 failed\n";

#[test]
fn failing_tests_reads_cargo_test_output() {
    assert_eq!(
        names(CARGO),
        ["m::bad", "m::quiet", "src/lib.rs - f (line 1)"]
    );
    assert_eq!(names(CARGO_QUIET), ["m::bad"]);
    assert!(names("test m::good ... ok\ntest result: ok. 1 passed\n").is_empty());
    assert!(names("failures:\n    printed by a test\n\nnothing else\n").is_empty());
}

const NEXTEST: &str = "
    Starting 4 tests across 2 binaries
        PASS [   0.004s] probe m::good
  TRY 1 FAIL [   0.005s] (───) probe m::bad
  TRY 2 FAIL [   0.005s] (2/4) probe m::bad
        FAIL [   0.006s] ( 3/4) probe::it outer_bad
        FAIL [   0.007s] probe m::old_form
     Summary [   0.020s] 4 tests run: 1 passed, 3 failed, 0 skipped
        FAIL [   0.006s] probe::it outer_bad
error: test run failed
";

#[test]
fn failing_tests_reads_nextest_output() {
    assert_eq!(names(NEXTEST), ["m::bad", "outer_bad", "m::old_form"]);
    assert!(names("        PASS [   0.004s] probe m::good\nFAIL: the gate\n").is_empty());
}

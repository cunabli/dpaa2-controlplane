//! The real `dpaa2ctl` binary run through its case files under `tests/intent/cases/`
//! (nested-cli task 3.1).

#[test]
fn intent_cases() {
    trycmd::TestCases::new().case("tests/intent/cases/*.toml");
}

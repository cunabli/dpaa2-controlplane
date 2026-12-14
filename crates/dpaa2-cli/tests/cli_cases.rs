//! The real `dpaa2ctl` binary run through its case files under `tests/cmd/`
//! (nested-cli design D16; nested-cli task 1.4).

#[test]
fn cli_cases() {
    trycmd::TestCases::new().case("tests/cmd/*.toml");
}

//! Compile-fail witnesses of the handle typestate (mc-portal-backend design D3).

#[test]
fn handle_misuse_does_not_compile() {
    trybuild::TestCases::new().compile_fail("tests/compile_fail/*.rs");
}

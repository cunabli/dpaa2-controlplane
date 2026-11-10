//! Compile-fail witnesses of the handle typestate (mc-portal-backend design D3).
//!
//! `cross_family_verb` carries the "a command needs its family's open handle"
//! witness and `foreign_verb` the "only this crate mints commands" seal: the
//! value-level `cross_family` and `foreign_command` retired with the last
//! command sum (mc-portal-backend design D12).

#[test]
fn handle_misuse_does_not_compile() {
    trybuild::TestCases::new().compile_fail("tests/compile_fail/*.rs");
}

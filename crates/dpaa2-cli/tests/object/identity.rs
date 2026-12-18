//! An identity is `family.N` of the command's family; anything else is a usage error that names
//! the form and asks for no board (nested-cli task 5.1).

use dpaa2_cli::error::exit::Exit;

use crate::common::{NoBoard, run_on};

/// The usage error of `arguments`, after checking it exits 2 and prints nothing on stdout.
fn refused(arguments: &[&str]) -> String {
    let (code, stdout, stderr) = run_on(arguments, NoBoard);
    assert_eq!((code, stdout.as_str()), (Exit::Usage, ""), "{arguments:?}");
    stderr
}

fn shown(object: &str) -> String {
    refused(&["dpaa2ctl", "object", "dprc", "show", object])
}

#[test]
fn a_bare_number_names_the_form() {
    assert_eq!(
        shown("3"),
        "error: invalid value '3' for '<OBJECT>': an object is written family.N, such as dprc.1\n\
         \n\
         For more information, try '--help'.\n"
    );
}

#[test]
fn a_label_or_a_malformed_number_names_the_form() {
    for object in [
        "router",
        "dprc.x",
        "dprc.",
        "dprc.+2",
        "dprc.2.",
        "dprc.2.3.4",
    ] {
        let stderr = shown(object);
        assert!(
            stderr.contains("an object is written family.N, such as dprc.1"),
            "{object}: {stderr}"
        );
    }
}

#[test]
fn an_unknown_family_is_named() {
    let stderr = shown("router.1");
    assert!(
        stderr.contains("router is not an object family; an object is written family.N"),
        "{stderr}"
    );
}

#[test]
fn an_identity_of_another_family_is_refused() {
    let stderr = shown("dpni.3");
    assert!(
        stderr.contains("dpni.3 is a dpni; it must be a dprc, written dprc.N"),
        "{stderr}"
    );
    let stderr = refused(&[
        "dpaa2ctl",
        "object",
        "dprc",
        "list",
        "--container",
        "dpni.3",
    ]);
    assert!(
        stderr.contains("'--container <CONTAINER>': dpni.3 is a dpni"),
        "{stderr}"
    );
}

#[test]
fn a_container_has_no_interface() {
    let stderr = shown("dprc.1.2");
    assert!(
        stderr.contains("a dprc has no interfaces; it is written dprc.N"),
        "{stderr}"
    );
}

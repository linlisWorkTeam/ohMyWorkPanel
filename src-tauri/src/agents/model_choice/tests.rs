use super::*;

#[test]
fn reserved_defaults_and_control_characters_are_checked_before_arguments() {
    for bad in [
        " --option",
        "\nmodel",
        "mo\0del",
        "model\t",
        &"界".repeat(171),
    ] {
        assert!(normalize(Some(bad)).is_err());
    }
    for default in ["", "  ", "default"] {
        assert_eq!(normalize(Some(default)).unwrap(), None);
    }
    assert_eq!(normalize(Some(" x/y:1 ")).unwrap(), Some("x/y:1"));
    assert!(normalize(Some(&"x".repeat(512))).is_ok());
}

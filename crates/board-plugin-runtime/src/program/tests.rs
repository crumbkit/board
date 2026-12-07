//! The function a capability's name gives.

use super::*;

#[test]
fn a_reserved_name_gives_the_function_with_an_underscore_added_and_an_ordinary_one_its_own() {
    for (capability, function) in [
        ("import", "import_"),
        ("load", "load_"),
        ("for", "for_"),
        ("sweep", "sweep"),
        ("sweep-all", "sweep_all"),
        ("important", "important"),
        ("import-all", "import_all"),
        // No function can have this name, with or without the underscore.
        ("2fa", "2fa"),
    ] {
        assert_eq!(function_name(capability), function, "{capability}");
    }
}

/// `-` is a name's last character in a name Board admits, so `import-` and
/// `import` are two capabilities.
#[test]
fn no_other_capability_gives_the_function_of_a_reserved_name() {
    let names = ["import", "import-", "import--"].map(function_name);
    assert_eq!(names, ["import_", "import__", "import___"]);
}

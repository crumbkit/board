//! The version check.

use super::{OLDEST, version};

#[test]
fn a_version_reads_with_or_without_its_v_and_orders_by_number() {
    assert_eq!(version("8.30.1"), Some((8, 30, 1)));
    assert_eq!(version("v8.19.0\n"), Some((8, 19, 0)));
    assert!(version("8.18.4") < Some(OLDEST));
    assert!(version("8.26.1") < Some(OLDEST));
    assert!(version("8.27.0") >= Some(OLDEST));
    assert_eq!(version("dev"), None);
}

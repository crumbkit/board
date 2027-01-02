//! Each random credential this module draws passes the filters gitleaks
//! 8.30.1 applies before it reports a match: the rule's entropy
//! threshold, the global allowlist, the AWS `EXAMPLE` allowlist, the
//! generic rule's stopwords and letters-only allowlist, and the rule that
//! gitleaks decodes only base64 holding a digit or one of `+ / - _`.
//! board-ops shows that the real gitleaks reports every draw; these tests
//! show that the local checks hold on many more draws than that test can
//! afford to scan.

use super::*;

/// Draws per generator in the pull-request suite (10k–40k per test, beside
/// the deterministic scripted rejection tests below).
const DRAWS: usize = 10_000;

fn adjacent_letters(text: &str) -> bool {
    (text.as_bytes())
        .windows(2)
        .any(|pair| pair.iter().all(u8::is_ascii_alphabetic))
}

fn decodes(encoded: &str) -> bool {
    encoded.contains(|c: char| c.is_ascii_digit() || "+/-_".contains(c))
}

#[test]
fn entropy_is_shannon_entropy_per_character_and_known_low_key_ids_are_at_or_below_three() {
    assert!(entropy("").abs() < f64::EPSILON);
    assert!(entropy("aaaa").abs() < f64::EPSILON);
    assert!((entropy("ab") - 1.0).abs() < 1e-9);
    assert!((entropy("abcdefghijkl") - 12_f64.log2()).abs() < 1e-9);
    assert!(entropy("AKIAKEAMIDJ6BQDDAAAI") <= 3.0);
    assert!(entropy("ACCACODRCFFCLIDAOECO") <= 3.0);
}

#[test]
fn every_aws_shaped_draw_is_above_three_and_neither_allowlisted_nor_an_example() {
    for prefix in ["AKIA", "ABIA", "ACCA", "A3TX"] {
        for _ in 0..DRAWS {
            let key = if prefix == "AKIA" {
                aws()
            } else {
                aws_shaped(prefix, UPPER)
            };
            assert!(key.starts_with(prefix), "{key}");
            assert_eq!(key.len(), 20, "{key}");
            assert!(entropy(&key) > 3.0, "{key}");
            assert!(!allowlisted(&key), "{key}");
            assert!(!key.ends_with("EXAMPLE"), "{key}");
        }
    }
}

/// The tails are scripted: the first key id is one gitleaks's AWS rule
/// skips and the second is one it reports, so a generator that returns its
/// first draw unchecked fails every time.
#[test]
fn an_aws_key_id_gitleaks_skips_is_drawn_again() {
    let kept = "BDEFGHIJKLMNOPQR";
    for prefix in ["AKIA", "ABIA", "ACCA", "A3TX"] {
        for skipped in [
            "AAAABBBBCCCCAAAA",
            "BDFALSEGHIJKLMNO",
            "BDGHIJKLMNOPNULL",
            "BDGHIJKLNEXAMPLE",
        ] {
            let tails = std::cell::RefCell::new([skipped, kept].into_iter());
            let key = aws_key(prefix, || {
                tails.borrow_mut().next().expect("a third draw").to_owned()
            });
            assert_eq!(key, format!("{prefix}{kept}"), "{skipped}");
        }
    }
    // A key id that gitleaks 8.30.1 skips for its entropy alone.
    let tails = std::cell::RefCell::new(["CODRCFFCLIDAOECO", kept].into_iter());
    let key = aws_key("ACCA", || {
        tails.borrow_mut().next().expect("a third draw").to_owned()
    });
    assert_eq!(key, format!("ACCA{kept}"));
}

#[test]
fn every_base64_aws_and_base64_xghp_draw_holds_a_character_gitleaks_decodes() {
    for _ in 0..DRAWS {
        let encoded = decodable(aws);
        assert!(decodes(&encoded), "{encoded}");
        let encoded = decodable(xghp);
        assert!(decodes(&encoded), "{encoded}");
    }
}

#[test]
fn every_generic_key_is_above_three_and_a_half_with_no_two_letters_adjacent() {
    for letters in [LOWER, LETTERS] {
        for _ in 0..DRAWS {
            let key = generic_key(26, letters);
            assert_eq!(key.len(), 26, "{key}");
            assert!(entropy(&key) > 3.5, "{key}");
            assert!(!adjacent_letters(&key), "{key}");
            assert!(key.chars().any(|c| c.is_ascii_digit()), "{key}");
        }
    }
    assert_eq!(generic_key(36, LETTERS).len(), 36);
    // A value with two adjacent letters, as every old draw had, fails.
    assert!(adjacent_letters("a1b2cd3e4f5g6h7i8j9k0l1m2n"));
}

#[test]
fn every_short_key_and_github_draw_meets_its_threshold_and_is_not_allowlisted() {
    for _ in 0..DRAWS {
        let key = short_key();
        let secret = key.strip_prefix("secret=").expect(&key);
        assert!(key.len() < 20, "{key}");
        assert!(entropy(secret) > 3.5, "{key}");
        assert!(!adjacent_letters(secret), "{key}");
        assert!(!allowlisted(secret), "{key}");
        let token = github();
        assert!(entropy(&token) > 3.0, "{token}");
        assert!(!allowlisted(&token), "{token}");
    }
    assert!(allowlisted(&format!(
        "ghp_{}False{}",
        "a1".repeat(8),
        "b2".repeat(7)
    )));
    assert!(allowlisted(&format!("{}null", "a1".repeat(10))));
    assert!(allowlisted(&format!("TRUE{}", "a1".repeat(10))));
    assert!(!allowlisted(&format!("{}truex", "a1".repeat(10))));
}

#[test]
fn every_stripe_and_hex_tail_draw_meets_its_rules_threshold_and_is_not_allowlisted() {
    for _ in 0..DRAWS / 10 {
        let key = stripe();
        assert!(entropy(&key) > 2.0 && !allowlisted(&key), "{key}");
        for (threshold, key) in hex_tails() {
            assert!(entropy(&key) > threshold && !allowlisted(&key), "{key}");
        }
    }
}

/// The random parts are scripted: the first URL is one the global
/// allowlist drops and the second is one it keeps, so a generator that
/// returns its first draw unchecked fails every time.
#[test]
fn a_slack_webhook_the_global_allowlist_drops_is_drawn_again() {
    let kept = ["A1B2C3D4E5", "F6G7H8I9J0", "a1B2c3D4e5F6g7H8i9J0k1L2"];
    for dropped in [
        ["A1FALSE2B3", kept[1], kept[2]],
        [kept[0], "A1FALSE2B3", kept[2]],
        [kept[0], kept[1], "a1B2c3FaLsE4d5E6f7G8h9I0"],
        [kept[0], kept[1], "a1B2c3D4e5F6g7H8i9J0nUlL"],
    ] {
        let parts = std::cell::RefCell::new(dropped.into_iter().chain(kept));
        let url = slack_webhook(|_, length| {
            let part = parts.borrow_mut().next().expect("a third URL was drawn");
            assert_eq!(part.len(), length, "{part}");
            part.to_owned()
        });
        let [team, app, tail] = kept;
        assert_eq!(
            url,
            format!("https://hooks.slack.com/services/T{team}/B{app}/{tail}"),
            "{dropped:?}"
        );
    }
}

/// Each generator here refuses every draw it can make. The panic's message
/// is compared whole, so it holds no drawn value, in any form or part, and
/// it names the line that called the generator.
#[test]
fn a_generator_that_never_passes_its_check_stops_and_names_its_place_but_no_draw() {
    const REFUSED: &str = "refused-false-value";
    let draws = std::cell::Cell::new(0);
    let counted = || {
        draws.set(draws.get() + 1);
        REFUSED.to_owned()
    };
    let first = line!() + 2;
    let generators: [&dyn Fn() -> String; 4] = [
        &|| above(0.0, counted),
        &|| generic_key(8, LOWER),
        &|| aws_shaped("AKIA", "A"),
        &|| decodable(|| "aaa".to_owned()),
    ];
    for (line, generator) in (first..).zip(generators) {
        let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(generator))
            .expect_err("the generator returned a value it should refuse");
        let message = panic.downcast_ref::<String>().expect("a message");
        assert_eq!(
            *message,
            format!(
                "the credential generator called at {}:{line} stopped: its check refused all {MAX_DRAWS} draws",
                file!()
            )
        );
        assert!(!message.contains(REFUSED), "the message holds a draw");
    }
    assert_eq!(draws.get(), MAX_DRAWS);
}

//! A statement's two limits: the processor time its thread spends, and the
//! wall-clock time a caller waits. Each test injects limits of milliseconds,
//! so none waits a whole second.

use rusqlite::functions::FunctionFlags;

use super::*;

/// A statement that sleeps 2,000 times for 100 microseconds, so it runs for
/// at least 200 ms of wall-clock time while its thread spends almost no
/// processor time, and checks its clocks many times on the way.
const NAPPING: &str = "WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n < 2000) \
                       SELECT count(nap(100)) FROM c";

/// A statement that keeps its thread busy for well over a millisecond.
const BUSY: &str = "WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n < 2000000) \
                    SELECT count(*) FROM c";

/// The view of `cache` with `nap(us)`, which sleeps that many microseconds
/// off the processor and returns 1.
fn napping(cache: &Path) -> View {
    let index = filled(cache);
    index
        .connection()
        .create_scalar_function("nap", 1, FunctionFlags::SQLITE_UTF8, |context| {
            let micros: i64 = context.get(0)?;
            std::thread::sleep(Duration::from_micros(micros.unsigned_abs()));
            Ok(1)
        })
        .unwrap();
    index
}

#[test]
fn a_statement_held_off_the_processor_past_its_cpu_limit_is_admitted() {
    let cache = tempfile::tempdir().unwrap();
    let index = napping(cache.path());
    let time = Time {
        cpu: Duration::from_millis(50),
        wall: Duration::from_secs(60),
    };
    let started = Instant::now();
    let admitted = index.query(NAPPING, 10, None, time).unwrap();
    assert_eq!(admitted.rows, [vec![serde_json::json!(2000)]]);
    // It was held off the processor past the CPU limit, so only the
    // processor time it spent can explain it being admitted.
    assert!(started.elapsed() > time.cpu, "{:?}", started.elapsed());
}

#[test]
fn a_statement_past_its_cpu_limit_is_refused_naming_that_limit() {
    let cache = tempfile::tempdir().unwrap();
    let index = filled(cache.path());
    let time = Time {
        cpu: Duration::from_millis(1),
        wall: Duration::from_secs(60),
    };
    let refused = index.query(BUSY, 10, None, time).unwrap_err();
    assert_eq!(refused.code(), Code::QueryTimeout);
    assert_eq!(
        refused.to_string(),
        "the query used more than 1ms of CPU time, its CPU limit"
    );
}

#[test]
fn a_statement_past_its_wall_clock_backstop_is_refused_naming_that_limit() {
    let cache = tempfile::tempdir().unwrap();
    let index = napping(cache.path());
    let time = Time {
        cpu: Duration::from_secs(60),
        wall: Duration::from_millis(20),
    };
    let refused = index.query(NAPPING, 10, None, time).unwrap_err();
    assert_eq!(refused.code(), Code::QueryTimeout);
    assert_eq!(
        refused.to_string(),
        "the query ran longer than 20ms of wall-clock time, its wall-clock limit"
    );
}

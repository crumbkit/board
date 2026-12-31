//! A statement's two limits: the processor time its thread spends, and the
//! wall-clock time a caller waits. Each test injects limits of milliseconds,
//! so none waits a whole second.

use rusqlite::functions::FunctionFlags;

use super::*;

/// A statement over 2,000 rows that sleeps 20 times for 10 ms, so it runs for
/// at least 200 ms of wall-clock time and checks its clocks many times, while
/// its thread spends almost no processor time, even on waking up.
const NAPPING: &str = "WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n < 2000) \
                       SELECT count(nap(CASE WHEN n % 100 = 0 THEN 10000 ELSE 0 END)) FROM c";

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

#[test]
fn a_statement_within_a_shared_deadline_is_charged_for_the_time_before_it_and_refused_naming_the_whole_limit()
 {
    let cache = tempfile::tempdir().unwrap();
    let index = filled(cache.path());
    // Many times the steps between checks of the clock, and a few
    // milliseconds of work.
    let short = "WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n < 20000) \
                 SELECT count(*) FROM c";
    let time = Time {
        cpu: Duration::from_secs(60),
        wall: Duration::from_millis(150),
    };
    let alone = index.query(short, 10, None, time);
    assert!(alone.is_ok(), "{alone:?}");
    let deadline = Deadline::start(time);
    // What an earlier statement of the same answer would have taken.
    std::thread::sleep(Duration::from_millis(200));
    let refused = index.query_within(short, 10, None, &deadline).unwrap_err();
    assert_eq!(refused.code(), Code::QueryTimeout);
    assert_eq!(
        refused.to_string(),
        "the query ran longer than 150ms of wall-clock time, its wall-clock limit"
    );
}

#[test]
fn processor_time_falls_back_to_wall_clock_time_when_either_reading_fails() {
    use crate::query::spent;
    let wall = Duration::from_millis(7);
    let (start, now) = (Duration::from_millis(2), Duration::from_millis(5));
    assert_eq!(
        spent(Some(start), Some(now), wall),
        Duration::from_millis(3)
    );
    assert_eq!(spent(None, Some(now), wall), wall);
    assert_eq!(spent(Some(start), None, wall), wall);
}

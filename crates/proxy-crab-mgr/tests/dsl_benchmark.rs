//! Manual release-mode benchmark. Only accepts an explicitly marked disposable snapshot.
use proxy_crab_mgr::{MitmManager, ProxyCrabManager, dto::*};
use proxy_crab_mitm::{ProxyCrab, log_buffer::LogBuffer};
use std::{path::PathBuf, sync::Arc, time::Instant};

#[tokio::test]
#[ignore = "requires PROXYCRAB_DSL_BENCH_WORKSPACE pointing to a disposable snapshot"]
async fn active_session_dsl_benchmark() {
    let root = PathBuf::from(std::env::var("PROXYCRAB_DSL_BENCH_WORKSPACE").unwrap());
    assert!(root.join(".proxycrab-dsl-benchmark").is_file());
    let runtime = ProxyCrab::open(&root, Arc::new(LogBuffer::default())).unwrap();
    let sid = runtime.active_session_id().unwrap();
    let db = rusqlite::Connection::open(root.join(format!("sessions/{sid}/captures.db"))).unwrap();
    let (count, latest): (u64, u64) = db
        .query_row("SELECT count(*), max(created_at) FROM captures", [], |r| {
            Ok((r.get::<_, i64>(0)? as u64, r.get::<_, i64>(1)? as u64))
        })
        .unwrap();
    let manager = MitmManager::new(runtime);
    let queries = [
        ("rare-code", "@code(ext'504')".to_owned(), 10_000),
        (
            "code-and-method",
            "@code(ext'400') & @method(ext'POST')".to_owned(),
            10_000,
        ),
        (
            "recent-get",
            format!(
                "@created_at >= {} & @method(ext'GET')",
                latest.saturating_sub(3_600_000)
            ),
            10_000,
        ),
        (
            "and-residual-regex",
            "@code(ext'400') & @uri(reg'/api/')".to_owned(),
            10_000,
        ),
        (
            "mixed-or",
            "(@code(ext'504') & @uri(reg'/')) | (@code(ext'502') & @method(ext'POST'))".to_owned(),
            10_000,
        ),
        ("common-code", "@code(ext'200')".to_owned(), 10_000),
        ("first-page", "@method(ext'POST')".to_owned(), 50),
        (
            "regex-only-control",
            "@uri(reg'passport')".to_owned(),
            10_000,
        ),
    ];
    let mut results = Vec::new();
    for (name, input, limit) in queries {
        let request = LogIdsRequest {
            session_id: Some(sid),
            filter: Some(LogFilter {
                option: Some(LogFilterOption::Dsl),
                input: input.clone(),
            }),
            ids: None,
            min_id: None,
            max_id: None,
            limit: Some(limit),
        };
        let expected = manager.log_ids(request.clone()).await.unwrap();
        let mut samples = Vec::new();
        for _ in 0..7 {
            let start = Instant::now();
            let result = manager.log_ids(request.clone()).await.unwrap();
            samples.push(start.elapsed().as_secs_f64() * 1000.0);
            assert_eq!(result.matched_ids, expected.matched_ids);
            assert_eq!(result.in_progress_ids, expected.in_progress_ids);
        }
        samples.sort_by(f64::total_cmp);
        results.push(serde_json::json!({
            "name": name, "dsl": input, "limit": limit,
            "median_ms": samples[3], "samples_ms": samples,
            "matched_ids": expected.matched_ids, "in_progress_ids": expected.in_progress_ids,
        }));
        println!(
            "{name}: {:.3} ms, {} matches",
            samples[3],
            expected.matched_ids.len()
        );
    }
    let output = std::env::var("PROXYCRAB_DSL_BENCH_OUTPUT").unwrap();
    std::fs::write(
        output,
        serde_json::to_vec_pretty(&serde_json::json!({
            "session_id": sid, "capture_count": count, "results": results,
        }))
        .unwrap(),
    )
    .unwrap();
}

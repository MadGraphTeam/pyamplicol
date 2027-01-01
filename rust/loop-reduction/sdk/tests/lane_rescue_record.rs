// SPDX-License-Identifier: 0BSD
//! The rescued lanes in the diagnostics record (`"lane_rescue"`), on the
//! repository's self-test one-loop artifacts. A target below what binary64
//! can certify makes NinjaRS refuse lanes at ordinary points, which the lane
//! rescue then serves in double-double.

use rusticol_loop_sdk::{Evaluation, PointStatus, Runtime, StabilityChecks};
use serde_json::{Value, json};
use std::path::Path;

/// A relative target between the rounding of binary64 and of double-double.
const STRICT: f64 = 1e-20;

struct Case {
    runtime: Runtime,
    momenta: Vec<f64>,
    scales: Vec<f64>,
}

impl Case {
    fn open(kind: &str) -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../src/pyamplicol/assets/selftest_virtual")
            .join(kind);
        let expected: Value =
            serde_json::from_str(&std::fs::read_to_string(root.join("expected.json")).unwrap())
                .unwrap();
        fn numbers(value: &Value) -> Vec<f64> {
            match value {
                Value::Array(items) => items.iter().flat_map(numbers).collect(),
                text => vec![text.as_str().unwrap().parse().unwrap()],
            }
        }
        let mut runtime = Runtime::open(root.join("artifact"), None, None, "auto").unwrap();
        runtime.set_reduction("ninjars").unwrap();
        runtime.set_on_failure(rusticol_loop_sdk::OnFailure::Return);
        Self {
            runtime,
            momenta: numbers(&expected["points"]),
            scales: numbers(&expected["mu_r2"]),
        }
    }

    /// The points under the IDs 7, 3, 11, resolved or summed.
    fn evaluate(&mut self, resolved: bool) -> (Evaluation, Value) {
        let found = self
            .runtime
            .evaluate(&self.momenta, &[7, 3, 11], &self.scales, resolved, None)
            .unwrap();
        let diagnostics: Value = serde_json::from_str(&found.diagnostics_json).unwrap();
        let record = diagnostics["lane_rescue"].clone();
        (found, record)
    }
}

/// The lanes of the point `id`, which the double-double step alone served.
fn lanes(record: &Value, id: &str) -> u64 {
    let entries = record[id].as_array().unwrap_or_else(|| panic!("{record}"));
    let lanes = entries[0]["lanes"].as_u64().unwrap();
    assert_eq!(
        entries,
        &[json!({
            "arithmetic": "double-double", "precision_bits": 106, "lanes": lanes, "moments": 0,
        })],
    );
    lanes
}

/// Per successful point ID with a rescued lane its lanes per precision; the
/// other points absent; the checks' rotated evaluation counted, their
/// cross-backend run and the rescued points' second run not.
#[test]
fn the_diagnostics_count_the_rescued_lanes_per_point_and_precision() {
    for kind in ["ew", "li"] {
        let mut case = Case::open(kind);
        let (found, record) = case.evaluate(false);
        assert_eq!(
            found.statuses,
            [PointStatus::AccuracyNotEstablished; 3],
            "{kind}"
        );
        assert_eq!(record, json!({}), "{kind}: no lane refused");
        case.runtime.set_reduction_target(STRICT).unwrap();
        let (found, record) = case.evaluate(false);
        assert_eq!(
            found.statuses,
            [PointStatus::AccuracyNotEstablished; 3],
            "{kind}"
        );
        assert_eq!(record.as_object().unwrap().len(), 3, "{kind}: {record}");
        let plain = ["7", "3", "11"].map(|id| lanes(&record, id));
        assert!(plain.iter().all(|&n| n > 0), "{kind}: {plain:?}");
        // A point of its own has the counts it has in the batch.
        let single = case
            .runtime
            .evaluate(
                &case.momenta[case.momenta.len() / 3..2 * case.momenta.len() / 3],
                &[5],
                &case.scales[1..2],
                false,
                None,
            )
            .unwrap();
        let single: Value = serde_json::from_str(&single.diagnostics_json).unwrap();
        assert_eq!(lanes(&single["lane_rescue"], "5"), plain[1], "{kind}");
        // One route with observable columns.
        let (_, record) = case.evaluate(true);
        assert!(["7", "3", "11"].iter().all(|id| lanes(&record, id) > 0));
        // Without the rescue the points fail and none is recorded.
        case.runtime.set_lane_rescue(false);
        let (found, record) = case.evaluate(false);
        assert_eq!(found.statuses, [PointStatus::Failed; 3], "{kind}");
        assert_eq!(record, json!({}), "{kind}");
        case.runtime.set_lane_rescue(true);
        // Two evaluations of each point count (the reference and the rotated
        // one); the cross-backend run and the second run with the
        // reduction-direction check, which this set lacks, do not.
        for cross in [false, true] {
            let checks = StabilityChecks::with_default_rotations(1, false, false, cross).unwrap();
            case.runtime.set_stability_checks(checks);
            let (found, record) = case.evaluate(false);
            assert_eq!(
                found.statuses,
                [PointStatus::AccuracyNotEstablished; 3],
                "{kind}"
            );
            for (id, plain) in ["7", "3", "11"].iter().zip(plain) {
                let entries = record[*id].as_array().unwrap();
                let checked: u64 = entries.iter().map(|e| e["lanes"].as_u64().unwrap()).sum();
                assert_eq!(checked, 2 * plain, "{kind} {id} {cross}: {record}");
            }
        }
    }
}

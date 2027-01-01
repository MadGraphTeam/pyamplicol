// SPDX-License-Identifier: 0BSD
//! The rescued lanes in the diagnostics record (`"lane_rescue"`), on the
//! repository's self-test one-loop artifacts. A target below what binary64
//! can certify makes NinjaRS refuse lanes at ordinary points, which the lane
//! rescue then serves in double-double.

use rusticol_loop_sdk::{Evaluation, PointStatus, Runtime, Selection, StabilityChecks};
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

    /// The record of the same points, each summed over its own helicity row.
    fn select(&mut self, by_point: [u32; 3]) -> Value {
        let selection = Selection {
            helicity_by_point: Some(by_point.to_vec()),
            ..Selection::default()
        };
        let found = self
            .runtime
            .evaluate_selected(
                &self.momenta,
                &[7, 3, 11],
                &self.scales,
                false,
                None,
                &selection,
            )
            .unwrap();
        let diagnostics: Value = serde_json::from_str(&found.diagnostics_json).unwrap();
        diagnostics["lane_rescue"].clone()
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
/// other points absent; the checks' rotated evaluation counted, the rescued
/// points' second run not. (That the cross-backend run does not count shows in
/// `the_rescued_lanes_of_the_cross_backend_run_do_not_count`: TIRust, which it
/// runs here, refuses none of these lanes.)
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
        // one); the second run with the reduction-direction check, which this
        // set lacks, does not. The cross-backend run needs TIRust.
        let crosses: &[bool] = if cfg!(feature = "tir") {
            &[false, true]
        } else {
            &[false]
        };
        for &cross in crosses {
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

/// The cross-backend run is NinjaRS's where TIRust serves the call. NinjaRS
/// needs the lane rescue at this target, but its lanes are not those of the
/// values returned: the record is that of a call without the cross-backend run.
#[cfg(feature = "tir")]
#[test]
fn the_rescued_lanes_of_the_cross_backend_run_do_not_count() {
    for kind in ["ew", "li"] {
        let mut case = Case::open(kind);
        case.runtime.set_reduction_target(STRICT).unwrap();
        let (_, record) = case.evaluate(false);
        assert!(["7", "3", "11"].iter().all(|id| lanes(&record, id) > 0));
        case.runtime.set_reduction("tirust").unwrap();
        let [without, with] = [false, true].map(|cross| {
            let checks = StabilityChecks::with_default_rotations(1, false, false, cross).unwrap();
            case.runtime.set_stability_checks(checks);
            let (found, record) = case.evaluate(false);
            let diagnostics: Value = serde_json::from_str(&found.diagnostics_json).unwrap();
            for estimate in diagnostics["stability"]["estimates"].as_array().unwrap() {
                let checks = estimate["checks"].as_array().unwrap();
                let ran = checks.iter().any(|check| check[0] == "cross-backend");
                assert_eq!(ran, cross, "{kind}: {estimate}");
            }
            record
        });
        assert_eq!(with, without, "{kind}");
    }
}

/// Points with their own helicity rows are evaluated in groups that share a
/// row: each keeps the record it has when all points take its row.
#[test]
fn points_evaluated_in_groups_keep_their_own_records() {
    for kind in ["ew", "li"] {
        let mut case = Case::open(kind);
        case.runtime.set_reduction_target(STRICT).unwrap();
        let rows = case.runtime.shape().helicities as u32;
        let alone: Vec<Value> = (0..rows).map(|row| case.select([row; 3])).collect();
        // Two rows with rescued lanes at every point.
        let rescued: Vec<u32> = (0..rows)
            .filter(|&row| alone[row as usize].as_object().unwrap().len() == 3)
            .collect();
        let (first, second) = (rescued[0], rescued[rescued.len() - 1]);
        assert_ne!(first, second, "{kind}");
        let mixed = case.select([first, second, first]);
        for (id, row) in [("7", first), ("3", second), ("11", first)] {
            assert_eq!(mixed[id], alone[row as usize][id], "{kind} {id}");
        }
    }
}

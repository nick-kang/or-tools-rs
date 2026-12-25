use std::thread;
use std::time::{Duration, Instant};

use or_tools_rs::proto::constraint_proto::Constraint;
use or_tools_rs::proto::{CumulativeConstraintProto, LinearArgumentProto};
use or_tools_rs::{BoolVar, Comparison, CpModel, LinearExpr, Solution, SolveError, Solver};

#[allow(dead_code)]
#[path = "../examples/jobshop.rs"]
mod jobshop;

fn solver() -> Solver {
    Solver::new().workers(4).time_limit(Duration::from_secs(30))
}

fn solve(model: &CpModel) -> Solution {
    solver().solve(model).expect("the model has a solution")
}

#[test]
fn ft06_reaches_the_known_optimum_with_a_valid_schedule() {
    let jobs = jobshop::ft06();
    let (model, starts) = jobshop::model(&jobs);
    let solution = solve(&model);

    assert!(solution.is_optimal());
    assert_eq!(solution.objective(), 55.0);
    assert_eq!(solution.response().best_objective_bound, 55.0);

    // Check the schedule without relying on the solver.
    let mut busy = Vec::new();
    let schedule = jobs.iter().zip(&starts);
    for (job, starts) in schedule {
        let mut ready = 0;
        let tasks = job.iter().zip(starts);
        for (&(machine, duration), &start) in tasks {
            let start = solution[start];
            assert!(start >= ready, "a task starts before the previous one ends");
            ready = start + duration;
            busy.push((machine, start, ready));
        }
        assert!(ready <= 55);
    }
    busy.sort();
    for pair in busy.windows(2) {
        let ((m1, _, end), (m2, start, _)) = (pair[0], pair[1]);
        assert!(
            m1 != m2 || end <= start,
            "two tasks overlap on machine {m1}"
        );
    }
}

#[test]
fn constants_and_maximization_are_carried_through() {
    let mut model = CpModel::new();
    let x = model.int_var(-5..=5, "x");
    let y = model.int_var(-5..6, "y");
    model.add((x + y + 10).at_most(13)); // x + y <= 3
    model.add((y - 1).within(0..)); // y >= 1
    model.maximize(x * 2 + y + x + 100); // 3x + y + 100

    let solution = solve(&model);
    assert!(solution.is_optimal());
    assert_eq!((solution[x], solution[y]), (2, 1));
    assert_eq!(solution.value(x * 2 - y + 7), 10);
    assert_eq!(solution.objective(), 107.0);
}

#[test]
fn arithmetic_works_in_either_order_and_on_references() {
    let mut model = CpModel::new();
    let x = model.int_var(7..=7, "x");
    let y = model.int_var(20..=20, "y");
    let yes = model.bool_var("yes");
    model.add(yes.equals(1));
    let vars = [x, y];
    let solution = solve(&model);

    let expr = 2 * x - 3;
    let mut total = LinearExpr::default();
    total += &expr;
    total -= y;
    total *= 2;
    for (expr, expected) in [
        (total, -18),
        (100 - x, 93),
        (1 + x, 8),
        (5 - expr, -6),
        (-y, -20),
        (vars.iter().sum(), 27),
        (vars.iter().zip([10, 1]).map(|(v, k)| k * v).sum(), 90),
        (10 * yes + 100 * !yes, 10),
        (x - x, 0),
    ] {
        assert_eq!(solution.value(&expr), expected, "{expr:?}");
    }
}

#[test]
fn every_comparison_allows_exactly_the_right_values() {
    let allowed = |compare: fn(LinearExpr, LinearExpr) -> Comparison| -> Vec<i64> {
        (0..=4)
            .filter(|&value| {
                let mut model = CpModel::new();
                let x = model.int_var(value..=value, "x");
                let two = model.int_var(2..=2, "two");
                // The constants check that ranges move with them.
                model.add(compare(x + 5, two + 5));
                match solver().solve(&model) {
                    Ok(_) => true,
                    Err(SolveError::Infeasible(_)) => false,
                    Err(e) => panic!("{e}"),
                }
            })
            .collect()
    };
    assert_eq!(allowed(|x, y| x.at_most(y)), [0, 1, 2]);
    assert_eq!(allowed(|x, y| x.at_least(y)), [2, 3, 4]);
    assert_eq!(allowed(|x, y| x.equals(y)), [2]);
    assert_eq!(allowed(|x, y| x.not_equals(y)), [0, 1, 3, 4]);
    assert_eq!(allowed(|x, y| (x - y).within(-1..2)), [1, 2, 3]);
}

#[test]
fn conditions_apply_only_when_true() {
    for on in [true, false] {
        let mut model = CpModel::new();
        let x = model.int_var(0..=10, "x");
        let flag = model.bool_var("flag");
        model.add(flag.equals(on as i64));
        model.add(x.at_most(3)).only_if(flag).named("cap");
        model.add(x.at_most(6)).only_if(!flag);
        model.maximize(x);

        let solution = solve(&model);
        assert_eq!(solution[x], if on { 3 } else { 6 });
        assert_eq!((solution[flag], solution[!flag]), (on, !on));
        assert_eq!(model.proto().constraints[1].name, "cap");
    }
}

#[test]
fn boolean_constraints_limit_how_many_are_true() {
    let count = |maximize: bool, add: fn(&mut CpModel, [BoolVar; 3])| {
        let mut model = CpModel::new();
        let vars = ["a", "b", "c"].map(|name| model.bool_var(name));
        add(&mut model, vars);
        let total: LinearExpr = vars.iter().sum();
        if maximize {
            model.maximize(total)
        } else {
            model.minimize(total)
        }
        solve(&model).objective()
    };
    let range = |add| (count(false, add), count(true, add));
    assert_eq!(
        range(|m, v| {
            m.add_at_least_one(v);
        }),
        (1.0, 3.0)
    );
    assert_eq!(
        range(|m, v| {
            m.add_at_most_one(v);
        }),
        (0.0, 1.0)
    );
    assert_eq!(
        range(|m, v| {
            m.add_exactly_one(v);
        }),
        (1.0, 1.0)
    );
    // a, a => b, b => !c
    let implied = |m: &mut CpModel, [a, b, c]: [BoolVar; 3]| {
        m.add_at_least_one([a]);
        m.add_implication(a, b);
        m.add_implication(b, !c);
    };
    assert_eq!(range(implied), (2.0, 2.0));
}

#[test]
fn optional_intervals_overlap_only_when_absent() {
    let mut model = CpModel::new();
    // Two tasks of length 6 can't both fit in 10 time units.
    let present = ["a", "b"].map(|name| {
        let start = model.int_var(0..=4, name);
        let present = model.bool_var(format!("{name}_present"));
        (model.optional_fixed_interval(start, 6, present), present)
    });
    model.add_no_overlap(present.map(|(interval, _)| interval));
    model.maximize(
        present
            .iter()
            .map(|(_, present)| present)
            .sum::<LinearExpr>(),
    );
    assert_eq!(solve(&model).objective(), 1.0);
}

#[test]
fn generated_constraints_can_be_added_directly() {
    let mut model = CpModel::new();
    let a = model.int_var(3..=3, "a");
    let b = model.int_var(4..=4, "b");
    let product = model.int_var(0..=100, "product");
    model.add_proto(Constraint::IntProd(LinearArgumentProto {
        target: Some((product - 1).into()),
        exprs: [a, b].map(|v| LinearExpr::from(v).into()).into(),
    }));
    assert_eq!(solve(&model)[product], 13);

    let start = model.int_var(0..=2, "start");
    let task = model.fixed_interval(start, 5);
    model.add_proto(Constraint::Cumulative(CumulativeConstraintProto {
        capacity: Some(LinearExpr::from_constant(1).into()),
        intervals: vec![task.index()],
        demands: vec![LinearExpr::from_constant(2).into()],
    }));
    assert!(matches!(
        solver().solve(&model),
        Err(SolveError::Infeasible(_))
    ));
}

#[test]
fn all_different_makes_a_pigeonhole_infeasible() {
    let mut model = CpModel::new();
    let vars: Vec<_> = (0..4)
        .map(|i| model.int_var(0..3, format!("v{i}")))
        .collect();
    model.add_all_different(&vars);
    assert!(matches!(
        solver().solve(&model),
        Err(SolveError::Infeasible(_))
    ));
}

#[test]
fn max_equality_picks_the_largest() {
    let mut model = CpModel::new();
    let vars = [3, 8, 5].map(|v| model.int_var(v..=v, format!("v{v}")));
    let max = model.int_var(0..=100, "max");
    model.add_max_equality(max, vars);
    assert_eq!(solve(&model)[max], 8);
}

#[test]
fn invalid_input_is_an_error_with_a_reason() {
    let reason = |model: &CpModel, solver: Solver| match solver.solve(model) {
        Err(SolveError::InvalidModel(reason)) => reason,
        other => panic!("expected InvalidModel, got {other:?}"),
    };

    let mut unbounded = CpModel::new();
    unbounded.int_var(.., "x");
    assert!(!reason(&unbounded, solver()).is_empty());

    let mut negative_size = CpModel::new();
    let start = negative_size.int_var(0..=10, "start");
    negative_size.fixed_interval(start, -1);
    assert!(!reason(&negative_size, solver()).is_empty());

    let mut bad_settings = solver();
    bad_settings.params_mut().max_time_in_seconds = Some(-1.0);
    assert!(!reason(&CpModel::new(), bad_settings).is_empty());
}

#[test]
#[should_panic(expected = "coefficient overflow")]
fn overflow_panics_instead_of_changing_the_model() {
    let mut model = CpModel::new();
    let x = model.int_var(0..=1, "x");
    let _ = i64::MAX * x * 2;
}

#[test]
#[should_panic(expected = "value overflow")]
fn values_that_do_not_fit_panic_instead_of_wrapping() {
    let mut model = CpModel::new();
    let x = model.int_var(2..=2, "x");
    let _ = solve(&model).value(i64::MAX * x);
}

#[test]
fn stop_handle_interrupts_a_running_solve() {
    // Still far from proven optimal after 30 seconds. More jobs would make it
    // easier: with 50, the busiest machine alone decides the makespan.
    let mut seed = 1_u64;
    let mut random = |n: u64| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) % n
    };
    let jobs: Vec<jobshop::Job> = (0..30)
        .map(|_| {
            let mut machines: Vec<usize> = (0..20).collect();
            for i in (1..machines.len()).rev() {
                machines.swap(i, random(i as u64 + 1) as usize);
            }
            machines
                .into_iter()
                .map(|m| (m, 1 + random(99) as i64))
                .collect()
        })
        .collect();
    let (model, _) = jobshop::model(&jobs);

    let solver = solver();
    let handle = solver.stop_handle();
    let begin = Instant::now();
    let stopper = thread::spawn(move || {
        thread::sleep(Duration::from_secs(1));
        handle.stop();
    });
    let result = solver.solve(&model);
    let elapsed = begin.elapsed();
    stopper.join().expect("stopping does not panic");

    match result {
        Ok(solution) => assert!(
            !solution.is_optimal(),
            "solved before the stop, so this problem is too easy for the test"
        ),
        Err(SolveError::Unknown(_)) => {}
        Err(e) => panic!("{e}"),
    }
    assert!(
        elapsed >= Duration::from_secs(1),
        "finished before the stop: {elapsed:?}"
    );
    assert!(
        elapsed < Duration::from_secs(15),
        "the stop was ignored: {elapsed:?}"
    );
}

//! Solves the 6x6 job shop "ft06" (Fisher and Thompson, 1963): each job visits
//! every machine in a given order, and machines do one task at a time. The
//! shortest possible schedule is known to take 55.
//!
//! Run with `cargo run --example jobshop`.

use or_tools_rs::{CpModel, IntVar, ORTOOLS_TAG, SolveError};

/// `(machine, duration)` for each task of a job, in order.
pub type Job = Vec<(usize, i64)>;

pub fn ft06() -> Vec<Job> {
    [
        [(2, 1), (0, 3), (1, 6), (3, 7), (5, 3), (4, 6)],
        [(1, 8), (2, 5), (4, 10), (5, 10), (0, 10), (3, 4)],
        [(2, 5), (3, 4), (5, 8), (0, 9), (1, 1), (4, 7)],
        [(1, 5), (0, 5), (2, 5), (3, 3), (4, 8), (5, 9)],
        [(2, 9), (1, 3), (4, 5), (5, 4), (0, 3), (3, 1)],
        [(1, 3), (3, 3), (5, 9), (0, 10), (4, 4), (2, 1)],
    ]
    .map(Vec::from)
    .into()
}

/// Builds the model and returns it with each task's start time.
pub fn model(jobs: &[Job]) -> (CpModel, Vec<Vec<IntVar>>) {
    let tasks = || jobs.iter().flatten();
    let horizon = tasks().map(|&(_, duration)| duration).sum();
    let machines = tasks().map(|&(machine, _)| machine + 1).max().unwrap_or(0);

    let mut model = CpModel::new();
    let makespan = model.int_var(0..=horizon, "makespan");
    let mut on_machine = vec![Vec::new(); machines];
    let mut starts = Vec::new();
    for (j, job) in jobs.iter().enumerate() {
        let mut job_starts = Vec::new();
        let mut previous_end = None;
        for (t, &(machine, duration)) in job.iter().enumerate() {
            let start = model.int_var(0..=horizon, format!("start_{j}_{t}"));
            if let Some(end) = previous_end {
                model.add(start.at_least(end));
            }
            previous_end = Some(start + duration);
            on_machine[machine].push(model.fixed_interval(start, duration));
            job_starts.push(start);
        }
        if let Some(end) = previous_end {
            model.add(makespan.at_least(end));
        }
        starts.push(job_starts);
    }
    for intervals in on_machine {
        model.add_no_overlap(intervals);
    }
    model.minimize(makespan);
    (model, starts)
}

fn main() -> Result<(), SolveError> {
    let jobs = ft06();
    let (model, starts) = model(&jobs);
    let solution = model.solve()?;

    let optimal = if solution.is_optimal() {
        "optimal"
    } else {
        "best found"
    };
    let seconds = solution.response().wall_time;
    println!(
        "or-tools {ORTOOLS_TAG}: makespan {} ({optimal}) in {seconds:.3}s",
        solution.objective()
    );
    let schedule = jobs.iter().zip(starts).enumerate();
    for (j, (job, starts)) in schedule {
        print!("job {j}:");
        let tasks = job.iter().zip(starts);
        for (&(machine, duration), start) in tasks {
            let start = solution[start];
            print!("  m{machine} {start:>2}-{:<2}", start + duration);
        }
        println!();
    }
    Ok(())
}

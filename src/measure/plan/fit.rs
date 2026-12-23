//! Bounded least squares with finite differences and column-scaled
//! Levenberg-Marquardt steps. Only pure numeric expressions are evaluated.
use super::*;

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

pub(super) fn solve(
    initial: &[f64],
    lo: &[f64],
    hi: &[f64],
    mut residual: impl FnMut(Vec<f64>) -> Result<Data>,
) -> Result<Data> {
    let mut x = initial.to_vec();
    let n = x.len();
    ensure!(
        n <= 32
            && lo.len() == n
            && hi.len() == n
            && (0..n).all(|i| lo[i] < hi[i] && x[i] >= lo[i] && x[i] <= hi[i]),
        "fit needs 1..32 starting values within corresponding lower and upper bounds"
    );
    let mut size = None;
    let mut evaluate = |p: Vec<f64>| -> Result<Vec<f64>> {
        let v = residual(p)?;
        let r = v.numbers()?;
        ensure!(
            (n..=65536).contains(&r.len()) && *size.get_or_insert(r.len()) == r.len(),
            "fit needs a fixed residual count between {n} and 65536"
        );
        Ok(r.to_vec())
    };
    let mut r = evaluate(x.clone())?;
    let mut cost = dot(&r, &r);
    let mut damping = 0.001f64;
    for iteration in 0..80 {
        let mut cols = Vec::new();
        let mut scales = Vec::new();
        for i in 0..n {
            let delta = 1e-5 * x[i].abs().max(1.);
            let mut a = x.clone();
            let mut b = x.clone();
            a[i] = (x[i] - delta).max(lo[i]);
            b[i] = (x[i] + delta).min(hi[i]);
            let h = b[i] - a[i];
            let mut col = evaluate(b)?;
            for (value, base) in col.iter_mut().zip(evaluate(a)?) {
                *value = (*value - base) / h;
            }
            let scale = dot(&col, &col).sqrt();
            ensure!(
                scale > 0. && scale.is_finite(),
                "fit has no sensitivity to coefficient {i}"
            );
            for value in &mut col {
                *value /= scale;
            }
            scales.push(scale);
            cols.push(col);
        }
        let mut matrix = vec![vec![0.; n + 1]; n];
        for (i, row) in matrix.iter_mut().enumerate() {
            for (j, col) in cols.iter().enumerate() {
                row[j] = dot(&cols[i], col);
            }
            row[i] += damping;
            row[n] = -dot(&cols[i], &r);
        }
        for i in 0..n {
            let pivot = matrix[i][i];
            ensure!(
                pivot > 0. && pivot.is_finite(),
                "singular or non-finite model"
            );
            for v in &mut matrix[i][i..] {
                *v /= pivot;
            }
            let pivot_row = matrix[i].clone();
            for (j, row) in matrix.iter_mut().enumerate() {
                if i != j {
                    let factor = row[i];
                    for k in i..=n {
                        row[k] -= factor * pivot_row[k];
                    }
                }
            }
        }
        let trial: Vec<_> = (0..n)
            .map(|i| (x[i] + matrix[i][n] / scales[i]).clamp(lo[i], hi[i]))
            .collect();
        let small = (0..n).all(|i| (trial[i] - x[i]).abs() <= 1e-8 * (1. + x[i].abs()));
        let next = evaluate(trial.clone())?;
        let next_cost = dot(&next, &next);
        let improved = next_cost < cost;
        if improved {
            x = trial;
            r = next;
            cost = next_cost;
        }
        if small && (improved || damping < 1.) || cost < 1e-16 * r.len() as f64 {
            return Data::fields([
                ("params", Data::series(x)?),
                ("rms", Data::scalar((cost / r.len() as f64).sqrt())?),
                ("iterations", Data::Scalar((iteration + 1) as f64)),
            ]);
        }
        damping = if improved {
            (damping / 3.).max(1e-12)
        } else {
            damping * 10.
        };
    }
    bail!("fit did not converge in 80 iterations. Check starting values and model bounds")
}

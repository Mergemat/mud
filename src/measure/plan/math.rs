use super::*;
use std::collections::VecDeque;

fn quantile(sorted: &[f64], q: f64) -> f64 {
    let p = q * (sorted.len() - 1) as f64;
    let t = p.fract();
    sorted[p.floor() as usize] * (1. - t) + sorted[p.ceil() as usize] * t
}
fn mean(x: &[f64]) -> f64 {
    x.iter().sum::<f64>() / x.len() as f64
}
fn square(x: f64) -> f64 {
    x * x
}

pub(super) fn describe(x: &[f64]) -> Result<Value> {
    ensure!(!x.is_empty(), "no observations");
    let mut sorted = x.to_vec();
    sorted.sort_unstable_by(f64::total_cmp);
    let m = mean(x);
    ensure!(m.is_finite(), "mean overflow");
    Ok(
        json!({"count":x.len(),"mean":m,"min":sorted[0],"max":sorted[x.len()-1],
        "median":quantile(&sorted,0.5),"p05":quantile(&sorted,0.05),"p95":quantile(&sorted,0.95),
        "max_index":x.iter().position(|v|*v==sorted[x.len()-1])}),
    )
}

// Centered maximum in amortized linear time, shrinking at both ends.
fn rolling(x: &[f64], radius: usize) -> Vec<f64> {
    let mut queue = VecDeque::<usize>::new();
    let mut j = 0;
    (0..x.len())
        .map(|i| {
            while queue.front().is_some_and(|&k| k < i.saturating_sub(radius)) {
                queue.pop_front();
            }
            while j < x.len() && j <= i.saturating_add(radius) {
                while queue.back().is_some_and(|&k| x[k] <= x[j]) {
                    queue.pop_back();
                }
                queue.push_back(j);
                j += 1;
            }
            x[queue[0]]
        })
        .collect()
}

pub(super) fn apply(op: &str, args: &[Data]) -> Result<Data> {
    use Data::*;
    let x = args[0].numbers()?;
    let n = x.len() as f64;
    match (op, args) {
        ("list", _) => return Data::series(args.iter().map(Data::number).collect::<Result<_>>()?),
        ("range", [count]) => {
            let count = count.index()?;
            ensure!(count <= LIMIT, "range too large");
            return Data::series((0..count).map(|i| i as f64).collect());
        }
        ("diff", _) => return Data::series(x.windows(2).map(|w| w[1] - w[0]).collect()),
        ("cumsum", _) => {
            let mut sum = 0.;
            return Data::series(
                x.iter()
                    .map(|v| {
                        sum += v;
                        sum
                    })
                    .collect(),
            );
        }
        ("center", _) => {
            let m = mean(x);
            return if matches!(args[0], Scalar(_)) {
                Ok(Scalar(0.))
            } else {
                Data::series(x.iter().map(|v| v - m).collect())
            };
        }
        ("rollingMax", [_, r]) => return Data::series(rolling(x, r.index()?)),
        ("slice", [_, start, end, ..]) => {
            let stride = args.get(3).map_or(Ok(1), Data::index)?;
            ensure!(stride > 0, "stride must be positive");
            let span = x
                .get(start.index()?..end.index()?)
                .context("slice outside series")?;
            return Data::series(span.iter().step_by(stride).copied().collect());
        }
        ("mask" | "corr", [_, b]) => {
            let y = b.numbers()?;
            ensure!(x.len() == y.len(), "series lengths differ");
            if op == "mask" {
                return Data::series(
                    x.iter()
                        .zip(y)
                        .filter_map(|(v, m)| (*m != 0.).then_some(*v))
                        .collect(),
                );
            }
            let (a, b) = (mean(x), mean(y));
            let cov = x.iter().zip(y).map(|(v, w)| (v - a) * (w - b)).sum::<f64>();
            let energy = |z: &[f64], m| z.iter().map(|v| square(v - m)).sum::<f64>();
            return Data::scalar(cov / (energy(x, a) * energy(y, b)).sqrt());
        }
        ("median" | "quantile", _) => {
            let q = args.get(1).map_or(Ok(0.5), Data::number)?;
            ensure!((0.0..=1.).contains(&q), "quantile outside 0..1");
            let mut sorted = x.to_vec();
            sorted.sort_unstable_by(f64::total_cmp);
            return Data::scalar(quantile(&sorted, q));
        }
        ("at", [_, i]) => return Data::scalar(*x.get(i.index()?).context("index outside series")?),
        ("length", _) => return Ok(Scalar(n)),
        ("argmax", _) => {
            let best = (1..x.len()).fold(0, |i, j| if x[j] > x[i] { j } else { i });
            return Ok(Scalar(best as f64));
        }
        ("min", [_]) => return Ok(Scalar(x.iter().copied().fold(f64::INFINITY, f64::min))),
        ("max", [_]) => return Ok(Scalar(x.iter().copied().fold(f64::NEG_INFINITY, f64::max))),
        ("mean", _) => return Data::scalar(mean(x)),
        ("sum", _) => return Data::scalar(x.iter().sum()),
        ("sd" | "rms", _) => {
            let m = if op == "sd" { mean(x) } else { 0. };
            return Data::scalar((x.iter().map(|v| square(v - m)).sum::<f64>() / n).sqrt());
        }
        _ => {}
    }
    let mut width = None;
    for v in args {
        if let Series(values) = v {
            ensure!(
                width.is_none_or(|w| w == values.len()),
                "series lengths differ"
            );
            width = Some(values.len());
        }
    }
    let y = args.get(1).map(Data::numbers).transpose()?.unwrap_or(&[0.]);
    let z = args.get(2).map(Data::numbers).transpose()?.unwrap_or(&[0.]);
    let point = |i: usize| {
        let a = x[i.min(x.len() - 1)];
        let b = y[i.min(y.len() - 1)];
        match op {
            "+" => a + b,
            "-" if args.len() == 1 => -a,
            "-" => a - b,
            "*" => a * b,
            "/" => a / b,
            "%" => a % b,
            "min" => a.min(b),
            "max" => a.max(b),
            "sin" => a.sin(),
            "cos" => a.cos(),
            "abs" => a.abs(),
            "floor" => a.floor(),
            "ceil" => a.ceil(),
            "round" => a.round(),
            "sqrt" => a.sqrt(),
            "log2" => a.log2(),
            "log10" => a.log10(),
            "exp" => a.exp(),
            "db" => 20. * a.abs().log10(),
            "amp" => 10f64.powf(a / 20.),
            "pow" => a.powf(b),
            "atan2" => a.atan2(b),
            "hypot" => a.hypot(b),
            "<" => f64::from(a < b),
            ">" => f64::from(a > b),
            "<=" => f64::from(a <= b),
            ">=" => f64::from(a >= b),
            "!=" => f64::from(a != b),
            "==" => f64::from(a == b),
            "!" => f64::from(a == 0.),
            "&&" => f64::from(a != 0. && b != 0.),
            "||" => f64::from(a != 0. || b != 0.),
            "select" => {
                if a != 0. {
                    b
                } else {
                    z[i.min(z.len() - 1)]
                }
            }
            _ => unreachable!("checked numeric operation {op}"),
        }
    };
    if let Some(len) = width {
        Data::series((0..len).map(point).collect())
    } else {
        Data::scalar(point(0))
    }
}

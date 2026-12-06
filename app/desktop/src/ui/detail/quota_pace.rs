//! 用量节奏推算（从 `quota_plan_data.rs` 拆出）。

use super::quota_plan::PlanInput;
use super::quota_plan_data::{SamplePoint, Win, CONFIDENCE_AGE};

pub fn pace(history: &[SamplePoint], now: i64) -> (Option<f64>, Option<f64>) {
    let mut used = 0.0;
    let mut hours = 0.0;
    let mut paired = 0.0;
    let mut short = 0.0;
    let mut count = 0;
    for s in history.iter().filter(|s| s.at > now - CONFIDENCE_AGE) {
        used += s.used;
        hours += s.hours;
        count += 1;
        if let Some(v) = s.short {
            paired += s.used;
            short += v;
        }
    }
    (
        (count >= 2 && used >= 1.0 && hours > 0.0).then(|| used / hours),
        (short >= 2.0 && paired >= 0.2).then(|| 100.0 * paired / short),
    )
}

#[derive(Debug, Clone, Default)]
pub struct Prepared {
    pub end: Option<i64>,
    pub main: Option<Win>,
    pub week: Option<(f64, i64)>,
    pub short: Option<Win>,
    pub short_capacity: Option<f64>,
    pub short_reset: Option<i64>,
    pub rate: Option<f64>,
    pub main_period: i64,
    pub unit: &'static str,
    pub exhausted: bool,
    pub reason: Option<String>,
}

impl Prepared {
    pub fn to_plan_input(&self) -> Option<PlanInput> {
        let rate = self.rate?;
        let end_at = self.end?;
        let main = self.main.as_ref()?;
        let main_reset_at = main.reset?;
        Some(PlanInput {
            remain: main.remaining,
            main_reset_at,
            end_at,
            main_period: self.main_period,
            rate_per_hour: rate,
            week: self.week,
            short: self.short.as_ref().map(|s| s.remaining),
            short_reset: self.short_reset,
            short_capacity: self.short_capacity,
        })
    }
}

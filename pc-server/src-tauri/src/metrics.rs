use crate::proto::otl::{LinkQuality, LinkQualityGrade};
use parking_lot::Mutex;
use serde::Serialize;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const WINDOW_DURATION: Duration = Duration::from_secs(3);
const STALL_THRESHOLD_MS: f64 = 60.0;
const SEVERE_STALL_MS: f64 = 200.0;
const IDLE_GAP_MS: f64 = 500.0; // gaps > 500ms mean user lifted the pen, not a stall

#[derive(Debug, Clone, Serialize)]
pub struct LinkMetricsSnapshot {
    pub grade: String,
    pub age_p50_ms: f64,
    pub age_p95_ms: f64,
    pub stalls_in_window: u32,
    pub longest_stall_ms: u32,
    pub effective_hz: f64,
    pub diagnosis: String,
    pub total_events: u64,
}

struct Sample {
    received_at: Instant,
    gap_ms: f64,
}

pub struct LinkStallMeter {
    inner: Mutex<MeterInner>,
}

struct MeterInner {
    samples: VecDeque<Sample>,
    last_received: Option<Instant>,
    total_events: u64,
}

impl LinkStallMeter {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(MeterInner {
                samples: VecDeque::with_capacity(1024),
                last_received: None,
                total_events: 0,
            }),
        }
    }

    pub fn record_event(&self) {
        let now = Instant::now();
        let mut g = self.inner.lock();
        g.total_events += 1;

        if let Some(prev) = g.last_received {
            let gap_ms = now.duration_since(prev).as_secs_f64() * 1000.0;
            if gap_ms <= IDLE_GAP_MS {
                g.samples.push_back(Sample {
                    received_at: now,
                    gap_ms,
                });
            }
        }
        g.last_received = Some(now);

        while let Some(front) = g.samples.front() {
            if now.duration_since(front.received_at) > WINDOW_DURATION {
                g.samples.pop_front();
            } else {
                break;
            }
        }
    }

    pub fn snapshot(&self, transport: &str) -> (LinkQuality, LinkMetricsSnapshot) {
        let now = Instant::now();
        let mut g = self.inner.lock();
        while let Some(front) = g.samples.front() {
            if now.duration_since(front.received_at) > WINDOW_DURATION {
                g.samples.pop_front();
            } else {
                break;
            }
        }

        if g.samples.is_empty() {
            let proto = LinkQuality {
                grade: LinkQualityGrade::LinkQualityExcellent as i32,
                age_p50_ms: 0.0,
                age_p95_ms: 0.0,
                stalls_in_window: 0,
                longest_stall_ms: 0,
                effective_hz: 0.0,
                diagnosis: "Idle — ready for stylus input".into(),
            };
            let ui = LinkMetricsSnapshot {
                grade: "excellent".into(),
                age_p50_ms: 0.0,
                age_p95_ms: 0.0,
                stalls_in_window: 0,
                longest_stall_ms: 0,
                effective_hz: 0.0,
                diagnosis: proto.diagnosis.clone(),
                total_events: g.total_events,
            };
            return (proto, ui);
        }

        let mut gaps: Vec<f64> = g.samples.iter().map(|s| s.gap_ms).collect();
        gaps.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

        let p50 = percentile(&gaps, 0.50);
        let p95 = percentile(&gaps, 0.95);
        let stalls = gaps.iter().filter(|&&ms| ms >= STALL_THRESHOLD_MS).count() as u32;
        let longest = gaps.last().copied().unwrap_or(0.0);

        let span_s = if g.samples.len() >= 2 {
            g.samples
                .back()
                .unwrap()
                .received_at
                .duration_since(g.samples.front().unwrap().received_at)
                .as_secs_f64()
                .max(0.05)
        } else {
            1.0
        };
        let effective_hz = g.samples.len() as f64 / span_s;

        let (grade_enum, grade_str, diagnosis) = if longest >= SEVERE_STALL_MS || stalls >= 4 {
            let hint = if transport == "usb" {
                "Severe stalls over USB: PC CPU may be overloaded or cable is unstable."
            } else {
                "Wi-Fi stalls >= 200ms detected. Switch to USB (ADB) or 5GHz/Ethernet for lowest latency."
            };
            (LinkQualityGrade::LinkQualityPoor, "poor", hint.to_string())
        } else if stalls >= 1 || p95 >= 35.0 {
            (
                LinkQualityGrade::LinkQualityFair,
                "fair",
                format!("Occasional jitter (p95 {:.1} ms, longest {:.0} ms).", p95, longest),
            )
        } else if p95 >= 18.0 {
            (
                LinkQualityGrade::LinkQualityGood,
                "good",
                format!("Smooth input at {:.0} Hz (p50 {:.1} ms).", effective_hz, p50),
            )
        } else {
            (
                LinkQualityGrade::LinkQualityExcellent,
                "excellent",
                format!("Ultra-responsive {:.0} Hz (p50 {:.1} ms).", effective_hz, p50),
            )
        };

        let proto = LinkQuality {
            grade: grade_enum as i32,
            age_p50_ms: p50,
            age_p95_ms: p95,
            stalls_in_window: stalls,
            longest_stall_ms: longest.round() as u32,
            effective_hz,
            diagnosis: diagnosis.clone(),
        };
        let ui = LinkMetricsSnapshot {
            grade: grade_str.into(),
            age_p50_ms: p50,
            age_p95_ms: p95,
            stalls_in_window: stalls,
            longest_stall_ms: longest.round() as u32,
            effective_hz,
            diagnosis,
            total_events: g.total_events,
        };
        (proto, ui)
    }
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stall_meter_empty_is_excellent() {
        let meter = LinkStallMeter::new();
        let (proto, ui) = meter.snapshot("wifi");
        assert_eq!(proto.grade, LinkQualityGrade::LinkQualityExcellent as i32);
        assert_eq!(ui.total_events, 0);
    }
}

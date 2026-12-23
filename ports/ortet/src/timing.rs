use std::time::{Duration, Instant};

pub fn elapsed_us(span: Duration) -> u64 {
    u64::try_from(span.as_micros()).unwrap_or(u64::MAX)
}

#[cfg(feature = "scripted")]
fn page_time_ms() -> f64 {
    script_runtime_api::SharedClock::process().now_ms()
}

#[cfg(not(feature = "scripted"))]
fn page_time_ms() -> f64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0
}

pub struct PageClock(f64);

impl PageClock {
    pub fn start() -> Self {
        Self(page_time_ms())
    }

    pub fn elapsed_ms(&self) -> f64 {
        page_time_ms() - self.0
    }
}

pub struct Phase(Instant);

impl Phase {
    pub fn start() -> Self {
        Self(Instant::now())
    }

    pub fn lap(&mut self) -> u64 {
        let now = Instant::now();
        let span = elapsed_us(now.duration_since(self.0));
        self.0 = now;
        span
    }

    pub fn read(&self) -> u64 {
        elapsed_us(self.0.elapsed())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameTiming {
    pub index: u32,
    pub mutate_us: u64,
    pub frame_us: u64,
    pub raster_us: u64,
    pub compose_us: u64,
    pub acquire_us: u64,
    pub present_us: u64,
    pub total_us: u64,
    pub mutations: u32,
    pub restyled: u32,
    pub parse_us: u64,
    pub style_us: u64,
    pub layout_us: u64,
    pub paint_us: u64,
}

impl FrameTiming {
    pub const fn work_us(&self) -> u64 {
        self.mutate_us + self.frame_us + self.raster_us + self.compose_us
    }

    pub const fn wait_us(&self) -> u64 {
        self.acquire_us + self.present_us
    }

    pub const fn other_us(&self) -> u64 {
        self.total_us
            .saturating_sub(self.work_us() + self.wait_us())
    }

    pub const fn engine_phases_us(&self) -> u64 {
        self.style_us + self.layout_us + self.paint_us
    }

    pub const fn frame_other_us(&self) -> u64 {
        self.frame_us.saturating_sub(self.engine_phases_us())
    }

    pub const fn has_phases(&self) -> bool {
        self.parse_us + self.engine_phases_us() > 0
    }

    fn json(&self) -> String {
        format!(
            "{{\"frame\":{},\"mutate_us\":{},\"frame_us\":{},\"raster_us\":{},\"compose_us\":{},\
             \"acquire_us\":{},\"present_us\":{},\"work_us\":{},\"wait_us\":{},\"other_us\":{},\
             \"total_us\":{},\"mutations\":{},\"restyled\":{},\
             \"parse_us\":{},\"style_us\":{},\"layout_us\":{},\"paint_us\":{},\
             \"frame_other_us\":{}}}",
            self.index,
            self.mutate_us,
            self.frame_us,
            self.raster_us,
            self.compose_us,
            self.acquire_us,
            self.present_us,
            self.work_us(),
            self.wait_us(),
            self.other_us(),
            self.total_us,
            self.mutations,
            self.restyled,
            self.parse_us,
            self.style_us,
            self.layout_us,
            self.paint_us,
            self.frame_other_us(),
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Percentiles {
    pub median_us: u64,
    pub p95_us: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TimingSummary {
    pub frames: u32,
    pub work: Percentiles,
    pub wait: Percentiles,
    pub total: Percentiles,
    pub frame_phase: Percentiles,
    pub raster: Percentiles,
    pub mutate: Percentiles,
    pub mutations: u64,
    pub restyled: u64,
    pub parse_us: u64,
    pub style_us: u64,
    pub layout_us: u64,
    pub paint_us: u64,
}

#[derive(Clone, Debug, Default)]
pub struct TimingLog {
    frames: Vec<FrameTiming>,
    warmup: u32,
}

impl TimingLog {
    pub fn new(warmup: u32) -> Self {
        Self {
            frames: Vec::new(),
            warmup,
        }
    }

    pub fn push(&mut self, timing: FrameTiming) {
        self.frames.push(timing);
    }

    pub fn frames(&self) -> &[FrameTiming] {
        &self.frames
    }

    pub fn measured(&self) -> &[FrameTiming] {
        let skip = self.warmup as usize;
        if self.frames.len() > skip {
            &self.frames[skip..]
        } else {
            &self.frames
        }
    }

    pub fn summary(&self) -> TimingSummary {
        let measured = self.measured();
        TimingSummary {
            frames: measured.len() as u32,
            work: percentiles(measured, FrameTiming::work_us),
            wait: percentiles(measured, FrameTiming::wait_us),
            total: percentiles(measured, |frame| frame.total_us),
            frame_phase: percentiles(measured, |frame| frame.frame_us),
            raster: percentiles(measured, |frame| frame.raster_us),
            mutate: percentiles(measured, |frame| frame.mutate_us),
            mutations: measured
                .iter()
                .map(|frame| u64::from(frame.mutations))
                .sum(),
            restyled: measured.iter().map(|frame| u64::from(frame.restyled)).sum(),
            parse_us: measured.iter().map(|frame| frame.parse_us).sum(),
            style_us: measured.iter().map(|frame| frame.style_us).sum(),
            layout_us: measured.iter().map(|frame| frame.layout_us).sum(),
            paint_us: measured.iter().map(|frame| frame.paint_us).sum(),
        }
    }

    pub fn to_json(&self, header: &[(&str, String)]) -> String {
        let summary = self.summary();
        let mut out = String::from("{\n");
        for (key, value) in header {
            out.push_str(&format!("  {}: {},\n", json_string(key), value));
        }
        out.push_str(&format!("  \"warmup_frames\": {},\n", self.warmup));
        out.push_str(&format!(
            "  \"summary\": {{\"frames\": {}, \"mutations\": {}, \"restyled\": {}, \
             \"work_median_us\": {}, \"work_p95_us\": {}, \"wait_median_us\": {}, \
             \"wait_p95_us\": {}, \"total_median_us\": {}, \"total_p95_us\": {}, \
             \"frame_phase_median_us\": {}, \"raster_median_us\": {}, \"mutate_median_us\": {}, \
             \"parse_us\": {}, \"style_us\": {}, \"layout_us\": {}, \"paint_us\": {}}},\n",
            summary.frames,
            summary.mutations,
            summary.restyled,
            summary.work.median_us,
            summary.work.p95_us,
            summary.wait.median_us,
            summary.wait.p95_us,
            summary.total.median_us,
            summary.total.p95_us,
            summary.frame_phase.median_us,
            summary.raster.median_us,
            summary.mutate.median_us,
            summary.parse_us,
            summary.style_us,
            summary.layout_us,
            summary.paint_us,
        ));
        out.push_str("  \"frames\": [\n");
        for (index, frame) in self.frames.iter().enumerate() {
            out.push_str("    ");
            out.push_str(&frame.json());
            if index + 1 < self.frames.len() {
                out.push(',');
            }
            out.push('\n');
        }
        out.push_str("  ]\n}\n");
        out
    }
}

pub fn json_string(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('"');
    for character in raw.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other if (other as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", other as u32)),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

fn percentiles(frames: &[FrameTiming], measure: impl Fn(&FrameTiming) -> u64) -> Percentiles {
    if frames.is_empty() {
        return Percentiles::default();
    }
    let mut values: Vec<u64> = frames.iter().map(&measure).collect();
    values.sort_unstable();
    let median_us = if values.len() % 2 == 1 {
        values[values.len() / 2]
    } else {
        let high = values.len() / 2;
        values[high - 1].midpoint(values[high])
    };
    let rank = (values.len() * 95).div_ceil(100).max(1);
    Percentiles {
        median_us,
        p95_us: values[rank - 1],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(index: u32, work: [u64; 4], wait: [u64; 2], other: u64) -> FrameTiming {
        let total = work.iter().chain(wait.iter()).sum::<u64>() + other;
        FrameTiming {
            index,
            mutate_us: work[0],
            frame_us: work[1],
            raster_us: work[2],
            compose_us: work[3],
            acquire_us: wait[0],
            present_us: wait[1],
            total_us: total,
            mutations: 1,
            restyled: 3,
            ..FrameTiming::default()
        }
    }

    #[test]
    fn engine_phases_partition_the_frame_span_without_changing_work() {
        let mut timing = frame(0, [10, 4_000, 900, 60], [15_800, 120], 45);
        assert!(!timing.has_phases());
        assert_eq!(timing.engine_phases_us(), 0);
        assert_eq!(timing.frame_other_us(), 4_000);

        timing.parse_us = 900_000;
        timing.style_us = 1_200;
        timing.layout_us = 2_300;
        timing.paint_us = 400;
        assert!(timing.has_phases());
        assert_eq!(timing.engine_phases_us(), 3_900);
        assert_eq!(timing.frame_other_us(), 100);
        assert_eq!(timing.work_us(), 4_970);
        assert_eq!(timing.other_us(), 45);
    }

    #[test]
    fn work_and_wait_are_disjoint_and_sum_to_the_frame() {
        let timing = frame(0, [10, 4_000, 900, 60], [15_800, 120], 45);
        assert_eq!(timing.work_us(), 4_970);
        assert_eq!(timing.wait_us(), 15_920);
        assert_eq!(timing.other_us(), 45);
        assert_eq!(
            timing.work_us() + timing.wait_us() + timing.other_us(),
            timing.total_us,
            "the three parts partition the measured frame"
        );
        assert!(
            timing.wait_us() > timing.work_us(),
            "a vsync-bound frame must not report its block as work"
        );
    }

    #[test]
    fn the_residual_never_goes_negative() {
        let mut timing = frame(0, [1, 1, 1, 1], [1, 1], 0);
        timing.total_us = 3;
        assert_eq!(timing.other_us(), 0);
    }

    #[test]
    fn percentiles_are_nearest_rank_over_the_measured_frames() {
        let mut log = TimingLog::new(1);
        log.push(frame(0, [0, 900_000, 1_000, 50], [200, 100], 0));
        for (index, work) in [1_000u64, 2_000, 3_000, 4_000, 100_000]
            .into_iter()
            .enumerate()
        {
            log.push(frame(index as u32 + 1, [0, work, 0, 0], [16_000, 0], 0));
        }
        let summary = log.summary();
        assert_eq!(summary.frames, 5, "the cold frame is not in the summary");
        assert_eq!(summary.work.median_us, 3_000);
        assert_eq!(summary.work.p95_us, 100_000);
        assert_eq!(summary.wait.median_us, 16_000);
        assert_eq!(summary.mutations, 5);
        assert_eq!(summary.restyled, 15);
    }

    #[test]
    fn a_short_run_still_summarizes_what_it_measured() {
        let mut log = TimingLog::new(4);
        log.push(frame(0, [0, 5_000, 0, 0], [0, 0], 0));
        assert_eq!(log.summary().frames, 1);
        assert_eq!(log.summary().work.median_us, 5_000);
    }

    #[test]
    fn the_json_receipt_carries_every_frame_and_the_summary() {
        let mut log = TimingLog::new(0);
        log.push(frame(0, [10, 20, 30, 40], [50, 60], 5));
        let json = log.to_json(&[("address", json_string("file:///a\\b.html"))]);
        assert!(json.contains("\"address\": \"file:///a\\\\b.html\""));
        assert!(json.contains("\"work_us\":100"));
        assert!(json.contains("\"wait_us\":110"));
        assert!(json.contains("\"total_us\":215"));
        assert!(json.contains("\"work_median_us\": 100"));
    }
}

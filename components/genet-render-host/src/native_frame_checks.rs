use super::*;

impl RenderCore {
    /// A software adapter may compile its shaders on the CPU during the first
    /// submission. Only the first blocking raster on this core gets that time.
    pub(crate) fn take_blocking_raster_timeout(&self) -> Duration {
        let started = &self.native_frames.blocking_raster_started;
        let adapter = &self.renderer.wgpu_device.core.adapter;
        if started.swap(true, std::sync::atomic::Ordering::Relaxed)
            || adapter.get_info().device_type != wgpu::DeviceType::Cpu
        {
            return PATIENCE;
        }
        let seconds = std::env::var("GENET_SOFTWARE_RASTER_STARTUP_SECS")
            .ok()
            .and_then(|value| value.parse::<u32>().ok())
            .filter(|seconds| *seconds > 0)
            .unwrap_or(30);
        Duration::from_secs(u64::from(seconds))
    }
}

impl Qualification {
    pub(super) fn check_live(&self) -> Result<Arc<RenderCore>, RasterizeFailure> {
        if let Some(loss) = &self
            .admission
            .lock()
            .expect("native admission poisoned")
            .loss
        {
            return Err(RasterizeFailure::DeviceLost(loss.clone()));
        }
        let core = self
            .core
            .upgrade()
            .ok_or_else(|| unavailable("native frame Core retired"))?;
        if let Some(loss) = core.device_failure() {
            return Err(RasterizeFailure::DeviceLost(loss));
        }
        Ok(core)
    }

    /// The app's own part, drawing the frame, doesn't count.
    pub(super) fn is_late(&self) -> bool {
        self.sealed.is_some_and(|at| at.elapsed() >= self.patience)
    }

    pub(super) fn unfinished(&self) -> String {
        let now = Instant::now();
        format!(
            "admission={:?}, seal={:?}, worker={:?}, last scopes/backlog={}, {}",
            now.duration_since(self.admitted),
            self.sealed.map(|at| now.duration_since(at)),
            self.worker_started.map(|at| now.duration_since(at)),
            self.last_observation
                .map_or_else(|| "unknown".to_string(), |value| format!("{value:?}")),
            self.progress.describe(now),
        )
    }
}

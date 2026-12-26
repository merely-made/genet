use super::*;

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

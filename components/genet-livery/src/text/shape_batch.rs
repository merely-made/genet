use super::cache::ShapeKey;
use super::prepared::PreparedInlineGroup;
use super::shape_input::ShapeInput;
use super::shaped::ShapedText;
use super::stats::add_elapsed;
use super::*;

impl TextSystem {
    pub(crate) fn shape_groups(&mut self, groups: &[Arc<PreparedInlineGroup>]) {
        let inputs = groups.iter().map(|group| group.input()).collect();
        let shaped = self.shape_inputs(inputs);
        for (group, shaped) in groups.iter().zip(shaped) {
            group.hold_shaped(shaped);
        }
        self.shaping_stats.batches = self.shaping_stats.batches.saturating_add(1);
    }

    pub(super) fn shaped_group(&mut self, group: &PreparedInlineGroup) -> Arc<ShapedText> {
        group.shaped().unwrap_or_else(|| {
            let shaped = self.shaped_text(group.input());
            group.hold_shaped(Arc::clone(&shaped));
            shaped
        })
    }

    pub(super) fn shaped_text(&mut self, input: Arc<ShapeInput>) -> Arc<ShapedText> {
        self.shape_inputs(vec![input])
            .pop()
            .expect("one shaped text for each input")
    }

    pub(super) fn now(&self) -> Option<std::time::Instant> {
        self.shaping_options
            .record_timings
            .then(std::time::Instant::now)
    }

    fn shape_inputs(&mut self, inputs: Vec<Arc<ShapeInput>>) -> Vec<Arc<ShapedText>> {
        let start = self.now();
        let keys = inputs
            .into_iter()
            .map(|input| ShapeKey::new(input, &self.key_seed))
            .collect::<Vec<_>>();
        add_elapsed(&mut self.shaping_stats.key_materialize_ns, start);

        let start = self.now();
        let mut shaped = HashMap::new();
        let mut missing = HashSet::new();
        let mut misses = Vec::new();
        for key in &keys {
            if shaped.contains_key(key) || missing.contains(key) {
                continue;
            }
            if let Some(known) = self.cache.get(key) {
                shaped.insert(key, known);
            } else {
                missing.insert(key);
                misses.push(key.clone());
            }
        }
        let hits = shaped.len() as u64;
        let results = self.run(&misses);
        let count = misses.len() as u64;
        let stats = &mut self.shaping_stats;
        stats.cache_hits = stats.cache_hits.saturating_add(hits);
        stats.cache_misses = stats.cache_misses.saturating_add(count);
        stats.layout_builds = stats.layout_builds.saturating_add(count);
        self.shape_count = self.shape_count.saturating_add(count);
        for (key, (result, task_ns)) in misses.iter().zip(results) {
            let result = Arc::new(result);
            self.shaping_stats.worker_task_ns =
                self.shaping_stats.worker_task_ns.saturating_add(task_ns);
            self.cache.insert(
                key.clone(),
                Arc::clone(&result),
                self.shaping_options.retained_entries,
                self.shaping_options.retained_text_bytes,
                self.shaping_options.retained_layout_bytes,
            );
            shaped.insert(key, result);
        }
        let shaped = keys.iter().map(|key| Arc::clone(&shaped[key])).collect();
        add_elapsed(&mut self.shaping_stats.shape_wall_ns, start);
        shaped
    }

    fn run(&mut self, keys: &[ShapeKey]) -> Vec<(ShapedText, u64)> {
        #[cfg(all(feature = "parallel-text", not(target_arch = "wasm32")))]
        if self.parallel.admits(keys, self.shaping_options) {
            return self.run_in_parallel(keys);
        }
        keys.iter()
            .map(|key| {
                let start = self.now();
                let shaped = self.worker.shape(key.input());
                (shaped, stats::elapsed_ns(start))
            })
            .collect()
    }

    #[cfg(all(feature = "parallel-text", not(target_arch = "wasm32")))]
    fn run_in_parallel(&mut self, keys: &[ShapeKey]) -> Vec<(ShapedText, u64)> {
        let timing = self.shaping_options.record_timings;
        let shaped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.parallel.shape(keys, &self.worker.fonts, timing)
        }));
        let shaped = shaped.unwrap_or_else(|panic| {
            self.parallel.clear();
            std::panic::resume_unwind(panic)
        });
        let stats = &mut self.shaping_stats;
        stats.parallel_batches = stats.parallel_batches.saturating_add(1);
        stats.parallel_jobs = stats.parallel_jobs.saturating_add(keys.len() as u64);
        shaped
    }
}

#[cfg(test)]
mod tests;

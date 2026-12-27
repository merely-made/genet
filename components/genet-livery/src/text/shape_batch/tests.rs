use std::sync::Arc;

use genet_scripted_dom::ScriptedDom;

use super::super::sample::Sample;
use super::*;
use crate::{Device, LiveryDocument, StyleSet};

fn document(html: &str) -> LiveryDocument<ScriptedDom> {
    LiveryDocument::new(
        ScriptedDom::from_serialized_document(html),
        StyleSet::cambium(&["body { width: 30ch; }"]),
        Device::screen(640.0, 480.0),
    )
}

fn input(text: &str) -> Arc<ShapeInput> {
    Arc::new(Sample::new("", &[], text).shape_input())
}

fn system(retained_entries: usize) -> TextSystem {
    let mut system = TextSystem::new();
    system.set_shaping_options(TextShapingOptions {
        retained_entries,
        ..system.shaping_options()
    });
    system
}

#[test]
fn shaping_stats_count_builds_separately_from_formats() {
    let mut document = document("<html><body><p>Plain text fixture</p></body></html>");
    document.frame(640, 480).expect("initial frame");
    let stats = document.text_system().shaping_stats();
    let pool = (
        stats.parallel_batches,
        stats.parallel_jobs,
        stats.worker_scratch_slots,
    );
    assert_eq!(pool, (0, 0, 0));
    assert!(stats.format_requests > 0);
    assert!(stats.metric_layout_builds > 0);
    assert_eq!(
        stats.layout_builds,
        stats.cache_misses + stats.metric_layout_builds
    );
    document.frame(640, 480).expect("cached frame");
    assert_eq!(document.text_system().shaping_stats(), stats);
}

#[test]
fn timings_are_recorded_only_on_request() {
    for record_timings in [false, true] {
        let mut document = document("<html><body><p>Several timed words.</p></body></html>");
        document.set_text_shaping_options(TextShapingOptions {
            record_timings,
            ..Default::default()
        });
        document.frame(640, 480).expect("initial frame");
        let stats = document.text_system().shaping_stats();
        assert!(stats.cache_misses > 0);
        for timing in [
            stats.collect_ns,
            stats.worker_task_ns,
            stats.key_materialize_ns,
            stats.shape_wall_ns,
            stats.place_ns,
        ] {
            assert_eq!(timing > 0, record_timings, "{stats:?}");
        }
    }
}

#[test]
fn options_survive_a_font_resource_rebuild() {
    let mut document = document("<html><body>test</body></html>");
    let options = TextShapingOptions {
        retained_entries: 7,
        retained_text_bytes: 256,
        retained_layout_bytes: 4096,
        parallel_min_groups: 3,
        parallel_min_text_bytes: 100,
        record_timings: true,
    };
    document.set_text_shaping_options(options);
    document.install_font("resource", vec![1]);
    assert_eq!(document.text_system().shaping_options(), options);
}

#[test]
fn a_new_font_forgets_every_shaped_text() {
    let bytes = include_bytes!("../../../../../tests/fixtures/wpt/tests/fonts/Ahem.ttf").to_vec();
    let mut system = system(8);
    let shaped_again = |system: &mut TextSystem| {
        let before = system.shaping_stats().cache_misses;
        system.shaped_text(input("text"));
        system.shaping_stats().cache_misses > before
    };
    assert!(shaped_again(&mut system));
    assert!(!shaped_again(&mut system));
    system.register_font_bytes(bytes.clone());
    assert!(shaped_again(&mut system));
    assert!(
        system
            .register_generic_font_bytes(vec![0], "serif")
            .is_err()
    );
    assert!(!shaped_again(&mut system));
    system
        .register_generic_font_bytes(bytes.clone(), "sans-serif")
        .expect("a valid font");
    assert!(shaped_again(&mut system));
    system.register_font_face_bytes(bytes, "Fixture", Default::default());
    assert!(shaped_again(&mut system));
}

#[test]
fn a_batch_shapes_equal_inputs_once_and_keeps_their_order() {
    for retained in [0, 1] {
        let mut system = system(retained);
        let inputs = ["first", "second", "first"].map(input);
        let shaped = system.shape_inputs(inputs.to_vec());
        assert_eq!(system.shaping_stats().cache_misses, 2);
        assert_eq!(system.cache.len(), retained);
        assert!(Arc::ptr_eq(&shaped[0], &shaped[2]));
        assert_eq!(Arc::strong_count(&shaped[0]), 2, "the cache let it go");
        let ends = shaped
            .iter()
            .map(|shaped| shaped.clusters.last().expect("a cluster").text_range().end);
        assert_eq!(ends.collect::<Vec<_>>(), [5, 6, 5]);
    }
}

#[test]
fn a_cached_text_is_not_shaped_again() {
    let mut system = system(8);
    let first = system.shaped_text(input("text"));
    let again = system.shape_inputs(vec![input("text"), input("other")]);
    assert!(Arc::ptr_eq(&first, &again[0]));
    let stats = system.shaping_stats();
    assert_eq!((stats.cache_hits, stats.cache_misses), (1, 2));
}

#[cfg(all(feature = "parallel-text", not(target_arch = "wasm32")))]
mod parallel {
    use std::sync::Barrier;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    fn pool() -> Option<Arc<rayon::ThreadPool>> {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(2).build();
        Some(Arc::new(pool.expect("a pool of two threads")))
    }

    #[test]
    fn work_goes_to_the_pool_only_above_both_limits() {
        let mut system = TextSystem::new();
        let options = TextShapingOptions {
            parallel_min_groups: 2,
            parallel_min_text_bytes: 0,
            ..Default::default()
        };
        let keys = ["one", "two"].map(|text| ShapeKey::new(input(text), &system.key_seed));
        assert!(!system.parallel.admits(&keys, options), "without a pool");
        system.set_shaping_pool(pool());
        assert!(system.parallel.admits(&keys, options));
        assert!(!system.parallel.admits(&keys[..1], options));
        let more_groups = TextShapingOptions {
            parallel_min_groups: 3,
            ..options
        };
        let more_bytes = TextShapingOptions {
            parallel_min_text_bytes: usize::MAX,
            ..options
        };
        assert!(!system.parallel.admits(&keys, more_groups));
        assert!(!system.parallel.admits(&keys, more_bytes));
        system.set_shaping_pool(None);
        assert!(!system.parallel.admits(&keys, options));
    }

    #[test]
    fn a_panicking_worker_leaves_nothing_behind() {
        fn assert_send<T: Send>() {}
        assert_send::<ShapeKey>();
        assert_send::<ShapedText>();
        let mut system = system(0);
        let options = TextShapingOptions {
            parallel_min_groups: 2,
            parallel_min_text_bytes: 0,
            ..system.shaping_options()
        };
        system.set_shaping_options(options);
        system.set_shaping_pool(pool());
        let inputs = ["one", "two"].map(input).to_vec();
        let calls = Arc::new(AtomicUsize::new(0));
        let barrier = Barrier::new(2);
        system.parallel.hook = Some({
            let calls = Arc::clone(&calls);
            Arc::new(move |_| {
                calls.fetch_add(1, Ordering::SeqCst);
                barrier.wait();
            })
        });
        let shaped = system.shape_inputs(inputs.clone());
        assert_eq!((shaped.len(), calls.load(Ordering::SeqCst)), (2, 2));
        assert_eq!(system.parallel.scratch_len(), 2);
        system.set_shaping_options(TextShapingOptions {
            retained_entries: 10,
            ..options
        });
        system.parallel.hook = Some(Arc::new(|index| assert_ne!(index, 0, "test panic")));
        let before = system.shaping_stats();
        let panic =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| system.shape_inputs(inputs)));
        assert!(panic.is_err());
        let expected = TextShapingStats {
            worker_scratch_slots: 0,
            ..before
        };
        assert_eq!(system.shaping_stats(), expected);
        assert_eq!((system.cache.len(), system.parallel.scratch_len()), (0, 0));
    }
}

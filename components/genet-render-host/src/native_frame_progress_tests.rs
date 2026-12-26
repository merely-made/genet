use super::*;

#[test]
#[ignore = "actual GPU; execute the serialized native frame gate"]
fn qualified_frame_can_be_collected_and_published_late() {
    let core = core();
    let frame = core.try_begin_native_frame().unwrap();
    let (staging, _) = draw(&frame, &scene());
    let mut pending = frame.seal(staging);
    let mut completion = pending
        .completed
        .take()
        .unwrap()
        .recv_timeout(Duration::from_secs(6))
        .unwrap();
    assert!(completion.result.is_ok());
    completion.qualification.as_mut().unwrap().patience = Duration::ZERO;
    let (sender, receiver) = mpsc::channel();
    assert!(sender.send(completion).is_ok());
    pending.completed = Some(receiver);
    let mut accepted = pending.poll().expect("completed frame").unwrap();
    accepted.qualification.as_mut().unwrap().patience = Duration::ZERO;
    let texture = accepted.publish(|texture| texture).unwrap();
    assert!(!pixels(&core, &texture).is_blank());
    core.close_native_frames().unwrap();
}

/// A frame that is late at once, and that the GPU is through with when the sender says so or goes.
fn late_frame(core: &Arc<RenderCore>) -> (mpsc::Sender<()>, NativeFrameSubmission) {
    let mut frame = core.try_begin_native_frame().unwrap();
    let (through, asked) = mpsc::channel::<()>();
    let qualification = frame.qualification.as_mut().unwrap();
    qualification.patience = Duration::ZERO;
    qualification
        .scopes
        .push(Box::pin(std::future::poll_fn(move |_| {
            match asked.try_recv() {
                Err(mpsc::TryRecvError::Empty) => Poll::Pending,
                _ => Poll::Ready(None),
            }
        })));
    (through, frame)
}

#[test]
#[ignore = "actual GPU; execute the serialized native frame gate"]
fn a_late_frame_is_waited_for_and_shown() {
    let core = core();
    let (through, frame) = late_frame(&core);
    let staging = draw(&frame, &scene());
    let mut pending = frame.seal(staging);
    let until = Instant::now() + Duration::from_millis(200);
    while Instant::now() < until {
        assert!(pending.poll().is_none(), "nothing is known of it yet");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(matches!(
        core.try_begin_native_frame(),
        Err(NativeFrameStartError::Busy)
    ));
    through.send(()).unwrap();
    let (texture, _) = collect(&mut pending).unwrap().publish(|it| it).unwrap();
    assert!(!pixels(&core, &texture).is_blank());
    drop(begin_after_retirement(&core));
}

#[test]
#[ignore = "actual GPU; execute the serialized native frame gate"]
fn a_lost_device_or_a_closing_core_ends_the_wait_for_a_late_frame() {
    let first = core();
    let (_through, frame) = late_frame(&first);
    let mut pending = frame.seal(());
    actual_loss(&first);
    assert!(matches!(
        collect(&mut pending),
        Err(RasterizeFailure::DeviceLost(_))
    ));
    let second = core();
    let (_through, frame) = late_frame(&second);
    let mut pending = frame.seal(());
    second.close_native_frames().unwrap();
    assert!(matches!(
        collect(&mut pending),
        Err(RasterizeFailure::ProviderError(_))
    ));
}

#[test]
#[ignore = "actual GPU; execute the serialized native frame gate"]
fn what_a_refused_raster_left_behind_does_not_hold_back_the_next_frame() {
    let core = core();
    let (_, view) = core.scene_target(64, 64);
    let clear = ColorLoad::Clear(wgpu::Color::TRANSPARENT);
    core.renderer
        .render_vello_scaled_for_checked(9, &scene(), &view, clear, 1.)
        .unwrap();
    assert!(core.renderer.vello_curve_quality_status().unwrap().0 > 0);
    assert!(matches!(
        core.try_begin_native_frame(),
        Err(NativeFrameStartError::Busy)
    ));
    drop(begin_after_retirement(&core));
}

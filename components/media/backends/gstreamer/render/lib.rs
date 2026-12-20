use servo_media_player::{PlayerError, video};

pub trait Render {
    fn is_gl(&self) -> bool;

    fn build_frame(&self, sample: gstreamer::Sample) -> Option<video::VideoFrame>;

    fn build_video_sink(
        &self,
        appsink: &gstreamer::Element,
        pipeline: &gstreamer::Element,
    ) -> Result<(), PlayerError>;
}

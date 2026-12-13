pub mod render;
pub mod scaffold;

pub use render::{preview_video, run_render, run_verify};
pub use scaffold::{VideoConfig, VideoTemplate, run_new};

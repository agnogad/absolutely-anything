pub mod cdp;
pub mod env;
pub mod scaffold;
pub mod serve;

pub use cdp::{DetailMode, discover_chrome, run_verify};
pub use env::run_env_stdio;
pub use scaffold::{GameStyle, GameTemplate, run_new};
pub use serve::{serve_game, spawn_ephemeral_server};

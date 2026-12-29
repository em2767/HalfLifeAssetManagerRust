//! HLAM filesystem and configuration discovery (no Rune dependency).
//!
//! Mirrors legacy `FileSystem`, `FileSystemConstants`, `Tokenizers`, `LiblistReader`,
//! `GameConfigurationsSettings`, game-configuration autodetection, plus a KeyValues VDF parser.

#![forbid(unsafe_code)]

pub mod autodetect;
pub mod fs_constants;
pub mod gameconfig;
pub mod liblist;
pub mod search;
pub mod tokenizer;
pub mod vdf;

pub use fs_constants::{
    DEFAULT_STEAM_LANGUAGE, GAME_ASSET_DIRECTORIES, STEAM_LANGUAGES,
    STEAM_PIPE_DIRECTORY_EXTENSIONS, is_file_in_game_assets_directory,
};
pub use gameconfig::{
    GameConfiguration, GameConfigurations, detect_steam_mod_install_path, sanitize_path,
};
pub use search::FileSystem;
pub use tokenizer::Tokenizer;
pub use vdf::{VdfValue, parse_library_folders, parse_vdf};

//! Timeline audio wiring: creates the audio engine, loads sequence event sounds from the game
//! paths and triggers sequence events while the animation plays.

use std::path::{Path, PathBuf};

use hlam_app::{AppSettings, AppState, AssetDocument, AssetId};
use hlam_assets::audio::{
    AudioEngine, AudioSettings, CpalBackend, DecodedSound, SequenceAudioTracker, TriggeredAudio,
    decode_audio_file,
};
use hlam_core::editable::StudioSequenceEvent;
use hlam_fs::{FileSystem, GameConfigurations};

/// Decoded sound loaded for one sequence event, identified by event id and options string.
#[derive(Clone, Debug)]
pub struct LoadedSound {
    pub event_id: i32,
    pub options: String,
    pub sound: DecodedSound,
}

pub fn audio_settings(settings: &AppSettings) -> AudioSettings {
    AudioSettings {
        enabled: settings.enable_audio_playback,
        play_sounds: settings.play_sounds,
        muted: false,
        volume: 1.0,
        framerate_affects_pitch: settings.framerate_affects_pitch,
    }
}

fn has_audio_extension(options: &str) -> bool {
    let lower = options.to_ascii_lowercase();
    lower.ends_with(".wav") || lower.ends_with(".mp3")
}

/// Resolves an event options string to a sound file through the game configuration search paths
/// (`sound/<options>.wav` or `.mp3`, or `<options>` when it already has an audio extension).
pub fn resolve_event_sound_path(
    configs: &GameConfigurations,
    asset_path: &Path,
    options: &str,
) -> Option<PathBuf> {
    let options = options.trim();
    if options.is_empty() {
        return None;
    }
    let asset = asset_path.to_string_lossy().replace('\\', "/");
    let mut fs = FileSystem::new();
    configs.initialize_file_system(&mut fs, &asset);
    let base = if options.to_ascii_lowercase().starts_with("sound/") {
        options.to_string()
    } else {
        format!("sound/{options}")
    };
    let candidates = if has_audio_extension(options) {
        vec![base]
    } else {
        vec![format!("{base}.wav"), format!("{base}.mp3")]
    };
    for candidate in candidates {
        let found = fs.get_absolute_path(&candidate);
        if !found.is_empty() {
            return Some(PathBuf::from(found));
        }
    }
    None
}

/// Unique `(event_id, options)` sound events from all sequences whose id is in `sound_ids`.
pub fn sound_event_pairs(asset: &AssetDocument, sound_ids: &[i32]) -> Vec<(i32, String)> {
    let mut pairs: Vec<(i32, String)> = Vec::new();
    for sequence in &asset.editable.sequences {
        for event in &sequence.events {
            if !sound_ids.contains(&event.event_id) || event.options.trim().is_empty() {
                continue;
            }
            let pair = (event.event_id, event.options.clone());
            if !pairs.contains(&pair) {
                pairs.push(pair);
            }
        }
    }
    pairs
}

/// Decodes each sound event from the game paths. Events without a sound file are skipped.
pub fn load_event_sounds<'a>(
    configs: &GameConfigurations,
    asset_path: &Path,
    events: impl Iterator<Item = &'a StudioSequenceEvent>,
    sound_ids: &[i32],
) -> Vec<LoadedSound> {
    let mut loaded = Vec::new();
    for event in events {
        if !sound_ids.contains(&event.event_id) || event.options.trim().is_empty() {
            continue;
        }
        if loaded.iter().any(|sound: &LoadedSound| {
            sound.event_id == event.event_id && sound.options == event.options
        }) {
            continue;
        }
        let Some(path) = resolve_event_sound_path(configs, asset_path, &event.options) else {
            continue;
        };
        if let Ok(sound) = decode_audio_file(&path) {
            loaded.push(LoadedSound {
                event_id: event.event_id,
                options: event.options.clone(),
                sound,
            });
        }
    }
    loaded
}

type SoundBankKey = (AssetId, Vec<i32>, Vec<(i32, String)>);

/// Audio engine plus the sequence tracker that feeds it from the UI poll.
pub struct ShellAudio {
    pub engine: AudioEngine,
    /// False while the placeholder dummy backend has not tried to open an output device yet.
    backend_initialized: bool,
    tracker: SequenceAudioTracker,
    asset: Option<AssetId>,
    loaded_key: Option<SoundBankKey>,
}

impl Default for ShellAudio {
    fn default() -> Self {
        Self::new()
    }
}

impl ShellAudio {
    /// Starts with the dummy backend and opens the real cpal output device lazily when a sound is
    /// first played. Creating cpal streams from several threads (for example parallel tests or
    /// headless runs without an audio endpoint) can crash inside WASAPI's process-wide COM
    /// enumerator, so startup must not touch the audio device.
    pub fn new() -> Self {
        Self {
            engine: AudioEngine::dummy(),
            backend_initialized: false,
            tracker: SequenceAudioTracker::default(),
            asset: None,
            loaded_key: None,
        }
    }

    /// Creates the state around a caller-provided engine (tests).
    #[cfg(test)]
    pub fn with_engine(engine: AudioEngine) -> Self {
        Self {
            engine,
            backend_initialized: true,
            tracker: SequenceAudioTracker::default(),
            asset: None,
            loaded_key: None,
        }
    }

    /// Replaces the placeholder dummy engine with the real cpal backend on first playback.
    fn ensure_backend(&mut self, settings: &AudioSettings) {
        if self.backend_initialized {
            return;
        }
        self.backend_initialized = true;
        if let Ok(backend) = CpalBackend::try_new() {
            self.engine = AudioEngine::new(backend);
            self.engine.update_settings(settings.clone());
            self.loaded_key = None;
        }
    }

    fn sync_bank(&mut self, app: &AppState, asset: &AssetDocument) {
        let sound_ids = &app.settings.sound_event_ids;
        let pairs = sound_event_pairs(asset, sound_ids);
        let key = (asset.id, sound_ids.clone(), pairs);
        if self.loaded_key.as_ref() == Some(&key) {
            return;
        }
        self.engine.backend_mut().clear_sounds();
        let events = asset
            .editable
            .sequences
            .iter()
            .flat_map(|sequence| sequence.events.iter());
        let loaded = load_event_sounds(&app.game_configurations, &asset.path, events, sound_ids);
        for sound in loaded {
            self.engine
                .backend_mut()
                .register_sound(sound.event_id, &sound.options, &sound.sound);
        }
        self.loaded_key = Some(key);
    }

    /// Applies the Options audio settings and sends the sequence events crossed by the active
    /// animation to the audio engine. Call once per UI poll before advancing the frame.
    pub fn drive(&mut self, app: &AppState) {
        let settings = audio_settings(&app.settings);
        if *self.engine.settings() != settings {
            self.engine.update_settings(settings.clone());
        }
        let Some(asset) = app.active_asset() else {
            self.tracker.reset();
            self.asset = None;
            return;
        };
        if self.asset != Some(asset.id) {
            self.asset = Some(asset.id);
            self.tracker.reset();
        }
        let Some(sequence) = asset
            .editable
            .sequences
            .get(usize::try_from(asset.entity.sequence).unwrap_or(usize::MAX))
        else {
            self.tracker.reset();
            return;
        };
        let playing = asset.entity.play_sequence && !asset.pose_skeleton;
        if !playing {
            self.tracker.reset();
            return;
        }
        let triggers = self.tracker.update(
            asset.entity.sequence,
            sequence,
            asset.entity.frame,
            asset.entity.looping,
        );
        if triggers.is_empty() || !self.engine.audible() {
            return;
        }
        // Opening an audio device must only happen when a triggered event can actually play a
        // configured sound: initializing WASAPI for models whose events have no sound file can
        // crash in headless/CI sessions and is pointless in the UI as well.
        if !self.backend_initialized {
            let sound_ids = &app.settings.sound_event_ids;
            let has_playable_sound = triggers.iter().any(|trigger| {
                sound_ids.contains(&trigger.event.event_id)
                    && !trigger.event.options.trim().is_empty()
                    && resolve_event_sound_path(
                        &app.game_configurations,
                        &asset.path,
                        &trigger.event.options,
                    )
                    .is_some()
            });
            if !has_playable_sound {
                return;
            }
        }
        self.ensure_backend(&settings);
        self.sync_bank(app, asset);
        let rate = sequence.fps * asset.entity.frame_rate;
        let framerate_scale = if rate > 0.0 { rate / 30.0 } else { 1.0 };
        for trigger in triggers {
            self.engine.play_triggered(
                &TriggeredAudio {
                    event: trigger.event,
                    pitch: trigger.pitch,
                    volume: trigger.volume,
                },
                framerate_scale,
            );
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use hlam_fs::GameConfiguration;

    fn temp_root(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "hlam-audio-test-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn wav_bytes() -> Vec<u8> {
        let pcm: [i16; 8] = [0, 1000, -1000, 2000, 0, -2000, 500, -500];
        let data_len = (pcm.len() * 2) as u32;
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_len).to_le_bytes());
        wav.extend_from_slice(b"WAVE");
        wav.extend_from_slice(b"fmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&8000u32.to_le_bytes());
        wav.extend_from_slice(&16000u32.to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_len.to_le_bytes());
        for sample in pcm {
            wav.extend_from_slice(&sample.to_le_bytes());
        }
        wav
    }

    fn event(frame: i32, event_id: i32, options: &str) -> StudioSequenceEvent {
        StudioSequenceEvent {
            frame,
            event_id,
            type_: 0,
            options: options.to_string(),
        }
    }

    #[test]
    fn loads_event_sounds_from_game_search_paths() {
        let root = temp_root("paths");
        let root_s = root.to_string_lossy().replace('\\', "/");
        let valve = format!("{root_s}/valve");
        let cstrike = format!("{root_s}/cstrike");
        std::fs::create_dir_all(format!("{valve}/sound")).unwrap();
        std::fs::create_dir_all(format!("{cstrike}/sound/ambient")).unwrap();
        std::fs::create_dir_all(format!("{cstrike}/models")).unwrap();
        std::fs::write(format!("{valve}/sound/base_only.wav"), wav_bytes()).unwrap();
        std::fs::write(format!("{cstrike}/sound/ambient/drip.wav"), wav_bytes()).unwrap();

        let mut configs = GameConfigurations::new();
        configs.add_configuration(GameConfiguration {
            id: "valve".into(),
            name: "Half-Life".into(),
            game_executable: String::new(),
            base_game_directory: valve.clone(),
            mod_directory: String::new(),
        });
        configs.add_configuration(GameConfiguration {
            id: "cstrike".into(),
            name: "Counter-Strike".into(),
            game_executable: String::new(),
            base_game_directory: valve.clone(),
            mod_directory: cstrike.clone(),
        });
        assert!(configs.set_default_configuration(Some("valve")));

        let asset_path = PathBuf::from(format!("{cstrike}/models/test.mdl"));
        let events = [
            event(0, 1004, "base_only"),
            event(2, 5004, "ambient/drip"),
            event(3, 1004, "missing_sound"),
            event(4, 9999, "ambient/drip"),
            event(5, 1004, "base_only"),
        ];
        let loaded = load_event_sounds(&configs, &asset_path, events.iter(), &[1004, 5004]);
        assert_eq!(loaded.len(), 2);
        assert_eq!(
            (loaded[0].event_id, loaded[0].options.as_str()),
            (1004, "base_only")
        );
        assert_eq!(loaded[0].sound.sample_rate, 8000);
        assert_eq!(
            (loaded[1].event_id, loaded[1].options.as_str()),
            (5004, "ambient/drip")
        );

        // Options already under sound/ resolve too.
        let path = resolve_event_sound_path(&configs, &asset_path, "sound/ambient/drip.wav");
        assert!(path.is_some());
        assert!(resolve_event_sound_path(&configs, &asset_path, "missing").is_none());
        assert!(resolve_event_sound_path(&configs, &asset_path, "  ").is_none());
        // No sound event ids means no sounds loaded.
        assert!(load_event_sounds(&configs, &asset_path, events.iter(), &[]).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn drive_without_playable_sound_keeps_dummy_backend() {
        let mut app = AppState::new();
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/models/basic/basic.mdl");
        let id = app.open_file(&path).unwrap();
        app.set_active(Some(id));
        let mut audio = ShellAudio::new();
        for _ in 0..20 {
            audio.drive(&app);
            app.tick(1.0 / 30.0);
        }
        assert!(
            !audio.backend_initialized,
            "events without a resolvable sound file must not open the audio device"
        );
    }
}

//! Sequence-event audio (T6.10): event scheduler, pitch/volume/mute, symphonia decoding and a
//! cpal output backend with a deterministic dummy backend for tests and headless runs.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::{Arc, Mutex};

use hlam_core::editable::{StudioSequence, StudioSequenceEvent};
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AudioError {
    #[error("no default audio output device")]
    NoOutputDevice,
    #[error("unsupported audio output configuration: {0}")]
    UnsupportedFormat(String),
    #[error("audio device error: {0}")]
    Device(String),
    #[error("audio file has no track")]
    NoTrack,
    #[error("failed to decode audio: {0}")]
    Decode(String),
    #[error("audio engine is unavailable: {0}")]
    Unavailable(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct SoundRequest {
    pub event_id: i32,
    pub options: String,
    pub pitch: f32,
    pub volume: f32,
}

pub trait AudioBackend {
    fn play(&mut self, request: SoundRequest);
    fn stop_all(&mut self);
    fn set_volume(&mut self, volume: f32);
    fn set_muted(&mut self, muted: bool);
    fn backend_name(&self) -> &'static str;
    /// Registers a decoded sound for an event id and its options string. Backends that do not
    /// keep a sound bank can ignore this.
    fn register_sound(&mut self, _event_id: i32, _options: &str, _sound: &DecodedSound) {}
    /// Drops every registered sound.
    fn clear_sounds(&mut self) {}
}

/// Deterministic backend used by tests and headless flows.
#[derive(Clone, Debug)]
pub struct DummyBackend {
    pub played: Vec<SoundRequest>,
    pub stop_all_count: usize,
    volume: f32,
    muted: bool,
}

impl Default for DummyBackend {
    fn default() -> Self {
        Self {
            played: Vec::new(),
            stop_all_count: 0,
            volume: 1.0,
            muted: false,
        }
    }
}

impl AudioBackend for DummyBackend {
    fn play(&mut self, mut request: SoundRequest) {
        if self.muted {
            return;
        }
        request.volume = (request.volume * self.volume).clamp(0.0, 1.0);
        if request.volume <= 0.0 {
            return;
        }
        self.played.push(request);
    }

    fn stop_all(&mut self) {
        self.stop_all_count += 1;
    }

    fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
    }

    fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        if muted {
            self.played.clear();
        }
    }

    fn backend_name(&self) -> &'static str {
        "dummy"
    }
}

/// Decoded PCM samples, interleaved as f32.
#[derive(Clone, Debug, PartialEq)]
pub struct DecodedSound {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
    pub channels: u16,
}

impl DecodedSound {
    pub fn mono(&self) -> Vec<f32> {
        if self.channels <= 1 {
            return self.samples.clone();
        }
        let channels = usize::from(self.channels);
        self.samples
            .chunks(channels)
            .map(|frame| frame.iter().sum::<f32>() / channels as f32)
            .collect()
    }
}

/// Decodes WAV/MP3 (and other symphonia-enabled formats) from memory.
pub fn decode_audio_from_bytes(
    bytes: Vec<u8>,
    hint_extension: Option<&str>,
) -> Result<DecodedSound, AudioError> {
    let cursor = Cursor::new(bytes);
    let stream = MediaSourceStream::new(Box::new(cursor), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = hint_extension {
        hint.with_extension(ext);
    }
    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            stream,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|err| AudioError::Decode(err.to_string()))?;
    let mut format = probed.format;
    let track = format.default_track().ok_or(AudioError::NoTrack)?;
    let track_id = track.id;
    let sample_rate = track.codec_params.sample_rate.unwrap_or(44_100);
    let channels = track
        .codec_params
        .channels
        .map(|c| c.count() as u16)
        .unwrap_or(2)
        .max(1);
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|err| AudioError::Decode(err.to_string()))?;
    let mut samples = Vec::new();
    loop {
        let packet = match format.next_packet() {
            Ok(packet) => packet,
            Err(SymphoniaError::IoError(err))
                if err.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(SymphoniaError::ResetRequired) => break,
            Err(err) => return Err(AudioError::Decode(err.to_string())),
        };
        if packet.track_id() != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(decoded) => {
                let spec = *decoded.spec();
                let capacity = decoded.capacity() as u64;
                let mut buffer = symphonia::core::audio::SampleBuffer::<f32>::new(capacity, spec);
                buffer.copy_interleaved_ref(decoded);
                samples.extend_from_slice(buffer.samples());
            }
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(SymphoniaError::IoError(err))
                if err.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(err) => return Err(AudioError::Decode(err.to_string())),
        }
    }
    Ok(DecodedSound {
        samples,
        sample_rate,
        channels,
    })
}

pub fn decode_audio_file(path: &std::path::Path) -> Result<DecodedSound, AudioError> {
    let bytes = std::fs::read(path)
        .map_err(|err| AudioError::Decode(format!("{}: {err}", path.display())))?;
    let ext = path.extension().and_then(|e| e.to_str());
    decode_audio_from_bytes(bytes, ext)
}

#[derive(Clone, Debug)]
struct CpalState {
    voices: Vec<Voice>,
    volume: f32,
    muted: bool,
}

#[derive(Clone, Debug)]
struct Voice {
    samples: Arc<Vec<f32>>,
    position: f64,
    pitch: f64,
    volume: f32,
}

fn mix_frame(state: &mut CpalState) -> f32 {
    if state.muted {
        return 0.0;
    }
    let mut mix = 0.0f32;
    for voice in &mut state.voices {
        let index = voice.position.floor() as usize;
        let frac = (voice.position - index as f64) as f32;
        let a = voice.samples.get(index).copied().unwrap_or(0.0);
        let b = voice.samples.get(index + 1).copied().unwrap_or(a);
        let sample = a + (b - a) * frac;
        mix += sample * voice.volume;
        voice.position += voice.pitch;
    }
    state
        .voices
        .retain(|voice| voice.position < voice.samples.len() as f64);
    (mix * state.volume).clamp(-1.0, 1.0)
}

/// Real audio output using the default cpal output device. Keeps the stream alive for the
/// lifetime of the backend; decoded sounds register by event id.
pub struct CpalBackend {
    _stream: cpal::Stream,
    state: Arc<Mutex<CpalState>>,
    bank: HashMap<(i32, String), Arc<Vec<f32>>>,
    sample_rate: u32,
}

impl CpalBackend {
    pub fn try_new() -> Result<Self, AudioError> {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or(AudioError::NoOutputDevice)?;
        let supported = device
            .default_output_config()
            .map_err(|err| AudioError::Device(err.to_string()))?;
        if supported.sample_format() != cpal::SampleFormat::F32 {
            return Err(AudioError::UnsupportedFormat(format!(
                "{:?}",
                supported.sample_format()
            )));
        }
        let config: cpal::StreamConfig = supported.into();
        let channels = usize::from(config.channels.max(1));
        let sample_rate = config.sample_rate.0;
        let state = Arc::new(Mutex::new(CpalState {
            voices: Vec::new(),
            volume: 1.0,
            muted: false,
        }));
        let callback_state = Arc::clone(&state);
        let stream = device
            .build_output_stream(
                &config,
                move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
                    let mut guard = match callback_state.lock() {
                        Ok(guard) => guard,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    for frame in data.chunks_mut(channels) {
                        let sample = mix_frame(&mut guard);
                        for value in frame {
                            *value = sample;
                        }
                    }
                },
                |_err| {},
                None,
            )
            .map_err(|err| AudioError::Device(err.to_string()))?;
        stream
            .play()
            .map_err(|err| AudioError::Device(err.to_string()))?;
        Ok(Self {
            _stream: stream,
            state,
            bank: HashMap::new(),
            sample_rate,
        })
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn active_voices(&self) -> usize {
        self.state
            .lock()
            .map(|state| state.voices.len())
            .unwrap_or(0)
    }
}

impl AudioBackend for CpalBackend {
    fn register_sound(&mut self, event_id: i32, options: &str, sound: &DecodedSound) {
        self.bank
            .insert((event_id, options.to_string()), Arc::new(sound.mono()));
    }

    fn clear_sounds(&mut self) {
        self.bank.clear();
    }

    fn play(&mut self, request: SoundRequest) {
        if let Some(samples) = self
            .bank
            .get(&(request.event_id, request.options.clone()))
            .cloned()
            && let Ok(mut state) = self.state.lock()
            && !state.muted
        {
            state.voices.push(Voice {
                samples,
                position: 0.0,
                pitch: f64::from(request.pitch.clamp(0.25, 4.0)),
                volume: request.volume.clamp(0.0, 1.0),
            });
        }
    }

    fn stop_all(&mut self) {
        if let Ok(mut state) = self.state.lock() {
            state.voices.clear();
        }
    }

    fn set_volume(&mut self, volume: f32) {
        if let Ok(mut state) = self.state.lock() {
            state.volume = volume.clamp(0.0, 1.0);
        }
    }

    fn set_muted(&mut self, muted: bool) {
        if let Ok(mut state) = self.state.lock() {
            state.muted = muted;
            if muted {
                state.voices.clear();
            }
        }
    }

    fn backend_name(&self) -> &'static str {
        "cpal"
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AudioSettings {
    pub enabled: bool,
    pub play_sounds: bool,
    pub muted: bool,
    pub volume: f32,
    pub framerate_affects_pitch: bool,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            play_sounds: true,
            muted: false,
            volume: 1.0,
            framerate_affects_pitch: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct TriggeredAudio {
    pub event: StudioSequenceEvent,
    pub pitch: f32,
    pub volume: f32,
}

/// Sequence-event scheduler driving the audio engine.
pub struct AudioEngine {
    backend: Box<dyn AudioBackend>,
    settings: AudioSettings,
}

impl AudioEngine {
    pub fn new(backend: impl AudioBackend + 'static) -> Self {
        let mut engine = Self {
            backend: Box::new(backend),
            settings: AudioSettings::default(),
        };
        engine.push_settings();
        engine
    }

    pub fn dummy() -> Self {
        Self::new(DummyBackend::default())
    }

    pub fn backend_name(&self) -> &'static str {
        self.backend.backend_name()
    }

    pub fn settings(&self) -> &AudioSettings {
        &self.settings
    }

    pub fn update_settings(&mut self, settings: AudioSettings) {
        self.settings = settings;
        self.push_settings();
    }

    fn push_settings(&mut self) {
        self.backend.set_volume(self.settings.volume);
        self.backend
            .set_muted(!self.settings.enabled || self.settings.muted);
    }

    pub fn audible(&self) -> bool {
        self.settings.enabled
            && self.settings.play_sounds
            && !self.settings.muted
            && self.settings.volume > 0.0
    }

    pub fn play_event(&mut self, event: &StudioSequenceEvent, framerate_scale: f32) {
        if !self.audible() {
            return;
        }
        let pitch = if self.settings.framerate_affects_pitch {
            framerate_scale.clamp(0.25, 4.0)
        } else {
            1.0
        };
        self.backend.play(SoundRequest {
            event_id: event.event_id,
            options: event.options.clone(),
            pitch,
            volume: 1.0,
        });
    }

    pub fn play_triggered(&mut self, triggered: &TriggeredAudio, framerate_scale: f32) {
        if !self.audible() {
            return;
        }
        let pitch = if self.settings.framerate_affects_pitch {
            (triggered.pitch * framerate_scale).clamp(0.25, 4.0)
        } else {
            1.0
        };
        self.backend.play(SoundRequest {
            event_id: triggered.event.event_id,
            options: triggered.event.options.clone(),
            pitch,
            volume: triggered.volume.clamp(0.0, 1.0),
        });
    }

    pub fn stop_all(&mut self) {
        self.backend.stop_all();
    }

    pub fn backend_mut(&mut self) -> &mut dyn AudioBackend {
        self.backend.as_mut()
    }

    pub fn into_backend(self) -> Box<dyn AudioBackend> {
        self.backend
    }
}

#[derive(Clone, Debug, Default)]
pub struct SequenceAudioTracker {
    sequence: Option<i32>,
    last_frame: f32,
}

#[derive(Clone, Debug)]
pub struct SequenceEventTrigger {
    pub event: StudioSequenceEvent,
    pub pitch: f32,
    pub volume: f32,
}

impl SequenceAudioTracker {
    pub fn reset(&mut self) {
        self.sequence = None;
        self.last_frame = 0.0;
    }

    pub fn current_sequence(&self) -> Option<i32> {
        self.sequence
    }

    pub fn last_frame(&self) -> f32 {
        self.last_frame
    }

    /// Observes the current sequence frame and returns events crossed since the previous call.
    pub fn update(
        &mut self,
        sequence_index: i32,
        sequence: &StudioSequence,
        frame: f32,
        looping: bool,
    ) -> Vec<SequenceEventTrigger> {
        let frame = frame.max(0.0);
        let mut triggers = Vec::new();
        let mut trigger_event = |event: &StudioSequenceEvent| {
            triggers.push(SequenceEventTrigger {
                event: event.clone(),
                pitch: 1.0,
                volume: 1.0,
            });
        };
        if self.sequence != Some(sequence_index) {
            self.sequence = Some(sequence_index);
            let whole = frame.floor() as i32;
            for event in &sequence.events {
                if event.frame == whole {
                    trigger_event(event);
                }
            }
            self.last_frame = frame;
            return triggers;
        }
        let prev = self.last_frame;
        if (frame - prev).abs() < f32::EPSILON {
            return triggers;
        }
        if frame > prev {
            for event in &sequence.events {
                let ef = event.frame as f32;
                if ef > prev && ef <= frame {
                    trigger_event(event);
                }
            }
        } else if looping && sequence.num_frames > 0 {
            // Wrapped around the end of a looping sequence: events after the old frame fire
            // first, then events up to the new frame, each segment in frame order.
            let mut tail: Vec<(i32, usize)> = sequence
                .events
                .iter()
                .enumerate()
                .filter(|(_, event)| event.frame as f32 > prev)
                .map(|(index, event)| (event.frame, index))
                .collect();
            tail.sort_by_key(|(frame, _)| *frame);
            let mut head: Vec<(i32, usize)> = sequence
                .events
                .iter()
                .enumerate()
                .filter(|(_, event)| event.frame as f32 <= frame)
                .map(|(index, event)| (event.frame, index))
                .collect();
            head.sort_by_key(|(frame, _)| *frame);
            for (_, index) in tail.into_iter().chain(head) {
                if let Some(event) = sequence.events.get(index) {
                    trigger_event(event);
                }
            }
        }
        self.last_frame = frame;
        triggers
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn test_sequence() -> StudioSequence {
        StudioSequence {
            label: "test".to_string(),
            num_frames: 10,
            events: vec![
                StudioSequenceEvent {
                    frame: 0,
                    event_id: 100,
                    type_: 0,
                    options: "a".to_string(),
                },
                StudioSequenceEvent {
                    frame: 3,
                    event_id: 200,
                    type_: 0,
                    options: "b".to_string(),
                },
                StudioSequenceEvent {
                    frame: 8,
                    event_id: 300,
                    type_: 0,
                    options: "c".to_string(),
                },
            ],
            ..StudioSequence::default()
        }
    }

    #[test]
    fn audio_sequence_scheduler_triggers_start_crossing_and_loop() {
        let sequence = test_sequence();
        let mut tracker = SequenceAudioTracker::default();
        let start = tracker.update(0, &sequence, 0.0, true);
        assert_eq!(
            start.iter().map(|t| t.event.event_id).collect::<Vec<_>>(),
            [100]
        );
        assert!(tracker.update(0, &sequence, 0.0, true).is_empty());
        let moved = tracker.update(0, &sequence, 3.5, true);
        assert_eq!(
            moved.iter().map(|t| t.event.event_id).collect::<Vec<_>>(),
            [200]
        );
        let wrapped = tracker.update(0, &sequence, 1.0, true);
        assert_eq!(
            wrapped.iter().map(|t| t.event.event_id).collect::<Vec<_>>(),
            [300, 100]
        );
        // Non-looping backwards movement triggers nothing.
        let backward = tracker.update(0, &sequence, 0.5, false);
        assert!(backward.is_empty());
        // Switching sequence starts fresh.
        let other = tracker.update(1, &sequence, 8.0, true);
        assert_eq!(
            other.iter().map(|t| t.event.event_id).collect::<Vec<_>>(),
            [300]
        );
    }

    #[test]
    fn audio_dummy_backend_pitch_volume_and_mute() {
        let sequence = test_sequence();
        let mut engine = AudioEngine::dummy();
        assert_eq!(engine.backend_name(), "dummy");
        assert!(engine.audible());
        engine.update_settings(AudioSettings {
            framerate_affects_pitch: true,
            volume: 0.5,
            ..AudioSettings::default()
        });
        engine.play_event(&sequence.events[0], 2.0);
        engine.update_settings(AudioSettings {
            muted: true,
            ..AudioSettings::default()
        });
        assert!(!engine.audible());
        engine.play_event(&sequence.events[1], 0.5);

        let mut direct = DummyBackend::default();
        direct.set_volume(0.5);
        direct.play(SoundRequest {
            event_id: 100,
            options: "a".into(),
            pitch: 2.0,
            volume: 1.0,
        });
        assert_eq!(direct.played.len(), 1);
        assert_eq!(direct.played[0].volume, 0.5);
        direct.set_muted(true);
        direct.play(SoundRequest {
            event_id: 200,
            options: "b".into(),
            pitch: 1.0,
            volume: 1.0,
        });
        assert_eq!(direct.played.len(), 0);
        direct.stop_all();
        assert_eq!(direct.stop_all_count, 1);
        direct.set_muted(false);
        direct.set_volume(0.0);
        direct.play(SoundRequest {
            event_id: 300,
            options: "c".into(),
            pitch: 1.0,
            volume: 1.0,
        });
        assert_eq!(direct.played.len(), 0);
    }

    #[test]
    fn audio_engine_respects_enabled_play_sounds_and_mute() {
        let sequence = test_sequence();
        let backend = std::sync::Arc::new(std::sync::Mutex::new(DummyBackend::default()));
        // Use a forwarding backend to inspect requests through an Arc.
        struct SharedBackend(std::sync::Arc<std::sync::Mutex<DummyBackend>>);
        impl AudioBackend for SharedBackend {
            fn play(&mut self, request: SoundRequest) {
                self.0.lock().unwrap().play(request);
            }
            fn stop_all(&mut self) {
                self.0.lock().unwrap().stop_all();
            }
            fn set_volume(&mut self, volume: f32) {
                self.0.lock().unwrap().set_volume(volume);
            }
            fn set_muted(&mut self, muted: bool) {
                self.0.lock().unwrap().set_muted(muted);
            }
            fn backend_name(&self) -> &'static str {
                "shared"
            }
        }
        let mut engine = AudioEngine::new(SharedBackend(std::sync::Arc::clone(&backend)));
        engine.update_settings(AudioSettings {
            framerate_affects_pitch: true,
            volume: 0.75,
            ..AudioSettings::default()
        });
        engine.play_event(&sequence.events[1], 1.5);
        engine.play_event(&sequence.events[2], 2.0);
        {
            let guard = backend.lock().unwrap();
            assert_eq!(guard.played.len(), 2);
            assert_eq!(guard.played[0].event_id, 200);
            assert!((guard.played[0].pitch - 1.5).abs() < 1e-6);
            assert!((guard.played[0].volume - 0.75).abs() < 1e-6);
            assert!((guard.played[1].pitch - 2.0).abs() < 1e-6);
        }
        engine.update_settings(AudioSettings {
            muted: true,
            ..AudioSettings::default()
        });
        engine.play_event(&sequence.events[0], 1.0);
        engine.update_settings(AudioSettings {
            play_sounds: false,
            ..AudioSettings::default()
        });
        engine.play_event(&sequence.events[0], 1.0);
        engine.update_settings(AudioSettings {
            enabled: false,
            ..AudioSettings::default()
        });
        engine.play_event(&sequence.events[0], 1.0);
        assert_eq!(backend.lock().unwrap().played.len(), 0);
    }

    #[test]
    fn audio_decodes_wav_pcm_bytes_with_symphonia() {
        let mut wav = Vec::new();
        let pcm: [i16; 8] = [0, 1000, -1000, 2000, 0, -2000, 500, -500];
        let data_len = (pcm.len() * 2) as u32;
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
        let sound = decode_audio_from_bytes(wav, Some("wav")).unwrap();
        assert_eq!(sound.sample_rate, 8000);
        assert_eq!(sound.channels, 1);
        assert_eq!(sound.samples.len(), pcm.len());
        assert!((sound.samples[1] - 1000.0 / 32768.0).abs() < 1e-3);
        let mono = sound.mono();
        assert_eq!(mono.len(), pcm.len());
        assert!(decode_audio_from_bytes(b"not audio".to_vec(), Some("wav")).is_err());
    }

    #[test]
    fn audio_cpal_backend_name_and_optional_device() {
        // On headless CI there may be no output device; try_new must return a typed error
        // instead of panicking, and a created backend reports its name.
        match CpalBackend::try_new() {
            Ok(backend) => {
                assert_eq!(backend.backend_name(), "cpal");
                assert!(backend.sample_rate() > 0);
            }
            Err(AudioError::NoOutputDevice)
            | Err(AudioError::UnsupportedFormat(_))
            | Err(AudioError::Device(_)) => {}
            Err(other) => panic!("unexpected cpal error: {other}"),
        }
    }
}

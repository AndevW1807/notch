//! Estado del reproductor. Traduce órdenes y eventos de Soloist sin hacer E/S.

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use notch_core::{HimnosItem, HimnosPlayer};
use serde_json::Value;

use crate::catalog;
use crate::queue::{Queue, next_repeat};
use crate::soloist::{self, command, command_with};

const QUEUE_LIMIT: usize = 50;
const RESTART_AFTER_MS: u64 = 3_000;
const END_MARGIN_MS: u64 = 2_500;
const START_TIMEOUT_MS: u64 = 12_000;
const MAX_FAILURES: u32 = 3;
const MAX_KNOWN: usize = 2_000;

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Send(Value),
    /// Pide a la Web API empezar una lista; `id` identifica el intento.
    Start {
        id: u64,
        body: Value,
    },
    Error(String),
}

#[derive(Debug, Clone, Copy, Default)]
struct Anchor {
    position_ms: u64,
    at_ms: u64,
    speed: f64,
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| {
            u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
        })
}

fn queue_request() -> Action {
    Action::Send(command_with("get_queue", "limit", QUEUE_LIMIT))
}

#[derive(Default)]
pub struct Player {
    state: HimnosPlayer,
    queue: Queue,
    anchor: Anchor,
    active: bool,
    /// Spotify lleva la cola; si no, la lleva Himnos canción a canción.
    remote: bool,
    remote_queue: Vec<HimnosItem>,
    context: Option<String>,
    known: HashMap<String, HimnosItem>,
    attempt: u64,
    pending_since: Option<u64>,
    failures: u32,
}

impl Player {
    pub fn new(volume: u8) -> Self {
        Self {
            state: HimnosPlayer {
                volume,
                ..HimnosPlayer::default()
            },
            ..Self::default()
        }
    }

    pub fn snapshot(&self, now: u64) -> HimnosPlayer {
        HimnosPlayer {
            position_ms: self.position(now),
            loading: self.state.loading || self.pending_since.is_some(),
            shuffle: self.queue.shuffle(),
            repeat: self.queue.repeat(),
            context: self.state.context.clone().or_else(|| self.context.clone()),
            queue: if self.remote {
                self.remote_queue.clone()
            } else {
                self.queue.upcoming(QUEUE_LIMIT)
            },
            ..self.state.clone()
        }
    }

    pub fn track_uri(&self) -> Option<&str> {
        self.state.track.as_ref().map(|track| track.uri.as_str())
    }

    pub fn volume(&self) -> u8 {
        self.state.volume
    }

    pub fn is_busy(&self) -> bool {
        self.state.playing || self.pending_since.is_some()
    }

    pub fn position(&self, now: u64) -> u64 {
        let elapsed = now.saturating_sub(self.anchor.at_ms) as f64;
        let position = self.anchor.position_ms + (elapsed * self.anchor.speed) as u64;
        match self.duration() {
            0 => position,
            duration => position.min(duration),
        }
    }

    fn duration(&self) -> u64 {
        self.state
            .track
            .as_ref()
            .map_or(0, |track| track.duration_ms)
    }

    pub fn remember(&mut self, items: &[HimnosItem]) {
        if self.known.len() > MAX_KNOWN {
            self.known.clear();
        }
        for item in items {
            self.known.insert(item.uri.clone(), item.clone());
        }
    }

    pub fn known(&self, uri: &str) -> Option<HimnosItem> {
        self.known.get(uri).cloned()
    }

    /// Completa con datos del catálogo lo que Soloist no informe.
    fn enrich(&self, mut item: HimnosItem) -> HimnosItem {
        if let Some(known) = self.known.get(&item.uri) {
            for (field, fallback) in [
                (&mut item.title, &known.title),
                (&mut item.subtitle, &known.subtitle),
                (&mut item.album, &known.album),
            ] {
                if field.is_empty() {
                    field.clone_from(fallback);
                }
            }
            if known.cover.is_some() {
                item.cover.clone_from(&known.cover);
            }
            if item.duration_ms == 0 {
                item.duration_ms = known.duration_ms;
            }
        }
        item
    }

    fn begin(&mut self, now: u64) {
        self.attempt += 1;
        self.pending_since = Some(now);
    }

    fn show(&mut self, item: HimnosItem, now: u64) {
        self.state.track = Some(item);
        self.anchor = Anchor {
            position_ms: 0,
            at_ms: now,
            speed: 0.0,
        };
    }

    fn activation(&self) -> Vec<Action> {
        if self.active {
            Vec::new()
        } else {
            vec![Action::Send(command("activate"))]
        }
    }

    pub fn play_list(
        &mut self,
        items: Vec<HimnosItem>,
        index: usize,
        context: Option<String>,
        now: u64,
    ) -> Vec<Action> {
        self.remember(&items);
        let Some(item) = self.queue.start(items, index) else {
            return Vec::new();
        };
        self.context.clone_from(&context);
        self.state.context = None;
        self.remote = false;
        self.remote_queue.clear();
        self.begin(now);
        let body = match &context {
            Some(context) => catalog::context_body(context, &item.uri),
            None => {
                let (uris, offset) = self.queue.batch();
                catalog::list_body(&uris, offset)
            }
        };
        self.show(item, now);
        vec![Action::Start {
            id: self.attempt,
            body,
        }]
    }

    pub fn play_uri(&mut self, uri: &str, now: u64) -> Vec<Action> {
        self.queue.clear();
        self.context = Some(uri.to_owned());
        self.state.context = None;
        self.remote = true;
        self.remote_queue.clear();
        self.begin(now);
        let mut actions = self.activation();
        actions.push(Action::Send(command_with("play", "uri", uri)));
        actions
    }

    /// Resultado de `Action::Start`. Si falla, Himnos lleva la cola por su cuenta.
    pub fn started(&mut self, id: u64, ok: bool, now: u64) -> Vec<Action> {
        if id != self.attempt {
            return Vec::new();
        }
        if ok {
            self.remote = true;
            if self.state.playing {
                self.pending_since = None;
            }
            return vec![queue_request()];
        }
        self.remote = false;
        let Some(item) = self.queue.current().cloned() else {
            return Vec::new();
        };
        let mut actions = self.activation();
        actions.extend(self.play_local(item, now));
        actions
    }

    fn play_local(&mut self, item: HimnosItem, now: u64) -> Vec<Action> {
        self.begin(now);
        let action = Action::Send(command_with("play", "uri", item.uri.as_str()));
        self.show(item, now);
        vec![action]
    }

    pub fn toggle(&mut self, now: u64) -> Vec<Action> {
        if self.state.playing {
            self.freeze(now);
            self.pending_since = None;
            vec![Action::Send(command("pause"))]
        } else if self.state.track.is_some() {
            let mut actions = self.activation();
            actions.push(Action::Send(command("play")));
            actions
        } else {
            Vec::new()
        }
    }

    fn freeze(&mut self, now: u64) {
        self.anchor = Anchor {
            position_ms: self.position(now),
            at_ms: now,
            speed: 0.0,
        };
        self.state.playing = false;
    }

    pub fn next(&mut self, now: u64) -> Vec<Action> {
        if self.remote {
            return vec![Action::Send(command("skip_next"))];
        }
        match self.queue.skip() {
            Some(item) => self.play_local(item, now),
            None => Vec::new(),
        }
    }

    pub fn previous(&mut self, now: u64) -> Vec<Action> {
        if self.remote {
            return vec![Action::Send(command("skip_prev"))];
        }
        if self.position(now) < RESTART_AFTER_MS
            && let Some(item) = self.queue.previous()
        {
            return self.play_local(item, now);
        }
        self.seek(0, now)
    }

    pub fn seek(&mut self, position_ms: u64, now: u64) -> Vec<Action> {
        if self.state.track.is_none() {
            return Vec::new();
        }
        let position_ms = match self.duration() {
            0 => position_ms,
            duration => position_ms.min(duration),
        };
        self.anchor.position_ms = position_ms;
        self.anchor.at_ms = now;
        vec![Action::Send(command_with(
            "seek",
            "position_ms",
            position_ms,
        ))]
    }

    pub fn set_volume(&mut self, volume: u8) -> Vec<Action> {
        self.state.volume = volume.min(100);
        self.state.muted = false;
        vec![Action::Send(command_with(
            "set_volume",
            "volume",
            self.state.volume,
        ))]
    }

    pub fn toggle_mute(&mut self) -> Vec<Action> {
        if self.state.volume == 0 {
            return self.set_volume(50);
        }
        self.state.muted = !self.state.muted;
        let volume = if self.state.muted {
            0
        } else {
            self.state.volume
        };
        vec![Action::Send(command_with("set_volume", "volume", volume))]
    }

    pub fn toggle_shuffle(&mut self) -> Vec<Action> {
        let shuffle = !self.queue.shuffle();
        self.queue.set_shuffle(shuffle);
        vec![Action::Send(command_with(
            "set_shuffle",
            "enabled",
            shuffle,
        ))]
    }

    pub fn cycle_repeat(&mut self) -> Vec<Action> {
        let repeat = next_repeat(self.queue.repeat());
        self.queue.set_repeat(repeat);
        soloist::repeat_commands(repeat)
            .into_iter()
            .map(Action::Send)
            .collect()
    }

    pub fn enqueue(&mut self, item: HimnosItem, now: u64) -> Vec<Action> {
        self.remember(std::slice::from_ref(&item));
        if self.state.track.is_none() {
            return self.play_list(vec![item], 0, None, now);
        }
        if self.remote {
            return vec![Action::Send(command_with("add_to_queue", "uri", item.uri))];
        }
        self.queue.enqueue(item);
        Vec::new()
    }

    pub fn play_queued(&mut self, index: usize, now: u64) -> Vec<Action> {
        if self.remote {
            if index >= self.remote_queue.len() {
                return Vec::new();
            }
            return (0..=index)
                .map(|_| Action::Send(command("skip_next")))
                .collect();
        }
        match self.queue.jump(index) {
            Some(item) => self.play_local(item, now),
            None => Vec::new(),
        }
    }

    /// Vigila que las canciones arranquen y avanza la cola local.
    pub fn tick(&mut self, now: u64) -> Vec<Action> {
        if let Some(since) = self.pending_since {
            if now.saturating_sub(since) > START_TIMEOUT_MS {
                return self.fail(now);
            }
            return Vec::new();
        }
        if self.drives_locally() && self.state.playing && self.near_end(now, 600) {
            return self.finish_track(now);
        }
        Vec::new()
    }

    fn drives_locally(&self) -> bool {
        !self.remote && !self.queue.is_empty()
    }

    fn near_end(&self, now: u64, margin: u64) -> bool {
        let duration = self.duration();
        duration > 0 && self.position(now) + margin >= duration
    }

    fn finish_track(&mut self, now: u64) -> Vec<Action> {
        match self.queue.advance() {
            Some(item) => self.play_local(item, now),
            None => {
                self.freeze(now);
                vec![Action::Send(command("pause"))]
            }
        }
    }

    fn fail(&mut self, now: u64) -> Vec<Action> {
        self.pending_since = None;
        self.attempt += 1;
        self.failures += 1;
        if self.failures >= MAX_FAILURES {
            self.failures = 0;
            self.freeze(now);
            return vec![
                Action::Send(command("pause")),
                Action::Error(
                    "Varias canciones seguidas no se pudieron reproducir. Se detuvo la reproducción."
                        .into(),
                ),
            ];
        }
        if self.drives_locally()
            && let Some(item) = self.queue.skip()
        {
            return self.play_local(item, now);
        }
        vec![Action::Error("No se pudo reproducir esa canción.".into())]
    }

    pub fn disconnected(&mut self) {
        self.attempt += 1;
        self.pending_since = None;
        self.active = false;
        self.remote = false;
        self.remote_queue.clear();
        self.queue.clear();
        self.context = None;
        self.anchor = Anchor::default();
        self.state = HimnosPlayer {
            volume: self.state.volume,
            ..HimnosPlayer::default()
        };
    }

    pub fn handle(&mut self, event: &Value, now: u64) -> Vec<Action> {
        let mut actions = Vec::new();
        match event["type"].as_str().unwrap_or_default() {
            "auth_state" | "device_changed" => {
                self.active = event["is_active"].as_bool().unwrap_or(false);
            }
            "playback_state" => {
                self.active = event["is_active"].as_bool().unwrap_or(self.active);
                self.apply_volume(&event["volume"]);
                self.apply_options(&event["options"]);
                self.apply_context(&event["context"]);
                match self.apply_item(&event["item"], now) {
                    Some(next) => actions.extend(next),
                    None => {
                        self.apply_position(&event["position"], now);
                        actions.extend(self.apply_status(&event["status"], now));
                    }
                }
            }
            "track_changed" => {
                if let Some(next) = self.apply_item(&event["item"], now) {
                    actions.extend(next);
                } else if self.remote {
                    actions.push(queue_request());
                }
            }
            "playback_changed" => actions.extend(self.apply_status(&event["status"], now)),
            "position_sync" => self.apply_position(&event["position"], now),
            "volume_changed" => self.apply_volume(&event["volume"]),
            "options_changed" => self.apply_options(&event["options"]),
            "context_changed" => self.apply_context(&event["context"]),
            "queue_changed" => {
                self.remote_queue = event["upcoming"]
                    .as_array()
                    .map(|entries| {
                        entries
                            .iter()
                            .filter_map(|entry| soloist::parse_item(&entry["item"]))
                            .take(QUEUE_LIMIT)
                            .map(|item| self.enrich(item))
                            .collect()
                    })
                    .unwrap_or_default();
            }
            "error" => {
                tracing::warn!(message = %event["message"], "Soloist rechazó una orden");
                if self.pending_since.is_some() {
                    actions.extend(self.fail(now));
                } else {
                    actions.push(Action::Error(
                        "El reproductor no pudo completar esa acción.".into(),
                    ));
                }
            }
            _ => {}
        }
        actions
    }

    /// Devuelve `Some` cuando el resto del evento pertenece a una canción ya descartada.
    fn apply_item(&mut self, value: &Value, now: u64) -> Option<Vec<Action>> {
        let item = soloist::parse_item(value).map(|item| self.enrich(item));
        let changed = item.as_ref().map(|item| item.uri.as_str()) != self.track_uri();
        if !changed {
            self.state.track = item;
            return None;
        }
        if self.drives_locally() {
            if self.pending_since.is_some() {
                return Some(Vec::new());
            }
            if self.near_end(now, END_MARGIN_MS) {
                return Some(self.finish_track(now));
            }
        }
        if item.is_none() && self.pending_since.is_some() {
            return Some(Vec::new());
        }
        if item.is_some() {
            // Reproducción iniciada desde otro dispositivo o control externo.
            self.remote = true;
        }
        self.anchor = Anchor {
            position_ms: 0,
            at_ms: now,
            speed: if self.state.playing { 1.0 } else { 0.0 },
        };
        if let Some(item) = &item {
            self.queue.follow(&item.uri);
        }
        self.state.track = item;
        None
    }

    fn apply_status(&mut self, value: &Value, now: u64) -> Vec<Action> {
        let status = value.as_str().unwrap_or_default();
        self.state.loading = status == "buffering";
        match status {
            "playing" => {
                self.pending_since = None;
                self.failures = 0;
                self.state.playing = true;
                if self.anchor.speed == 0.0 {
                    self.anchor.at_ms = now;
                    self.anchor.speed = 1.0;
                }
            }
            "paused" | "idle" => {
                if self.drives_locally()
                    && self.pending_since.is_none()
                    && self.state.playing
                    && self.near_end(now, END_MARGIN_MS)
                {
                    return self.finish_track(now);
                }
                self.freeze(now);
            }
            _ => {}
        }
        Vec::new()
    }

    fn apply_position(&mut self, value: &Value, now: u64) {
        if !value.is_object() {
            return;
        }
        let at_ms = soloist::millis(&value["timestamp_ms"]);
        self.anchor = Anchor {
            position_ms: soloist::millis(&value["position_ms"]),
            at_ms: if at_ms == 0 { now } else { at_ms.min(now) },
            speed: value["speed"].as_f64().unwrap_or(0.0).clamp(0.0, 4.0),
        };
    }

    fn apply_volume(&mut self, value: &Value) {
        if value.is_null() {
            return;
        }
        let volume = u8::try_from(soloist::millis(value).min(100)).unwrap_or(100);
        if self.state.muted && volume == 0 {
            return;
        }
        self.state.muted = false;
        self.state.volume = volume;
    }

    fn apply_options(&mut self, value: &Value) {
        if let Some(shuffle) = value["shuffle"].as_bool() {
            self.queue.set_shuffle(shuffle);
            self.queue
                .set_repeat(soloist::parse_repeat(&value["repeat"]));
        }
    }

    fn apply_context(&mut self, value: &Value) {
        self.state.context = value["uri"]
            .as_str()
            .filter(|uri| uri.starts_with("spotify:album:") || uri.starts_with("spotify:playlist:"))
            .map(str::to_owned);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn item(id: &str) -> HimnosItem {
        HimnosItem {
            uri: format!("spotify:track:{id}"),
            title: id.into(),
            duration_ms: 100_000,
            ..HimnosItem::default()
        }
    }

    fn playing(id: &str, now: u64) -> Value {
        json!({
            "type": "playback_state", "status": "playing", "is_active": true, "volume": 40,
            "item": { "uri": format!("spotify:track:{id}") },
            "position": { "position_ms": 0, "timestamp_ms": now, "speed": 1.0 },
            "options": { "shuffle": false, "repeat": "off" }
        })
    }

    fn local_player() -> Player {
        let mut player = Player::new(40);
        let actions = player.play_list(vec![item("a"), item("b"), item("c")], 0, None, 1_000);
        let Action::Start { id, .. } = actions[0] else {
            panic!("se esperaba Start");
        };
        player.started(id, false, 1_000);
        player.handle(&playing("a", 1_000), 1_000);
        player
    }

    #[test]
    fn local_queue_advances_at_end_of_track() {
        let mut player = local_player();
        assert_eq!(player.snapshot(11_000).position_ms, 10_000);
        assert_eq!(player.snapshot(11_000).track.unwrap().title, "a");
        assert!(player.tick(50_000).is_empty());
        assert_eq!(
            player.tick(100_800),
            vec![Action::Send(command_with("play", "uri", "spotify:track:b"))]
        );
    }

    #[test]
    fn stops_after_repeated_failures() {
        let mut player = local_player();
        let items = (0..9).map(|i| item(&i.to_string())).collect();
        player.play_list(items, 0, None, 0);
        player.started(player.attempt, false, 0);
        let mut now = 0;
        let mut last = Vec::new();
        for _ in 0..MAX_FAILURES {
            now += START_TIMEOUT_MS + 1;
            last = player.tick(now);
        }
        assert!(matches!(last.last(), Some(Action::Error(_))));
        assert!(player.tick(now + 60_000).is_empty());
    }

    #[test]
    fn remote_mode_forwards_controls() {
        let mut player = Player::new(40);
        player.handle(&playing("z", 1_000), 1_000);
        assert_eq!(player.next(2_000), vec![Action::Send(command("skip_next"))]);
        player.handle(
            &json!({ "type": "queue_changed", "upcoming": [{ "item": { "uri": "spotify:track:y" } }] }),
            2_000,
        );
        assert_eq!(player.snapshot(2_000).queue.len(), 1);
        player.toggle(3_000);
        assert_eq!(player.position(9_000), 2_000);
    }

    #[test]
    fn mute_keeps_volume() {
        let mut player = Player::new(40);
        player.toggle_mute();
        player.handle(&json!({ "type": "volume_changed", "volume": 0 }), 0);
        let snapshot = player.snapshot(0);
        assert!(snapshot.muted);
        assert_eq!(snapshot.volume, 40);
        assert_eq!(
            player.toggle_mute(),
            vec![Action::Send(command_with("set_volume", "volume", 40))]
        );
    }
}

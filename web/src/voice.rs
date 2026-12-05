//! Voice chat for everyone on a game page: a WebRTC mesh in which the peer
//! with the smaller account ID makes the offer. Offers, answers and ICE
//! candidates travel through the module's `signal`, `inbox` and `ack`.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::rc::Rc;

use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::Deserialize;
use serde_json::{Value, json};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    HtmlAudioElement, MediaStream, MediaStreamConstraints, MediaStreamTrack, RtcConfiguration,
    RtcIceCandidateInit, RtcPeerConnection, RtcPeerConnectionIceEvent, RtcPeerConnectionState,
    RtcSessionDescriptionInit, RtcTrackEvent,
};

use crate::api;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceState {
    Off,
    /// Waiting for the microphone and the ICE servers.
    Connecting,
    Connected,
    /// The microphone could not be used.
    Error,
}

/// A signal from another player, as `inbox` lists it.
#[derive(Clone, Debug, Deserialize)]
pub struct Received {
    pub id: String,
    pub from: String,
    pub game: String,
    pub kind: String,
    #[serde(default)]
    pub payload: Value,
}

/// STUN alone, until the gateway hands out TURN credentials.
fn default_ice() -> Value {
    json!({ "iceServers": [{ "urls": ["stun:ident.me", "stun:tnedi.me"] }] })
}

struct Peer {
    pc: RtcPeerConnection,
    audio: Option<HtmlAudioElement>,
    _handlers: [Closure<dyn FnMut(JsValue)>; 3],
}

impl Peer {
    fn close(&self) {
        self.pc.set_onicecandidate(None);
        self.pc.set_ontrack(None);
        self.pc.set_onconnectionstatechange(None);
        self.pc.close();
        if let Some(audio) = &self.audio {
            audio.set_src_object(None);
        }
    }
}

#[derive(Default)]
struct Inner {
    stream: Option<MediaStream>,
    peers: HashMap<String, Peer>,
    /// ICE candidates that arrived before their peer's remote description.
    pending: HashMap<String, Vec<Value>>,
    /// Signals to handle, one at a time and in order.
    queue: VecDeque<Received>,
    draining: bool,
    ice: Option<Value>,
    /// Bumped on every stop, so a start still waiting for the microphone
    /// knows to give up.
    generation: u32,
}

impl Inner {
    /// Stop the microphone and close every connection.
    fn teardown(&mut self) {
        self.generation += 1;
        if let Some(stream) = self.stream.take() {
            for track in stream.get_tracks() {
                track.unchecked_into::<MediaStreamTrack>().stop();
            }
        }
        for (_, peer) in self.peers.drain() {
            peer.close();
        }
        self.pending.clear();
        self.queue.clear();
    }
}

#[derive(Clone, Copy)]
pub struct Voice {
    game: StoredValue<String>,
    me: Signal<Option<String>>,
    pub state: RwSignal<VoiceState>,
    pub muted: RwSignal<bool>,
    /// Peers whose connection is up.
    connected: RwSignal<BTreeSet<String>>,
    /// Peers with a connection, up or not.
    linked: RwSignal<BTreeSet<String>>,
    inner: StoredValue<Rc<RefCell<Inner>>, LocalStorage>,
}

fn has_voice_hash() -> bool {
    web_sys::window().and_then(|window| window.location().hash().ok()) == Some("#voice".into())
}

/// Keep `#voice` in the address while in the voice chat, so a reload rejoins.
fn set_voice_hash(enabled: bool) {
    let Some(window) = web_sys::window() else {
        return;
    };
    if enabled == has_voice_hash() {
        return;
    }
    let path = window.location().pathname().unwrap_or_default();
    let url = if enabled {
        format!("{path}#voice")
    } else {
        path
    };
    _ = window
        .history()
        .and_then(|history| history.replace_state_with_url(&JsValue::NULL, "", Some(&url)));
}

fn to_json(value: &JsValue) -> Option<Value> {
    serde_json::from_str(&js_sys::JSON::stringify(value).ok()?.as_string()?).ok()
}

fn to_js(value: &Value) -> Option<JsValue> {
    js_sys::JSON::parse(&value.to_string()).ok()
}

async fn settle(promise: js_sys::Promise) -> Option<JsValue> {
    JsFuture::from(promise).await.ok()
}

impl Voice {
    /// Voice chat on game `game` with `peers`, the others present who are in
    /// it. Starts by itself once `online` when the address ends in `#voice`,
    /// and stops when the calling component goes.
    pub fn new(
        game: String,
        me: Signal<Option<String>>,
        peers: Signal<Vec<String>>,
        online: Signal<bool>,
    ) -> Voice {
        let inner = Rc::new(RefCell::new(Inner::default()));
        let voice = Voice {
            game: StoredValue::new(game),
            me,
            state: RwSignal::new(VoiceState::Off),
            muted: RwSignal::new(false),
            connected: RwSignal::new(BTreeSet::new()),
            linked: RwSignal::new(BTreeSet::new()),
            inner: StoredValue::new_local(inner),
        };

        // Call newcomers to the voice chat, when ours is the smaller ID, and
        // call again those whose connection dropped.
        Effect::new(move |_| {
            let peers = peers.get();
            let me = me.get();
            voice.linked.track();
            if voice.state.get() != VoiceState::Connected {
                return;
            }
            let Some(me) = me else { return };
            for peer in peers {
                let skip = voice.inner.with_value(|inner| {
                    let inner = inner.borrow();
                    inner.stream.is_none() || inner.peers.contains_key(&peer)
                });
                if !skip && me < peer {
                    voice.connect(&peer, true);
                }
            }
        });

        let auto_started = StoredValue::new(false);
        Effect::new(move |_| {
            if online.get()
                && me.with(Option::is_some)
                && voice.state.get() == VoiceState::Off
                && !auto_started.get_value()
                && has_voice_hash()
            {
                auto_started.set_value(true);
                voice.start();
            }
        });

        // Cleanups run before the owner drops its stored values.
        on_cleanup(move || {
            voice
                .inner
                .try_with_value(|inner| inner.borrow_mut().teardown());
        });
        voice
    }

    fn rc(self) -> Option<Rc<RefCell<Inner>>> {
        self.inner.try_get_value()
    }

    fn send(self, to: &str, kind: &str, payload: Value) {
        let Some(game) = self.game.try_get_value() else {
            return;
        };
        let args = json!({ "id": game, "to": to, "kind": kind, "payload": payload });
        spawn_local(async move {
            _ = api::mutate::<()>("signal", args).await;
        });
    }

    /// Open a connection to `peer`, offering if `initiator`.
    fn connect(self, peer: &str, initiator: bool) -> Option<RtcPeerConnection> {
        let rc = self.rc()?;
        let config = rc.borrow().ice.clone().unwrap_or_else(default_ice);
        let config: RtcConfiguration = to_js(&config)?.unchecked_into();
        let pc = RtcPeerConnection::new_with_configuration(&config).ok()?;

        let on_ice = {
            let to = peer.to_owned();
            Closure::<dyn FnMut(JsValue)>::new(move |event: JsValue| {
                let event: RtcPeerConnectionIceEvent = event.unchecked_into();
                if let Some(candidate) = event.candidate().and_then(|c| to_json(&c.to_json())) {
                    self.send(&to, "ice-candidate", candidate);
                }
            })
        };
        let on_track = {
            let (rc, id) = (rc.clone(), peer.to_owned());
            Closure::<dyn FnMut(JsValue)>::new(move |event: JsValue| {
                let event: RtcTrackEvent = event.unchecked_into();
                let Ok(stream) = event.streams().get(0).dyn_into::<MediaStream>() else {
                    return;
                };
                let mut inner = rc.borrow_mut();
                let Some(peer) = inner.peers.get_mut(&id) else {
                    return;
                };
                if peer.audio.is_none() {
                    let Ok(audio) = HtmlAudioElement::new() else {
                        return;
                    };
                    audio.set_autoplay(true);
                    peer.audio = Some(audio);
                }
                if let Some(audio) = &peer.audio {
                    audio.set_src_object(Some(&stream));
                }
            })
        };
        let on_state = {
            let (pc, id) = (pc.clone(), peer.to_owned());
            Closure::<dyn FnMut(JsValue)>::new(move |_: JsValue| match pc.connection_state() {
                RtcPeerConnectionState::Connected => {
                    self.connected.try_update(|peers| peers.insert(id.clone()));
                }
                RtcPeerConnectionState::Failed
                | RtcPeerConnectionState::Disconnected
                | RtcPeerConnectionState::Closed => {
                    // Not from inside this handler, which closing drops.
                    let (pc, id) = (pc.clone(), id.clone());
                    spawn_local(async move { self.drop_peer(&id, &pc) });
                }
                _ => {}
            })
        };
        pc.set_onicecandidate(Some(on_ice.as_ref().unchecked_ref()));
        pc.set_ontrack(Some(on_track.as_ref().unchecked_ref()));
        pc.set_onconnectionstatechange(Some(on_state.as_ref().unchecked_ref()));

        {
            let mut inner = rc.borrow_mut();
            if let Some(stream) = &inner.stream {
                for track in stream.get_tracks() {
                    pc.add_track_0(&track.unchecked_into(), stream);
                }
            }
            let replaced = inner.peers.insert(
                peer.to_owned(),
                Peer {
                    pc: pc.clone(),
                    audio: None,
                    _handlers: [on_ice, on_track, on_state],
                },
            );
            if let Some(replaced) = replaced {
                replaced.close();
                self.connected.try_update(|peers| peers.remove(peer));
            }
        }
        self.linked
            .try_update(|peers| peers.insert(peer.to_owned()));

        if initiator {
            let (pc, to) = (pc.clone(), peer.to_owned());
            spawn_local(async move {
                let Some(offer) = settle(pc.create_offer()).await else {
                    return;
                };
                if settle(pc.set_local_description(offer.unchecked_ref()))
                    .await
                    .is_none()
                {
                    return;
                }
                if let Some(description) =
                    pc.local_description().and_then(|d| to_json(&d.to_json()))
                {
                    self.send(&to, "offer", description);
                }
            });
        }
        Some(pc)
    }

    /// Forget a connection that failed, unless it was already replaced.
    fn drop_peer(self, id: &str, pc: &RtcPeerConnection) {
        let Some(rc) = self.rc() else { return };
        let peer = {
            let mut inner = rc.borrow_mut();
            if !inner.peers.get(id).is_some_and(|peer| &peer.pc == pc) {
                return;
            }
            inner.peers.remove(id)
        };
        if let Some(peer) = peer {
            peer.close();
        }
        self.connected.try_update(|peers| peers.remove(id));
        self.linked.try_update(|peers| peers.remove(id));
    }

    fn peer(self, id: &str) -> Option<RtcPeerConnection> {
        let rc = self.rc()?;
        let inner = rc.borrow();
        inner.peers.get(id).map(|peer| peer.pc.clone())
    }

    /// Handle a signal from the inbox for this game.
    pub fn receive(self, signal: Received) {
        if self.state.get_untracked() == VoiceState::Off {
            return;
        }
        let Some(rc) = self.rc() else { return };
        let mut inner = rc.borrow_mut();
        inner.queue.push_back(signal);
        if !inner.draining {
            inner.draining = true;
            spawn_local(self.drain(rc.clone()));
        }
    }

    async fn drain(self, rc: Rc<RefCell<Inner>>) {
        loop {
            let next = rc.borrow_mut().queue.pop_front();
            let Some(signal) = next else {
                rc.borrow_mut().draining = false;
                return;
            };
            self.handle(signal).await;
        }
    }

    /// Apply candidates that waited for the remote description.
    async fn flush(self, from: &str, pc: &RtcPeerConnection) {
        let pending = self
            .rc()
            .and_then(|rc| rc.borrow_mut().pending.remove(from))
            .unwrap_or_default();
        for candidate in pending {
            if let Some(candidate) = to_js(&candidate) {
                let candidate: RtcIceCandidateInit = candidate.unchecked_into();
                settle(pc.add_ice_candidate_with_opt_rtc_ice_candidate_init(Some(&candidate)))
                    .await;
            }
        }
    }

    async fn handle(self, signal: Received) -> Option<()> {
        let Received {
            from,
            kind,
            payload,
            ..
        } = signal;
        match kind.as_str() {
            "offer" => {
                // Only the smaller ID offers, so an offer on a negotiated
                // connection means that peer started over, as after a reload.
                let pc = match self.peer(&from) {
                    Some(pc) if pc.remote_description().is_none() => pc,
                    _ => self.connect(&from, false)?,
                };
                let description: RtcSessionDescriptionInit = to_js(&payload)?.unchecked_into();
                settle(pc.set_remote_description(&description)).await?;
                self.flush(&from, &pc).await;
                let answer = settle(pc.create_answer()).await?;
                settle(pc.set_local_description(answer.unchecked_ref())).await?;
                let description = to_json(&pc.local_description()?.to_json())?;
                self.send(&from, "answer", description);
            }
            "answer" => {
                let pc = self.peer(&from)?;
                let description: RtcSessionDescriptionInit = to_js(&payload)?.unchecked_into();
                settle(pc.set_remote_description(&description)).await?;
                self.flush(&from, &pc).await;
            }
            "ice-candidate" => match self.peer(&from) {
                Some(pc) if pc.remote_description().is_some() => {
                    let candidate: RtcIceCandidateInit = to_js(&payload)?.unchecked_into();
                    settle(pc.add_ice_candidate_with_opt_rtc_ice_candidate_init(Some(&candidate)))
                        .await?;
                }
                _ => {
                    let rc = self.rc()?;
                    rc.borrow_mut()
                        .pending
                        .entry(from)
                        .or_default()
                        .push(payload);
                }
            },
            _ => {}
        }
        Some(())
    }

    /// Ask for the microphone and the ICE servers, then join the voice chat.
    pub fn start(self) {
        if matches!(
            self.state.get_untracked(),
            VoiceState::Connecting | VoiceState::Connected
        ) {
            return;
        }
        let Some(rc) = self.rc() else { return };
        self.state.set(VoiceState::Connecting);
        let generation = rc.borrow().generation;
        // Both requests run at once: the microphone prompt starts here.
        let media = web_sys::window()
            .and_then(|window| window.navigator().media_devices().ok())
            .and_then(|devices| {
                let constraints = MediaStreamConstraints::new();
                constraints.set_audio(&JsValue::TRUE);
                devices.get_user_media_with_constraints(&constraints).ok()
            });
        spawn_local(async move {
            let ice = api::ice_servers().await;
            let stream = match media {
                Some(media) => settle(media).await,
                None => None,
            };
            let stream = stream.and_then(|stream| stream.dyn_into::<MediaStream>().ok());
            if rc.borrow().generation != generation {
                // Stopped while waiting.
                if let Some(stream) = stream {
                    for track in stream.get_tracks() {
                        track.unchecked_into::<MediaStreamTrack>().stop();
                    }
                }
                return;
            }
            let Some(stream) = stream else {
                self.state.try_set(VoiceState::Error);
                set_voice_hash(false);
                return;
            };
            {
                let mut inner = rc.borrow_mut();
                if ice.is_some() {
                    inner.ice = ice;
                }
                inner.stream = Some(stream);
            }
            self.muted.try_set(false);
            self.state.try_set(VoiceState::Connected);
            set_voice_hash(true);
        });
    }

    pub fn stop(self) {
        if let Some(rc) = self.rc() {
            rc.borrow_mut().teardown();
        }
        self.state.try_set(VoiceState::Off);
        self.muted.try_set(false);
        self.connected.try_set(BTreeSet::new());
        self.linked.try_set(BTreeSet::new());
        set_voice_hash(false);
    }

    pub fn toggle_mic(self) {
        let Some(stream) = self.rc().and_then(|rc| rc.borrow().stream.clone()) else {
            return;
        };
        let muted = !self.muted.get_untracked();
        for track in stream.get_audio_tracks() {
            track
                .unchecked_into::<MediaStreamTrack>()
                .set_enabled(!muted);
        }
        self.muted.set(muted);
    }

    /// Whether the microphone is pending, or a connection to one of `peers`
    /// is not up yet.
    pub fn connecting(self, peers: &[String]) -> bool {
        match self.state.get() {
            VoiceState::Connecting => true,
            VoiceState::Connected => self.connected.with(|connected| {
                self.linked.with(|linked| {
                    peers
                        .iter()
                        .any(|peer| linked.contains(peer) && !connected.contains(peer))
                })
            }),
            _ => false,
        }
    }

    /// Whether `me` is known, which offers need.
    pub fn ready(self) -> bool {
        self.me.with(Option::is_some)
    }
}

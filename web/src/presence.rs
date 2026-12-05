//! Who is on a game page, and their voice chat. Each open page announces
//! itself with `here` every 20 seconds and on voice changes, and says
//! `leave` when it goes.

use std::collections::HashSet;
use std::time::Duration;

use leptos::ev;
use leptos::prelude::*;
use leptos::task::spawn_local;
use overpip_core::api::Present;
use serde_json::json;

use crate::api;
use crate::i18n::{t, tf};
use crate::session::Session;
use crate::voice::{Received, Voice, VoiceState};

const HEARTBEAT: Duration = Duration::from_secs(20);

#[derive(Clone, Copy)]
pub struct Room {
    /// Everyone on the page, the viewer included.
    pub present: RwSignal<Vec<Present>>,
    /// Whether the presence watch is connected.
    pub online: RwSignal<bool>,
    pub voice: Voice,
    /// The others present who are in the voice chat.
    voice_peers: Memo<Vec<String>>,
}

impl Room {
    /// Join game `id`'s page until the calling component goes.
    pub fn new(id: String) -> Room {
        let session = Session::get();
        let id = StoredValue::new(id);
        let present = RwSignal::new(Vec::<Present>::new());
        let online = RwSignal::new(false);
        api::follow_connected(
            "presence",
            move || session.token.get().map(|_| json!({ "id": id.get_value() })),
            move |list| present.set(list),
            move |failure| session.report(failure),
            move |connected| {
                online.set(connected);
                if !connected {
                    present.set(Vec::new());
                }
            },
        );
        let voice_peers = Memo::new(move |_| {
            let me = session.me();
            present.with(|present| {
                present
                    .iter()
                    .filter(|peer| peer.voice && Some(&peer.id) != me.as_ref())
                    .map(|peer| peer.id.clone())
                    .collect::<Vec<_>>()
            })
        });
        let voice = Voice::new(
            id.get_value(),
            Signal::derive(move || session.me()),
            voice_peers.into(),
            online.into(),
        );

        let in_voice = Memo::new(move |_| voice.state.get() == VoiceState::Connected);
        let beat = move |voice: bool| {
            if session.token.with_untracked(Option::is_none) {
                return;
            }
            let args = json!({ "id": id.get_value(), "voice": voice });
            spawn_local(async move {
                _ = api::mutate::<()>("here", args).await;
            });
        };
        // Now, whenever the session or the voice chat changes, and periodically.
        Effect::new(move |_| {
            session.token.track();
            beat(in_voice.get());
        });
        let interval = set_interval_with_handle(
            move || {
                if let Some(voice) = in_voice.try_get_untracked() {
                    beat(voice);
                }
            },
            HEARTBEAT,
        )
        .ok();
        let leave = move || {
            if let Some(id) = id.try_get_value() {
                api::mutate_keepalive("leave", json!({ "id": id }));
            }
        };
        let pagehide = window_event_listener(ev::pagehide, move |_| leave());
        on_cleanup(move || {
            if let Some(interval) = interval {
                interval.clear();
            }
            pagehide.remove();
            leave();
        });

        // Signals for this page, each handled and acknowledged once.
        let handled = StoredValue::new(HashSet::<String>::new());
        api::follow(
            "inbox",
            move || session.token.get().map(|_| json!({})),
            move |signals: Vec<Received>| {
                let fresh: Vec<Received> = handled.with_value(|handled| {
                    signals
                        .into_iter()
                        .filter(|signal| !handled.contains(&signal.id))
                        .collect()
                });
                if fresh.is_empty() {
                    return;
                }
                let ids: Vec<String> = fresh.iter().map(|signal| signal.id.clone()).collect();
                handled.update_value(|handled| handled.extend(ids.iter().cloned()));
                let game = id.get_value();
                for signal in fresh {
                    if signal.game == game {
                        voice.receive(signal);
                    }
                }
                spawn_local(async move {
                    _ = api::mutate::<()>("ack", json!({ "ids": ids })).await;
                });
            },
            move |failure| session.report(failure),
        );

        Room {
            present,
            online,
            voice,
            voice_peers,
        }
    }

    pub fn get() -> Room {
        expect_context()
    }
}

/// The connection dot, how many others watch, and the voice chat controls.
#[component]
pub fn PresenceBar(
    /// Account IDs of the seated players.
    #[prop(into)]
    seated: Signal<Vec<String>>,
) -> impl IntoView {
    let session = Session::get();
    let room = Room::get();
    let voice = room.voice;
    let watching = move || {
        let me = session.me();
        seated.with(|seated| {
            room.present.with(|present| {
                present
                    .iter()
                    .filter(|peer| Some(&peer.id) != me.as_ref() && !seated.contains(&peer.id))
                    .count()
            })
        })
    };
    let status = move || {
        t(if room.online.get() {
            "presence.online"
        } else {
            "presence.offline"
        })
    };
    let in_call = move || {
        matches!(
            voice.state.get(),
            VoiceState::Connecting | VoiceState::Connected
        )
    };
    let mute_label = move || {
        t(if voice.muted.get() {
            "voice.unmute"
        } else {
            "voice.mute"
        })
    };

    view! {
        <div class="presence">
            <span class="status-dot" class:online=move || room.online.get() role="img" aria-label=status title=status></span>
            <Show when=move || { watching() > 0 }>
                <small>{move || tf("presence.watching", &[("count", &watching())])}</small>
            </Show>
            <div class="voice-controls" role="group" aria-label=move || t("voice.label")>
                <Show
                    when=in_call
                    fallback=move || view! {
                        <button class="quiet" disabled=move || !voice.ready() on:click=move |_| voice.start()>
                            <crate::Icon name="phone" />{move || t("voice.start")}
                        </button>
                    }
                >
                    <button
                        class="quiet"
                        disabled=move || voice.state.get() != VoiceState::Connected
                        class:muted=move || voice.muted.get()
                        on:click=move |_| voice.toggle_mic()
                    >
                        {move || view! { <crate::Icon name=if voice.muted.get() { "microphone-slash" } else { "microphone" } /> }}
                        {mute_label}
                    </button>
                    <button class="quiet hangup" on:click=move |_| voice.stop()><crate::Icon name="phone-slash" />{move || t("voice.end")}</button>
                </Show>
                <Show when=move || room.voice_peers.with(|peers| voice.connecting(peers))>
                    <small role="status">{move || t("voice.connecting")}</small>
                </Show>
                <Show when=move || voice.state.get() == VoiceState::Error>
                    <small role="alert">{move || t("voice.micError")}</small>
                </Show>
            </div>
        </div>
    }
}

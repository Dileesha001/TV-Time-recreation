//! Accessible 48 px tick button with Seen fill, haptic feedback, and optional press-and-hold.

use dioxus::prelude::*;

#[cfg(target_arch = "wasm32")]
const HOLD_DELAY_MS: i32 = 500;

#[cfg(target_arch = "wasm32")]
fn trigger_haptic() {
    use wasm_bindgen::JsValue;

    if let Some(window) = web_sys::window() {
        let nav = window.navigator();
        if js_sys::Reflect::get(nav.as_ref(), &JsValue::from_str("vibrate"))
            .ok()
            .is_some_and(|v| v.is_function())
        {
            let _ = nav.vibrate_with_duration(15);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn trigger_haptic() {}

/// Props for [`TickButton`].
#[derive(Props, Clone, PartialEq)]
pub struct TickButtonProps {
    pub pressed: bool,
    pub aria_label: String,
    #[props(default)]
    pub text_label: Option<String>,
    pub on_tap: EventHandler<()>,
    #[props(default)]
    pub on_hold: Option<EventHandler<()>>,
}

/// Tactile >= 48 px tick button supporting mouse, touch, keyboard, and screen readers.
#[component]
pub fn TickButton(props: TickButtonProps) -> Element {
    let mut hold_seq = use_signal(|| 0_u64);
    let mut hold_fired = use_signal(|| false);

    let has_text = props.text_label.is_some();
    let base_class = match (props.pressed, has_text) {
        (true, true) => "cue-tick cue-tick-wide is-seen",
        (true, false) => "cue-tick is-seen",
        (false, true) => "cue-tick cue-tick-wide",
        (false, false) => "cue-tick",
    };

    let on_hold = props.on_hold;
    let on_tap = props.on_tap;

    rsx! {
        button {
            r#type: "button",
            class: "{base_class}",
            aria_pressed: if props.pressed { "true" } else { "false" },
            aria_label: "{props.aria_label}",
            onpointerdown: move |_| {
                hold_fired.set(false);
                if let Some(hold_handler) = on_hold {
                    let seq = *hold_seq.peek() + 1;
                    hold_seq.set(seq);
                    #[cfg(target_arch = "wasm32")]
                    {
                        spawn(async move {
                            let promise = js_sys::Promise::new(&mut |resolve, _| {
                                if let Some(w) = web_sys::window() {
                                    let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(
                                        &resolve,
                                        HOLD_DELAY_MS,
                                    );
                                }
                            });
                            let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
                            if *hold_seq.peek() == seq {
                                hold_fired.set(true);
                                trigger_haptic();
                                hold_handler.call(());
                            }
                        });
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        let _ = hold_handler;
                    }
                }
            },
            onpointerup: move |_| {
                let seq = *hold_seq.peek() + 1;
                hold_seq.set(seq);
            },
            onpointercancel: move |_| {
                let seq = *hold_seq.peek() + 1;
                hold_seq.set(seq);
                hold_fired.set(false);
            },
            onpointerleave: move |_| {
                let seq = *hold_seq.peek() + 1;
                hold_seq.set(seq);
            },
            onclick: move |evt| {
                evt.stop_propagation();
                if *hold_fired.peek() {
                    hold_fired.set(false);
                    return;
                }
                on_tap.call(());
                trigger_haptic();
            },
            if props.pressed {
                "✓"
            } else {
                "○"
            }
            if let Some(ref label) = props.text_label {
                span { "{label}" }
            }
        }
    }
}

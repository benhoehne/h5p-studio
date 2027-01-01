//! A question whose safe answer is the preset one.
//!
//! The dialog plugin of Tauri always presets the button that says yes, and its answer for a closed
//! dialog can't be told from the second button. So this asks the system by itself:
//! - macOS: Escape cancels, Return does nothing. An alert has no preset button if its first one is
//!   "Cancel".
//! - Windows: "Cancel" comes first and is preset; Escape and closing the dialog cancel.
//! - Linux: "Cancel" is preset; Escape and closing the dialog cancel.
//!
//! The button that says yes has to be chosen.
use std::sync::Arc;
use tauri::{AppHandle, WebviewWindow, WindowEvent};
use tokio::sync::Notify;

const CANCEL: &str = "Cancel";

/// Asks in a dialog of `window`. `true` only if the button `yes` was chosen.
pub async fn confirm(
    app: &AppHandle,
    window: Option<WebviewWindow>,
    title: &str,
    text: String,
    yes: &str,
) -> bool {
    let (answer, answered) = tokio::sync::oneshot::channel();
    // The system may not report the end of a dialog whose window is gone.
    let gone = Arc::new(Notify::new());
    if let Some(window) = &window {
        let gone = Arc::clone(&gone);
        window.on_window_event(move |event| {
            if matches!(event, WindowEvent::Destroyed) {
                gone.notify_one();
            }
        });
    }
    let (title, yes) = (title.to_string(), yes.to_string());
    let shown = app.run_on_main_thread(move || show(window, &title, &text, yes, answer));
    // A dialog that could not be shown, or went away without an answer, is a no.
    shown.is_ok()
        && tokio::select! {
            answer = answered => answer.unwrap_or(false),
            () = gone.notified() => false,
        }
}

#[cfg(not(target_os = "linux"))]
fn show(
    window: Option<WebviewWindow>,
    title: &str,
    text: &str,
    yes: String,
    answer: tokio::sync::oneshot::Sender<bool>,
) {
    use rfd::{AsyncMessageDialog, MessageButtons, MessageDialogResult, MessageLevel};
    let mut dialog = AsyncMessageDialog::new()
        .set_level(MessageLevel::Info)
        .set_title(title)
        .set_description(text)
        .set_buttons(MessageButtons::OkCancelCustom(CANCEL.into(), yes.clone()));
    if let Some(window) = &window {
        dialog = dialog.set_parent(window);
    }
    let result = dialog.show();
    tauri::async_runtime::spawn(async move {
        let chosen = result.await;
        let _ = answer.send(matches!(chosen, MessageDialogResult::Custom(b) if b == yes));
    });
}

#[cfg(target_os = "linux")]
fn show(
    window: Option<WebviewWindow>,
    title: &str,
    text: &str,
    yes: String,
    answer: tokio::sync::oneshot::Sender<bool>,
) {
    use gtk::prelude::*;
    use gtk::{ButtonsType, DialogFlags, MessageDialog, MessageType, ResponseType};
    let parent = window.and_then(|w| w.gtk_window().ok());
    let dialog = MessageDialog::new(
        parent.as_ref(),
        DialogFlags::MODAL | DialogFlags::DESTROY_WITH_PARENT,
        MessageType::Info,
        ButtonsType::None,
        title,
    );
    dialog.set_title(title);
    dialog.set_secondary_text(Some(text));
    let cancel = dialog.add_button(CANCEL, ResponseType::Cancel);
    dialog.add_button(&yes, ResponseType::Accept);
    dialog.set_default_response(ResponseType::Cancel);
    cancel.grab_focus();
    let answer = std::cell::Cell::new(Some(answer));
    dialog.connect_response(move |dialog, response| {
        if let Some(answer) = answer.take() {
            let _ = answer.send(response == ResponseType::Accept);
        }
        dialog.close();
    });
    dialog.show_all();
}

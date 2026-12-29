// SPDX-License-Identifier: GPL-3.0-or-later
use spotless_application::{Event, Shell};
use tauri::{AppHandle, Emitter};

/// Passes what changed on to the webview, as the events `src/ipc` listens to.
pub struct Window(pub AppHandle);

impl Shell for Window {
    fn tell(&self, event: Event) {
        let app = &self.0;
        // Fails only without a window, which has nobody to tell.
        let _ = match event {
            Event::State(state) => app.emit("player://state", state),
            Event::Queue(queue) => app.emit("player://queue", queue),
            Event::Position(position) => app.emit("player://position", position),
            Event::ImportProgress(progress) => app.emit("import://progress", progress),
            Event::ImportFinished(report) => app.emit("import://finished", report),
            Event::LibraryChanged => app.emit("library://changed", ()),
            Event::ToolsProgress(progress) => app.emit("tools://progress", progress),
        };
    }
}

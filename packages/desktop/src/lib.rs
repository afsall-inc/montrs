// بِسْمِ اللَّهِ الرَّحْمَنِ الرَّحِيم
// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
// http://www.apache.org/licenses/LICENSE-2.0
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
// Alternatively, this file is available under the MIT License:
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

use montrs_platform::{PlatformAdapter, Target};
use thiserror::Error;

/// Desktop platform adapter implementing PlatformAdapter.
///
/// Uses wry (webview) or winit + wgpu (native) depending on feature flags.
pub struct DesktopAdapter;

impl DesktopAdapter {
    pub fn new() -> Self {
        Self
    }
}

impl Default for DesktopAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl PlatformAdapter for DesktopAdapter {
    fn target(&self) -> Target {
        Target::Desktop
    }

    fn open_url(&self, url: &str) {
        if let Err(e) = open::that(url) {
            eprintln!("Failed to open URL '{url}': {e}");
        }
    }

    fn set_title(&self, _title: &str) {
        // Title is set at window creation time via run_webview / run_native
    }

    fn set_size(&self, _width: u32, _height: u32) {
        // Size is set at window creation time
    }

    fn description(&self) -> &'static str {
        "Desktop platform (wry webview or winit + wgpu native)"
    }
}

/// Launch a desktop application with the given HTML content.
#[cfg(feature = "webview")]
pub fn run_webview(title: &str, html: &str) -> Result<(), DesktopError> {
    run_webview_inner(title, WebviewSource::Html(html.to_string()))
}

/// Launch a desktop window that loads a URL (typically the dev server or a
/// bundled static site served over loopback).
#[cfg(feature = "webview")]
pub fn run_webview_at(title: &str, url: &str) -> Result<(), DesktopError> {
    run_webview_inner(title, WebviewSource::Url(url.to_string()))
}

/// Where the webview gets its content from.
#[cfg(feature = "webview")]
enum WebviewSource {
    Html(String),
    Url(String),
}

/// wry 0.43 no longer ships an event loop: the window and webview are created
/// inside winit's `resumed` callback, and the window is leaked so the webview
/// can borrow it for `'static`.
#[cfg(feature = "webview")]
struct WebviewApp {
    title: String,
    source: Option<WebviewSource>,
    window: Option<&'static winit::window::Window>,
    webview: Option<wry::WebView>,
    error: Option<DesktopError>,
}

#[cfg(feature = "webview")]
impl winit::application::ApplicationHandler for WebviewApp {
    fn resumed(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        if self.window.is_some() || self.error.is_some() {
            return;
        }
        let Some(source) = self.source.take() else {
            return;
        };
        let attributes = winit::window::Window::default_attributes()
            .with_title(self.title.clone());
        let window = match event_loop.create_window(attributes) {
            Ok(window) => window,
            Err(e) => {
                self.error = Some(DesktopError::Window(e.to_string()));
                event_loop.exit();
                return;
            }
        };
        let window: &'static winit::window::Window =
            Box::leak(Box::new(window));

        let builder = wry::WebViewBuilder::new(window);
        let builder = match source {
            WebviewSource::Html(html) => builder.with_html(html),
            WebviewSource::Url(url) => builder.with_url(url),
        };
        match builder.build() {
            Ok(webview) => {
                self.window = Some(window);
                self.webview = Some(webview);
            }
            Err(e) => {
                self.error = Some(DesktopError::WebView(e.into()));
                event_loop.exit();
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &winit::event_loop::ActiveEventLoop,
        _window_id: winit::window::WindowId,
        event: winit::event::WindowEvent,
    ) {
        if matches!(event, winit::event::WindowEvent::CloseRequested) {
            event_loop.exit();
        }
    }
}

#[cfg(feature = "webview")]
fn run_webview_inner(
    title: &str,
    source: WebviewSource,
) -> Result<(), DesktopError> {
    let event_loop = winit::event_loop::EventLoop::new()?;
    event_loop.set_control_flow(winit::event_loop::ControlFlow::Wait);
    let mut app = WebviewApp {
        title: title.to_string(),
        source: Some(source),
        window: None,
        webview: None,
        error: None,
    };
    event_loop.run_app(&mut app)?;
    match app.error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// Launch a native desktop application with the montrs-renderer.
#[cfg(feature = "native")]
pub fn run_native(
    title: &str,
    renderer: &mut dyn montrs_renderer::Renderer,
) -> Result<(), DesktopError> {
    // winit 0.30 removed the closure-based event loop: window creation and
    // event handling live in `ApplicationHandler`, mirroring `WebviewApp`.
    struct NativeApp<'a> {
        title: String,
        renderer: &'a mut dyn montrs_renderer::Renderer,
        window: Option<std::sync::Arc<winit::window::Window>>,
        error: Option<DesktopError>,
    }

    impl winit::application::ApplicationHandler for NativeApp<'_> {
        fn resumed(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
            if self.window.is_some() || self.error.is_some() {
                return;
            }
            let attributes = winit::window::Window::default_attributes()
                .with_title(self.title.clone());
            match event_loop.create_window(attributes) {
                Ok(window) => {
                    self.window = Some(std::sync::Arc::new(window));
                }
                Err(e) => {
                    self.error = Some(DesktopError::Window(e.to_string()));
                    event_loop.exit();
                }
            }
        }

        fn window_event(
            &mut self,
            event_loop: &winit::event_loop::ActiveEventLoop,
            _window_id: winit::window::WindowId,
            event: winit::event::WindowEvent,
        ) {
            match event {
                winit::event::WindowEvent::CloseRequested => {
                    event_loop.exit();
                }
                winit::event::WindowEvent::RedrawRequested => {
                    if let Some(window) = &self.window {
                        let size = window.inner_size();
                        let viewport = montrs_renderer::Viewport::new(
                            size.width as f32,
                            size.height as f32,
                            1.0,
                        );
                        self.renderer.begin(&viewport);
                        self.renderer.finish();
                        window.request_redraw();
                    }
                }
                _ => {}
            }
        }
    }

    let event_loop = winit::event_loop::EventLoop::new()?;
    event_loop.set_control_flow(winit::event_loop::ControlFlow::Poll);
    let mut app = NativeApp {
        title: title.to_string(),
        renderer,
        window: None,
        error: None,
    };
    event_loop.run_app(&mut app)?;
    match app.error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

#[derive(Debug, Error)]
pub enum DesktopError {
    #[error("WebView error: {0}")]
    WebView(#[from] Box<dyn std::error::Error + Send + Sync>),
    #[error("Window error: {0}")]
    Window(String),
    #[error("Event loop error: {0}")]
    EventLoop(String),
}

#[cfg(feature = "webview")]
impl From<wry::Error> for DesktopError {
    fn from(e: wry::Error) -> Self {
        DesktopError::WebView(e.into())
    }
}

#[cfg(any(feature = "webview", feature = "native"))]
impl From<winit::error::EventLoopError> for DesktopError {
    fn from(e: winit::error::EventLoopError) -> Self {
        DesktopError::EventLoop(e.to_string())
    }
}

#[cfg(any(feature = "webview", feature = "native"))]
impl From<winit::error::OsError> for DesktopError {
    fn from(e: winit::error::OsError) -> Self {
        DesktopError::Window(e.to_string())
    }
}

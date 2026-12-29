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

/// Mobile platform adapter implementing PlatformAdapter.
///
/// For now, this is a stub that provides the adapter interface. Real
/// Android/iOS native bridges will be added in future releases.
pub struct MobileAdapter {
    target: Target,
}

impl MobileAdapter {
    pub fn new(target: Target) -> Self {
        debug_assert!(
            target.is_mobile(),
            "MobileAdapter requires a mobile target"
        );
        Self { target }
    }
}

impl PlatformAdapter for MobileAdapter {
    fn target(&self) -> Target {
        self.target
    }

    fn open_url(&self, _url: &str) {
        // Stub — will use Android Intents / iOS UIApplication
    }

    fn set_title(&self, _title: &str) {
        // Stub — will set native window title
    }

    fn set_size(&self, _width: u32, _height: u32) {
        // Stub — mobile sizes are fixed by device
    }

    fn description(&self) -> &'static str {
        "Mobile platform"
    }
}

/// Launch a mobile application with the given HTML content.
///
/// wry 0.43 ships no event loop, so the window and webview are created inside
/// winit's `resumed` callback and the window is leaked to satisfy the
/// webview's `'static` borrow.
#[cfg(feature = "webview")]
pub fn run_webview(title: &str, html: &str) -> Result<(), MobileError> {
    run_webview_inner(title, Some(html.to_string()), None)
}

/// Launch a mobile window that loads a URL (the dev server, or a loopback
/// server hosting the built site).
#[cfg(feature = "webview")]
pub fn run_webview_at(title: &str, url: &str) -> Result<(), MobileError> {
    run_webview_inner(title, None, Some(url.to_string()))
}

#[cfg(feature = "webview")]
struct Shell {
    title: String,
    html: Option<String>,
    url: Option<String>,
    window: Option<&'static winit::window::Window>,
    webview: Option<wry::WebView>,
    error: Option<MobileError>,
}

#[cfg(feature = "webview")]
impl winit::application::ApplicationHandler for Shell {
    fn resumed(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        if self.window.is_some() || self.error.is_some() {
            return;
        }
        let attributes = winit::window::Window::default_attributes()
            .with_title(self.title.clone());
        let window = match event_loop.create_window(attributes) {
            Ok(window) => window,
            Err(e) => {
                self.error = Some(MobileError::Generic(e.to_string()));
                event_loop.exit();
                return;
            }
        };
        let window: &'static winit::window::Window =
            Box::leak(Box::new(window));

        let builder = wry::WebViewBuilder::new(window);
        let builder = match (&self.html, &self.url) {
            (Some(html), _) => builder.with_html(html.clone()),
            (_, Some(url)) => builder.with_url(url.clone()),
            _ => return,
        };
        match builder.build() {
            Ok(webview) => {
                self.window = Some(window);
                self.webview = Some(webview);
            }
            Err(e) => {
                self.error = Some(MobileError::WebView(e.into()));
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
    html: Option<String>,
    url: Option<String>,
) -> Result<(), MobileError> {
    let event_loop = winit::event_loop::EventLoop::new()?;
    event_loop.set_control_flow(winit::event_loop::ControlFlow::Wait);
    let mut shell = Shell {
        title: title.to_string(),
        html,
        url,
        window: None,
        webview: None,
        error: None,
    };
    event_loop.run_app(&mut shell)?;
    match shell.error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// Launch a native mobile application with the montrs-renderer.
#[cfg(feature = "native")]
pub fn run_native(title: &str) -> Result<(), MobileError> {
    struct Native {
        title: String,
        window: Option<&'static winit::window::Window>,
    }

    impl winit::application::ApplicationHandler for Native {
        fn resumed(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
            if self.window.is_some() {
                return;
            }
            let attributes = winit::window::Window::default_attributes()
                .with_title(self.title.clone());
            if let Ok(window) = event_loop.create_window(attributes) {
                self.window = Some(Box::leak(Box::new(window)));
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

    let event_loop = winit::event_loop::EventLoop::new()?;
    event_loop.set_control_flow(winit::event_loop::ControlFlow::Wait);
    let mut native = Native {
        title: title.to_string(),
        window: None,
    };
    event_loop.run_app(&mut native)?;
    Ok(())
}

#[derive(Debug, Error)]
pub enum MobileError {
    #[error("Mobile error: {0}")]
    Generic(String),
    #[error("WebView error: {0}")]
    WebView(#[from] Box<dyn std::error::Error + Send + Sync>),
    #[error("Event loop error: {0}")]
    EventLoop(String),
}

#[cfg(feature = "webview")]
impl From<wry::Error> for MobileError {
    fn from(e: wry::Error) -> Self {
        MobileError::WebView(e.into())
    }
}

#[cfg(any(feature = "webview", feature = "native"))]
impl From<winit::error::EventLoopError> for MobileError {
    fn from(e: winit::error::EventLoopError) -> Self {
        MobileError::EventLoop(e.to_string())
    }
}

#[cfg(any(feature = "webview", feature = "native"))]
impl From<winit::error::OsError> for MobileError {
    fn from(e: winit::error::OsError) -> Self {
        MobileError::Generic(e.to_string())
    }
}

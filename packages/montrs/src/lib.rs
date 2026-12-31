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

//! The MontRS Framework - A full-stack Rust framework.

#[cfg(feature = "three-d")]
pub use montrs_3d as three_d;
#[cfg(feature = "agent")]
pub use montrs_agent as agent;
#[cfg(feature = "cad")]
pub use montrs_cad as cad;
#[cfg(feature = "cli")]
pub use montrs_cli as cli;
#[cfg(feature = "command")]
pub use montrs_command as command;
#[cfg(feature = "content")]
pub use montrs_content as content;
pub use montrs_core as core;
#[cfg(feature = "desktop")]
pub use montrs_desktop as desktop;
#[cfg(feature = "env")]
pub use montrs_env as env;
#[cfg(feature = "fluid")]
pub use montrs_fluid as fluid;
#[cfg(feature = "haptics")]
pub use montrs_haptics as haptics;
#[cfg(feature = "hotkeys")]
pub use montrs_hotkeys_core as hotkeys;
#[cfg(feature = "hotkeys-web")]
pub use montrs_hotkeys_web as hotkeys_web;
#[cfg(feature = "i18n")]
pub use montrs_i18n as i18n;
#[cfg(feature = "icons")]
pub use montrs_icons as icons;
#[cfg(feature = "image")]
pub use montrs_image_core as image;
#[cfg(feature = "image-optimizer")]
pub use montrs_image_optimizer as image_optimizer;
#[cfg(feature = "lang")]
pub use montrs_lang as lang;
#[cfg(feature = "log")]
pub use montrs_log as log;
#[cfg(feature = "mobile")]
pub use montrs_mobile as mobile;
#[cfg(feature = "modeling")]
pub use montrs_modeling as modeling;
#[cfg(feature = "motion")]
pub use montrs_motion as motion;
#[cfg(feature = "orm")]
pub use montrs_orm as orm;
pub use montrs_platform as platform;
#[cfg(feature = "print")]
pub use montrs_print as print;
#[cfg(feature = "renderer")]
pub use montrs_renderer as renderer;
#[cfg(feature = "state")]
pub use montrs_state as state;
#[cfg(feature = "table")]
pub use montrs_table_core as table;
#[cfg(feature = "test")]
pub use montrs_test as test;
#[cfg(feature = "ui")]
pub use montrs_ui as ui;
#[cfg(feature = "utils")]
pub use montrs_utils as utils;
#[cfg(feature = "validator")]
pub use montrs_validator as validator;
#[cfg(feature = "wasm")]
pub use montrs_wasm as wasm;
#[cfg(feature = "web")]
pub use montrs_web as web;

/// A convenience plate for importing the most commonly used types and traits.
#[allow(ambiguous_glob_reexports)]
pub mod prelude {
    #[cfg(feature = "content")]
    pub use montrs_content::*;
    pub use montrs_core::*;
    #[cfg(feature = "haptics")]
    pub use montrs_haptics::{HapticsConfig, HapticsProvider, ImpactStyle};
    #[cfg(feature = "hotkeys")]
    pub use montrs_hotkeys_core::*;
    #[cfg(feature = "hotkeys-web")]
    pub use montrs_hotkeys_web::*;
    #[cfg(feature = "icons")]
    pub use montrs_icons::*;
    #[cfg(feature = "motion")]
    pub use montrs_motion::*;
    #[cfg(feature = "orm")]
    pub use montrs_orm::*;
    #[cfg(feature = "state")]
    pub use montrs_state::*;
    #[cfg(feature = "table")]
    pub use montrs_table_core::*;
    #[cfg(feature = "ui")]
    pub use montrs_ui::prelude::*;
    // montrs_validator is a proc-macro crate, we re-export its main macro
    #[cfg(feature = "validator")]
    pub use montrs_validator::Validator;
}

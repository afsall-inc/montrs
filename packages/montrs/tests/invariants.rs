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

//! Invariant tests for the montrs facade crate.
//!
//! Validates the invariants defined in `docs/invariants.md`:
//! - Clean Re-exports: public API of core packages re-exported
//! - Minimal Logic: acts primarily as a facade

#[test]
fn test_core_re_export() {
    // `core` is a module re-export; verify it resolves at compile time.
    fn _assert_module() {
        let _ = montrs::core::Target::Web;
    }
}

#[test]
fn test_prelude_imports() {
    let _ = montrs::prelude::Target::Web;
}

#[test]
fn test_core_module_exists() {
    // Verify the core module re-export resolves to the platform Target type.
    let _t: montrs::core::Target = montrs::core::Target::Web;
}

#[test]
fn test_platform_and_feature_modules_reexport() {
    let _ = montrs::platform::Target::Web;
    let _ = std::any::type_name::<montrs::platform::Target>();
    #[cfg(feature = "agent")]
    let _ = std::any::type_name::<montrs::agent::AgentManager>();
    #[cfg(feature = "cli")]
    let _ = std::any::type_name::<montrs::cli::MontrsCli>();
    #[cfg(feature = "env")]
    let _ = std::any::type_name::<montrs::env::Environment>();
    #[cfg(feature = "i18n")]
    let _ = std::any::type_name::<montrs::i18n::Direction>();
    #[cfg(feature = "log")]
    let _ = std::any::type_name::<montrs::log::StructuredLog>();
    #[cfg(feature = "utils")]
    let _ = montrs::utils::to_kebab_case("HelloWorld");
    #[cfg(feature = "web")]
    let _ = std::any::type_name::<montrs::web::WebAdapter>();
    #[cfg(feature = "command")]
    let _ = montrs::command::Command::new("demo", "Demo");
    #[cfg(feature = "state")]
    let _ = montrs::state::StateError::GuardRejected;
}

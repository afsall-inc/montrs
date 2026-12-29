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

//! Framework Invariants & Documentation
//!
//! This module embeds core framework invariants and guides directly into the binary.
//! This ensures that the agent always has access to the fundamental rules of the framework,
//! even when a local `.agent` folder is missing or when the package is distributed via crates.io.
//!
//! ### 🛠️ Adding a New Package
//! When adding a new package to the MontRS framework:
//! 1. Create `packages/<name>/docs/invariants.md`.
//! 2. Add a new `pub const <NAME>_INVARIANTS` below using `include_str!`.
//! 3. Update `get_framework_invariants()` to include the new invariants.
//! 4. (Optional) If the package has specialized workflows, add them to `docs/agent/workflows/` and embed them here.

pub const CORE_INVARIANTS: &str =
    include_str!("../../../packages/core/docs/invariants.md");
pub const AGENT_INVARIANTS: &str =
    include_str!("../../../packages/agent/docs/invariants.md");
pub const CLI_INVARIANTS: &str =
    include_str!("../../../packages/cli/docs/invariants.md");
pub const ORM_INVARIANTS: &str =
    include_str!("../../../packages/orm/docs/invariants.md");
pub const VALIDATOR_INVARIANTS: &str =
    include_str!("../../../packages/validator/docs/invariants.md");
pub const TEST_INVARIANTS: &str =
    include_str!("../../../packages/test/docs/invariants.md");
pub const UTILS_INVARIANTS: &str =
    include_str!("../../../packages/utils/docs/invariants.md");
pub const FMT_INVARIANTS: &str =
    include_str!("../../../packages/fmt/docs/invariants.md");
pub const BENCH_INVARIANTS: &str =
    include_str!("../../../packages/bench/docs/invariants.md");
pub const MONTRS_INVARIANTS: &str =
    include_str!("../../../packages/montrs/docs/invariants.md");
pub const HAPTICS_INVARIANTS: &str =
    include_str!("../../../packages/haptics/docs/invariants.md");
pub const AGENTIGNORE_INVARIANTS: &str =
    include_str!("../../../packages/agentignore/docs/invariants.md");
pub const STATE_INVARIANTS: &str =
    include_str!("../../../packages/state/docs/invariants.md");
pub const CONTENT_INVARIANTS: &str =
    include_str!("../../../packages/content/docs/invariants.md");
pub const TABLE_CORE_INVARIANTS: &str =
    include_str!("../../../packages/table-core/docs/invariants.md");
pub const HOTKEYS_CORE_INVARIANTS: &str =
    include_str!("../../../packages/hotkeys-core/docs/invariants.md");
pub const HOTKEYS_WEB_INVARIANTS: &str =
    include_str!("../../../packages/hotkeys-web/docs/invariants.md");
pub const IMAGE_CORE_INVARIANTS: &str =
    include_str!("../../../packages/image-core/docs/invariants.md");
pub const IMAGE_OPTIMIZER_INVARIANTS: &str =
    include_str!("../../../packages/image-optimizer/docs/invariants.md");
pub const COMMAND_INVARIANTS: &str =
    include_str!("../../../packages/command/docs/invariants.md");
pub const MONTRS_3D_INVARIANTS: &str =
    include_str!("../../../packages/montrs-3d/docs/invariants.md");
pub const MONTRS_FLUID_INVARIANTS: &str =
    include_str!("../../../packages/montrs-fluid/docs/invariants.md");

pub const AGENT_INDEX: &str = include_str!("../../../docs/agent/index.md");
pub const APP_DEVELOPER_PROMPT: &str =
    include_str!("../../../docs/agent/app-developer-prompt.md");
pub const FRAMEWORK_CONTRIBUTOR_PROMPT: &str =
    include_str!("../../../docs/agent/framework-contributor-prompt.md");
pub const APP_DEVELOPER_RULE: &str =
    include_str!("../../../.agent/rules/app-developer.md");
pub const FRAMEWORK_CONTRIBUTOR_RULE: &str =
    include_str!("../../../.agent/rules/framework-contributor.md");
pub const FIXING_ERRORS_WORKFLOW: &str =
    include_str!("../../../docs/agent/workflows/fixing-errors.md");
pub const ADDING_FEATURES_WORKFLOW: &str =
    include_str!("../../../docs/agent/workflows/adding-features.md");

pub const SKILLS_GUIDE: &str = include_str!("../../../docs/agent/skills.md");
pub const SKILL_DATABASE_SETUP: &str =
    include_str!("../../../packages/orm/skills/database-setup.toml");
pub const SKILL_TESTING: &str =
    include_str!("../../../packages/test/skills/testing.toml");
pub const SKILL_DEPLOYMENT: &str =
    include_str!("../../../packages/build/skills/deployment.toml");
pub const SKILL_HAPTICS_SETUP: &str =
    include_str!("../../../packages/haptics/skills/haptics-setup.toml");

pub const PRDOC_GUIDE: &str =
    include_str!("../../../docs/contributor/prdoc.md");
pub const PRDOC_TEMPLATE: &str =
    include_str!("../../../templates/prdoc/prdoc.md");

pub fn get_framework_invariants()
-> std::collections::HashMap<&'static str, &'static str> {
    let mut m = std::collections::HashMap::new();
    m.insert("core", CORE_INVARIANTS);
    m.insert("agent", AGENT_INVARIANTS);
    m.insert("cli", CLI_INVARIANTS);
    m.insert("orm", ORM_INVARIANTS);
    m.insert("validator", VALIDATOR_INVARIANTS);
    m.insert("test", TEST_INVARIANTS);
    m.insert("utils", UTILS_INVARIANTS);
    m.insert("fmt", FMT_INVARIANTS);
    m.insert("bench", BENCH_INVARIANTS);
    m.insert("montrs", MONTRS_INVARIANTS);
    m.insert("haptics", HAPTICS_INVARIANTS);
    m.insert("agentignore", AGENTIGNORE_INVARIANTS);
    m.insert("state", STATE_INVARIANTS);
    m.insert("content", CONTENT_INVARIANTS);
    m.insert("table-core", TABLE_CORE_INVARIANTS);
    m.insert("hotkeys-core", HOTKEYS_CORE_INVARIANTS);
    m.insert("hotkeys-web", HOTKEYS_WEB_INVARIANTS);
    m.insert("image-core", IMAGE_CORE_INVARIANTS);
    m.insert("image-optimizer", IMAGE_OPTIMIZER_INVARIANTS);
    m.insert("command", COMMAND_INVARIANTS);
    m.insert("montrs-3d", MONTRS_3D_INVARIANTS);
    m.insert("montrs-fluid", MONTRS_FLUID_INVARIANTS);
    m
}

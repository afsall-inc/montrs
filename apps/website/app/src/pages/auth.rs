// بِسْمِ اللَّهِ الرَّحْمَنِ الرَّحِيم
// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT

use crate::{
    components::{CodePanel, CommandTable, DocSection, PageHeader},
    content::*,
    highlight::highlight_rust,
};
use leptos::prelude::*;

#[component]
pub fn Auth() -> impl IntoView {
    view! {
        <div class="page-container py-12">
            <PageHeader
                eyebrow="Full-stack"
                title="Auth"
                lead="A plugin-based authentication framework in pure Rust: email/password, OAuth, 2FA, sessions, organizations, API keys, and RBAC behind one axum router."
            />

            <div class="mb-10 grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
                {[
                    ("Email & password", "Sign-up, sign-in, password reset, email verification, and hashed passwords."),
                    ("OAuth", "30+ providers including GitHub, Google, Apple, and Discord."),
                    ("Two-factor", "Time-based one-time passwords (TOTP) via the 2FA plugin."),
                    ("Sessions", "Secure tokens with configurable backends, expiry, and refresh."),
                    ("Organizations & RBAC", "Roles and permissions checked at route loaders and actions."),
                    ("API keys", "Programmatic access with scoped keys and key management."),
                ]
                    .into_iter()
                    .map(|(title, desc)| {
                        view! {
                            <div class="showcase-card p-5">
                                <p class="font-semibold text-foreground">{title}</p>
                                <p class="mt-2 text-sm leading-6 text-muted-foreground">{desc}</p>
                            </div>
                        }
                    })
                    .collect::<Vec<_>>()}
            </div>

            <div class="max-w-4xl">
                <DocSection id="quickstart" title="Quick start">
                    <p>
                        "Build "
                        <span class="font-mono text-xs text-foreground">"MontrsAuth"</span>
                        " with a secret, a database adapter, and the plugins you need, then mount its axum router:"
                    </p>
                    <CodePanel
                        title="auth.rs"
                        html=highlight_rust(AUTH_SNIPPET)
                        copy=AUTH_SNIPPET.to_string()
                    />
                </DocSection>

                <DocSection id="architecture" title="Architecture">
                    <CommandTable rows=&[
                        ("MontrsAuth::builder()", "Assemble config, database adapter, and AuthPlugin implementations."),
                        ("AuthConfig", "Secret, base_url, and auth settings."),
                        ("DatabaseAdapter", "Storage-agnostic trait; MemoryDatabaseAdapter for dev, PostgreSQL/MySQL for production."),
                        ("AuthPlugin", "Optional feature modules (2FA, OAuth providers, organizations, API keys, ...)."),
                        ("axum_router()", "Mounts the core routes and enabled plugin routes on an axum Router."),
                    ] />
                    <p>
                        "Auth serves JSON APIs only. UI components live in "
                        <span class="font-mono text-xs text-foreground">"montrs-ui"</span>
                        ", and rendering stays with your Leptos app."
                    </p>
                </DocSection>

                <DocSection id="security" title="Security notes">
                    <ul class="space-y-2">
                        {[
                            "Always validate input before authentication operations.",
                            "Keep session tokens confidential; sessions expire and refresh automatically.",
                            "Password hashing uses a configurable algorithm (default: argon2).",
                            "Check RBAC permissions at the route level (loaders/actions), not in views.",
                        ]
                            .into_iter()
                            .map(|item| {
                                view! {
                                    <li class="flex gap-2.5">
                                        <span class="mt-2 h-1.5 w-1.5 shrink-0 rounded-full bg-primary" />
                                        <span>{item}</span>
                                    </li>
                                }
                            })
                            .collect::<Vec<_>>()}
                    </ul>
                </DocSection>

                <DocSection id="more" title="Related">
                    <p>
                        "Explore "
                        <a href="/packages" class="font-medium text-primary hover:underline">"montrs-auth in the package catalog"</a>
                        " or read the "
                        <a href="/docs" class="font-medium text-primary hover:underline">"framework guide"</a>
                        "."
                    </p>
                </DocSection>
            </div>
        </div>
    }
}

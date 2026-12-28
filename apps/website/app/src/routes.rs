// بِسْمِ اللَّهِ الرَّحْمَنِ الرَّحِيم
// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT

use crate::pages::*;
use async_trait::async_trait;
use leptos::prelude::*;
use montrs_core::*;

pub struct HomeView;
impl RouteView for HomeView {
    fn render(&self) -> impl IntoView {
        view! { <Home /> }
    }
}

pub struct DocsView;
impl RouteView for DocsView {
    fn render(&self) -> impl IntoView {
        view! { <Docs /> }
    }
}

pub struct DemosView;
impl RouteView for DemosView {
    fn render(&self) -> impl IntoView {
        view! { <Demos /> }
    }
}

pub struct PackagesView;
impl RouteView for PackagesView {
    fn render(&self) -> impl IntoView {
        view! { <Packages /> }
    }
}

view_route! { HomeRoute, "/", HomeView }
view_route! { DocsRoute, "/docs", DocsView }
view_route! { DemosRoute, "/demos", DemosView }
view_route! { PackagesRoute, "/packages", PackagesView }

pub struct WebsitePlate;

#[async_trait]
impl<C: AppConfig + 'static> Plate<C> for WebsitePlate {
    fn name(&self) -> &'static str {
        "website"
    }

    fn description(&self) -> &'static str {
        "MontRS website — montrs.com"
    }

    fn dependencies(&self) -> Vec<&'static str> {
        vec![]
    }

    async fn init(
        &self,
        _ctx: &mut PlateContext<C>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    fn register_routes(&self, router: &mut Router<C>) {
        router.register(HomeRoute);
        router.register(DocsRoute);
        router.register(DemosRoute);
        router.register(PackagesRoute);
    }
}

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

pub struct FoundationsView;
impl RouteView for FoundationsView {
    fn render(&self) -> impl IntoView {
        view! { <Foundations /> }
    }
}

pub struct RouterView;
impl RouteView for RouterView {
    fn render(&self) -> impl IntoView {
        view! { <Router /> }
    }
}

pub struct CliView;
impl RouteView for CliView {
    fn render(&self) -> impl IntoView {
        view! { <Cli /> }
    }
}

pub struct TestingView;
impl RouteView for TestingView {
    fn render(&self) -> impl IntoView {
        view! { <Testing /> }
    }
}

pub struct RuntimeView;
impl RouteView for RuntimeView {
    fn render(&self) -> impl IntoView {
        view! { <Runtime /> }
    }
}

pub struct AiKitView;
impl RouteView for AiKitView {
    fn render(&self) -> impl IntoView {
        view! { <AiKit /> }
    }
}

pub struct AuthView;
impl RouteView for AuthView {
    fn render(&self) -> impl IntoView {
        view! { <Auth /> }
    }
}

pub struct ModelingView;
impl RouteView for ModelingView {
    fn render(&self) -> impl IntoView {
        view! { <Modeling /> }
    }
}

pub struct UiView;
impl RouteView for UiView {
    fn render(&self) -> impl IntoView {
        view! { <Ui /> }
    }
}

pub struct ComponentsView;
impl RouteView for ComponentsView {
    fn render(&self) -> impl IntoView {
        view! { <Components /> }
    }
}

pub struct BlocksView;
impl RouteView for BlocksView {
    fn render(&self) -> impl IntoView {
        view! { <Blocks /> }
    }
}

pub struct IconsView;
impl RouteView for IconsView {
    fn render(&self) -> impl IntoView {
        view! { <Icons /> }
    }
}

pub struct MotionView;
impl RouteView for MotionView {
    fn render(&self) -> impl IntoView {
        view! { <Motion /> }
    }
}

pub struct ThemesView;
impl RouteView for ThemesView {
    fn render(&self) -> impl IntoView {
        view! { <Themes /> }
    }
}

pub struct BackgroundsView;
impl RouteView for BackgroundsView {
    fn render(&self) -> impl IntoView {
        view! { <Backgrounds /> }
    }
}

pub struct TemplatesView;
impl RouteView for TemplatesView {
    fn render(&self) -> impl IntoView {
        view! { <Templates /> }
    }
}

pub struct PackagesView;
impl RouteView for PackagesView {
    fn render(&self) -> impl IntoView {
        view! { <Packages /> }
    }
}

pub struct DemosView;
impl RouteView for DemosView {
    fn render(&self) -> impl IntoView {
        view! { <Demos /> }
    }
}

view_route! { HomeRoute, "/", HomeView }
view_route! { DocsRoute, "/docs", DocsView }
view_route! { FoundationsRoute, "/foundations", FoundationsView }
view_route! { RouterRoute, "/router", RouterView }
view_route! { CliRoute, "/cli", CliView }
view_route! { TestingRoute, "/testing", TestingView }
view_route! { RuntimeRoute, "/runtime", RuntimeView }
view_route! { AiKitRoute, "/ai", AiKitView }
view_route! { AuthRoute, "/auth", AuthView }
view_route! { ModelingRoute, "/modeling", ModelingView }
view_route! { UiRoute, "/ui", UiView }
view_route! { ComponentsRoute, "/ui/components", ComponentsView }
view_route! { BlocksRoute, "/ui/blocks", BlocksView }
view_route! { IconsRoute, "/ui/icons", IconsView }
view_route! { MotionRoute, "/ui/motion", MotionView }
view_route! { ThemesRoute, "/ui/themes", ThemesView }
view_route! { BackgroundsRoute, "/ui/backgrounds", BackgroundsView }
view_route! { TemplatesRoute, "/templates", TemplatesView }
view_route! { PackagesRoute, "/packages", PackagesView }
view_route! { DemosRoute, "/demos", DemosView }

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
        router.register(FoundationsRoute);
        router.register(RouterRoute);
        router.register(CliRoute);
        router.register(TestingRoute);
        router.register(RuntimeRoute);
        router.register(AiKitRoute);
        router.register(AuthRoute);
        router.register(ModelingRoute);
        router.register(UiRoute);
        router.register(ComponentsRoute);
        router.register(BlocksRoute);
        router.register(IconsRoute);
        router.register(MotionRoute);
        router.register(ThemesRoute);
        router.register(BackgroundsRoute);
        router.register(TemplatesRoute);
        router.register(PackagesRoute);
        router.register(DemosRoute);
    }
}

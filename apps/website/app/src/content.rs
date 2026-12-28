// بِسْمِ اللَّهِ الرَّحْمَنِ الرَّحِيم
// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Shared code snippets and terminal examples used across the docs and guide
//! pages, so every page presents the same material.

pub const QUICKSTART_CMDS: &str = r#"# 1. install the MontRS CLI
cargo install --git https://github.com/afsall-inc/montrs --package montrs-cli

# 2. create a project from a template
montrs new my-app --template default

# 3. move into the project and install its tools
cd my-app
montrs i              # alias for: montrs install

# 4. start the dev server (http://127.0.0.1:3000)
montrs serve

# 5. build for production
montrs build --release"#;

pub const PROJECT_TREE: &str = r#"my-app/
├── Cargo.toml
├── montrs.toml          # project, serve, deploy, tasks, tools
├── style/main.css       # Tailwind v4 entry
├── src/
│   ├── lib.rs           # AppConfig + build_spec()
│   ├── routes.rs        # view_route! + Plate
│   └── pages/
└── .agent/              # agent.json, tools.json, errorfiles/, rules/"#;

pub const MONTRS_TOML: &str = r#"[project]
name = "my-app"
version = "0.1.0"

[serve]
site-addr = "127.0.0.1:3000"
reload-port = 3001
site-root = "target/site"
output-name = "front"

[deploy]
mode = "production"
target = "ssr"

[tasks]
dev = "montrs serve"
build = "montrs build"
test = "montrs test"
fmt = "montrs fmt""#;

pub const APPSPEC_SNIPPET: &str = r#"use montrs_core::{AppConfig, AppSpec, Target};

pub fn build_spec() -> AppSpec<MyConfig> {
    let mut spec = AppSpec::new(MyConfig, MyEnv)
        .with_target(Target::Web)
        .with_plate(WebsitePlate);
    WebsitePlate.register_routes(&mut spec.router);
    spec
}"#;

pub const ROUTER_SNIPPET: &str = r#"use montrs_core::{Plate, Router, view_route};

view_route! { HomeRoute, "/", HomeView }
view_route! { UserRoute, "/users/:id", UserView }

pub struct AppPlate;

impl<C: AppConfig + 'static> Plate<C> for AppPlate {
    fn name(&self) -> &'static str { "app" }

    fn register_routes(&self, router: &mut Router<C>) {
        router.register(HomeRoute);
        router.register(UserRoute);
    }
}

// In the app shell:
// <RouterOutlet::<MyConfig>() />"#;

pub const ROUTE_TRAIT_SNIPPET: &str = r#"pub trait Route<C: AppConfig>: Send + Sync + 'static {
    type Params: RouteParams;
    type Loader: RouteLoader<Self::Params, C>;
    type Action: RouteAction<Self::Params, C>;
    type View: RouteView;

    fn path() -> &'static str;
    fn loader(&self) -> Self::Loader;
    fn action(&self) -> Self::Action;
    fn view(&self) -> Self::View;
}"#;

pub const PARAMS_SNIPPET: &str = r#"#[derive(Serialize, Deserialize)]
pub struct UserParams {
    pub id: String,
}
impl RouteParams for UserParams {}"#;

pub const LOADER_SNIPPET: &str = r#"#[async_trait]
impl RouteLoader<UserParams, MyConfig> for UserLoader {
    type Output = User;
    async fn load(
        &self,
        ctx: RouteContext<'_, MyConfig>,
        params: UserParams,
    ) -> Result<Self::Output, RouteError> {
        let user = ctx.db().get_user(&params.id).await?;
        Ok(user)
    }
}"#;

pub const ACTION_SNIPPET: &str = r#"#[async_trait]
impl RouteAction<UserParams, MyConfig> for UpdateUserAction {
    type Input = UpdateUserInput;
    type Output = User;
    async fn act(
        &self,
        ctx: RouteContext<'_, MyConfig>,
        params: UserParams,
        input: Self::Input,
    ) -> Result<Self::Output, RouteError> {
        let user = ctx.db().update_user(&params.id, input).await?;
        Ok(user)
    }
}"#;

pub const VIEW_SNIPPET: &str = r#"impl RouteView for UserView {
    fn render(&self) -> impl IntoView {
        view! { <UserPage /> }
    }
}"#;

pub const TEST_SNIPPET: &str = r#"use montrs_test::unit::expect;

#[test]
fn totals_are_deterministic() {
    expect(1 + 1).to_equal(2);
    expect(vec![1, 2, 3]).to_contain(&2);
    expect(true).to_be_true();
    expect(1).not().to_equal(2);
}"#;

pub const TABLE_TEST_SNIPPET: &str = r#"use montrs_test::table_test;

fn add(a: i32, b: i32) -> i32 { a + b }

table_test! {
    name: test_addition,
    func: add,
    cases: [
        (1, 1) => 2,
        (2, 2) => 4,
        (10, -5) => 5,
    ]
}"#;

pub const FIXTURE_SNIPPET: &str = r#"use montrs_test::integration::{Fixture, run_fixture_test};

struct DbFixture {
    conn_string: String,
}

#[async_trait::async_trait]
impl Fixture for DbFixture {
    async fn setup() -> anyhow::Result<Self> {
        Ok(Self { conn_string: "sqlite::memory:".to_string() })
    }

    async fn teardown(&mut self) -> anyhow::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn test_database_interaction() {
    run_fixture_test::<DbFixture, _>(|fixture| async move {
        assert_eq!(fixture.conn_string, "sqlite::memory:");
        Ok(())
    }).await.unwrap();
}"#;

pub const E2E_SNIPPET: &str = r#"use montrs_test::e2e::MontrsDriver;

#[tokio::test]
async fn test_home_page_loads() -> anyhow::Result<()> {
    let driver = MontrsDriver::new().await?;
    driver.goto("/").await?;

    let title = driver.page.title().await?;
    assert!(title.contains("Welcome to MontRS"));

    driver.page.click("text=Get Started").await?;
    assert!(driver.url().contains("/docs"));

    driver.close().await?;
    Ok(())
}"#;

pub const RUNTIME_SNIPPET: &str = r#"use montrs_runtime::{MontrsRuntime, RuntimeOptions};

let mut rt = MontrsRuntime::new(RuntimeOptions::default())?;
rt.init()?;
println!("ops: {}, extensions: {}", rt.op_count(), rt.extension_count());"#;

pub const RUNTIME_EXT_SNIPPET: &str = r#"use montrs_runtime::{MontrsRuntime, OpDecl, RuntimeExtension, RuntimeOptions};

let extension = RuntimeExtension::builder("my.ext")
    .ops(vec![OpDecl::new_sync("my.op", |state| {
        // Access shared extension state via OpState.
        Ok(())
    })])
    .init_state(|state| {
        state.put(MyConfig::default());
    })
    .build();

let mut options = RuntimeOptions::default();
options.extensions.push(extension);

let mut rt = MontrsRuntime::new(options)?;
rt.init()?;"#;

pub const PIPE_SNIPPET: &str = r#"bore = cyl(0.5, 1.0, 32)
bolt = cyl(0.25, 1.0, 24) | translate(1.4, 0.5, 0)
flange = box(4.0, 2.0, 0.4) | cut(bore) | cut(bolt)"#;

pub const AUTH_SNIPPET: &str = r#"let auth = MontrsAuth::builder()
    .config(AuthConfig::new("your-secret").base_url("http://localhost:3000"))
    .database(Box::new(MemoryDatabaseAdapter::new()))
    .plugin(Box::new(plugins::TwoFactorPlugin::new()))
    .build()
    .await?;

let router = auth.axum_router();"#;

pub const AGENT_LOOP_CMDS: &str = r#"montrs agent list-errors   # check tracked errors
montrs agent doctor        # project health check
montrs agent check         # validate invariants
montrs agent snapshot      # regenerate .agent/agent.json
montrs mcp serve           # expose MCP tools"#;

pub const CI_COMMANDS: &str = r#"cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
montrs test
montrs build --release"#;

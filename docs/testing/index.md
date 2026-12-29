# Testing in MontRS

MontRS provides a robust and comprehensive testing ecosystem designed to ensure your application is reliable, performant, and bug-free. The testing strategy is built on three pillars:

1.  **Unit Testing**: Fast, isolated tests for individual functions and components.
2.  **Integration Testing**: Tests that verify the interaction between multiple components (e.g., database, router, services).
3.  **End-to-End (E2E) Testing**: Full-stack tests that simulate real user interactions in a browser environment.

This guide covers how to leverage the `montrs-test` package and the `montrs` CLI to implement these testing strategies.

---

## The Deterministic Test Fabric

MontRS's flagship capability is a **hermetic test fabric**: every layer of the
stack is testable **in-process**, with no server, no browser, no database server,
no child process, and no wall clock. Results are deterministic and reproducible.

Enable the backends you need:

```bash
cargo add montrs-test --features http,db,sim-dom,layout,motion
```

| Feature | Adds | What it tests |
|---------|------|---------------|
| (kernel) | `TestHarness`, `TestClock`, `TestRng` | deterministic time and randomness |
| `http` | `TestClient`, `TestResponse` | APIs, loaders, actions |
| `db` | `sqlite_memory`, `RecordingDb`, `MockDb` | query behaviour and call expectations |
| `sim-dom` | `ComponentTest` | component structure, text, classes, ARIA |
| `layout` | `SimLayout`, `Viewport`, `ResponsiveCheck`, `DeviceProfile` | layout, responsiveness, and **horizontal overflow to the pixel** |
| `motion` | `MotionTest` | springs, tweens, keyframes over a timeline |
| `macros` | `#[montrs::test]`, `suite!` | the app as its own mock, zero boilerplate |
| `fuzz` | `proptest` strategies | property-based edge cases |
| `mock` | `MockData` | seeded deterministic mock data |
| `scene` | `Scene`, `Camera` | hermetic 3D geometry and projection |
| `traffic` | `Traffic` | in-process synthetic load and latency stats |
| `vision` | `AgentVision`, `Observation` | accessibility tree, boxes, layout fingerprint |
| `e2e` | `MontrsDriver` | real browser journeys (not hermetic) |

### The harness

```rust
use montrs_test::prelude::*;

let harness = TestHarness::new(build_spec()).seed(42).with_env("MODE", "test");
harness.advance_ms(500); // virtual time advances only when you say so
```

### Backend and API tests (no server)

`SsrApp::render_request` renders a request straight through the app's axum
router, and `Router::route(path)` exposes a loader/action for direct execution.

```rust
let client = TestClient::new(&spec, || view! { <App /> })?;
client.get("/health").assert_status(200);

let user = harness.load("/users/:id").await?;         // runs the loader
harness.act("/users", json!({ "name": "Ada" })).await?; // runs the action
```

### Database tests (no server)

```rust
let db = sqlite_memory()?;                        // real SQL, in memory
let rec = RecordingDb::new(sqlite_memory()?);     // records AND delegates
assert!(rec.ran("INSERT INTO users"));
```

### UI, layout, and overflow (no browser)

```rust
let view = ComponentTest::render(|| view! { <Card title="Hi" /> });
view.assert_role("button", "Save");
view.assert_text("Hi");

for width in [320.0, 768.0, 1280.0] {
    SimLayout::compute(view.html(), Viewport::width(width))
        .assert_no_horizontal_overflow();
}
```

### Animation timelines (deterministic)

```rust
let mut motion = MotionTest::new(Spring::new(100.0, 10.0, 1.0).with_range(0.0, 1.0));
motion.step_ms(16);
motion.assert_settles_within_ms(600, 0.01);
```

### Limitations to be aware of

- `ComponentTest` renders to HTML; live event dispatch needs a DOM (browser/CDP
  backend or `wasm-bindgen-test`).
- `SimLayout` models a documented subset of inline styles and Tailwind utilities
  and ignores text metrics; the CDP backend will be pixel-accurate.
- `MockDb` cannot fabricate typed rows because `DbBackend::query` is generic over
  `T: FromRow`; use `sqlite_memory` for row assertions.

---

## 1. Unit Testing

Unit tests in MontRS follow standard Rust testing practices but are enhanced with the `montrs-test` library for better determinism and mocking.

### Running Unit Tests

You can run unit tests using the standard Cargo command or the MontRS CLI:

```bash
# Standard Rust way
cargo test

# MontRS CLI (offers enhanced reporting)
montrs test
```

The `montrs test` command supports generating JSON and JUnit reports for CI/CD integration:

```bash
montrs test --report junit --output test-results.xml
```

### Writing Unit Tests

MontRS provides a suite of production-grade utilities to improve Developer Experience (DevX), including fluent assertions, spies, and table-driven tests.

#### Fluent Assertions

Instead of standard `assert_eq!`, you can use `expect` for more readable tests.

```rust
use montrs_test::unit::expect;

#[test]
fn test_fluent_assertions() {
    expect(1 + 1).to_equal(2);
    expect(vec![1, 2, 3]).to_contain(&2);
    expect(true).to_be_true();
    
    // Negation
    expect(1).not().to_equal(2);
}
```

#### Spies and Mocks

Track function calls and verify interactions using `Spy` and `Mock`.

```rust
use montrs_test::unit::Spy;

#[test]
fn test_spy() {
    let spy = Spy::new();
    
    // Simulate a call
    spy.record();
    
    expect(spy.called()).to_be_true();
    expect(spy.call_count()).to_equal(1);
}
```

#### Table-Driven Tests

Easily define parameterized tests using the `table_test!` macro.

```rust
use montrs_test::table_test;

fn add(a: i32, b: i32) -> i32 { a + b }

table_test! {
    name: test_addition,
    func: add,
    cases: [
        (1, 1) => 2,
        (2, 2) => 4,
        (10, -5) => 5,
    ]
}
```

### Environment Mocking

Use `montrs_test::integration::TestEnv` to mock environment variables and configurations without affecting your global environment.

```rust
#[cfg(test)]
mod tests {
    use montrs_test::integration::TestEnv;
    use montrs_core::EnvConfig;

    #[test]
    fn test_config_loading() {
        let env = TestEnv::new();
        env.set("API_KEY", "test-secret-123");

        assert_eq!(env.get_var("API_KEY").unwrap(), "test-secret-123");
    }
}
```

---

## 2. Integration Testing

Integration tests verify that different parts of your application work together
correctly. `TestHarness` boots a lightweight, in-process version of your app
context, and `Fixture` gives you setup/teardown for real resources.

### The app is its own mock

Implement `TestApp` for your app type so it can be tested without writing any
mocks, then use `#[montrs::test]` (from `montrs-test` with the `macros`
feature):

```rust
use montrs_test::prelude::*;

struct MyApp;

impl TestApp for MyApp {
    type Config = MyConfig;
    fn spec() -> AppSpec<Self::Config> { crate::build_spec() }
}

#[montrs_test::test]
async fn api_and_loader() {
    // `harness` and `spec` are injected; no setup boilerplate.
    let user = harness.load("/users/:id").await.unwrap();
    assert_eq!(user["name"], "Ada");
}

// Generate smoke tests for the whole app (spec builds, routes resolve):
montrs_test::suite!(crate::build_spec);
```

Run `montrs test --init` to scaffold `tests/app.rs` with this shape.

### Fixtures

The `Fixture` trait defines reusable setup and teardown. Teardown always runs,
even when the test fails.

```rust
use montrs_test::prelude::*;

struct DbFixture;

#[async_trait::async_trait]
impl Fixture for DbFixture {
    type Context = montrs_orm::SqliteBackend;

    async fn setup(&self) -> anyhow::Result<Self::Context> {
        Ok(montrs_test::db::sqlite_memory()?)
    }
}

#[montrs_test::test]
async fn database_interaction() {
    harness
        .with_fixture(DbFixture, |_harness, db| async move {
            db.execute("CREATE TABLE t (id INTEGER)", &[]).await?;
            Ok(())
        })
        .await
        .unwrap();
}
```

---

## 3. End-to-End (E2E) Testing

MontRS provides a high-level E2E testing framework powered by Playwright (via the `playwright-rs` crate) and integrated into the `montrs` CLI.

### Architecture

The E2E plate is built around the `MontrsDriver`, a wrapper around the Playwright browser automation library. It handles:
- **Browser Lifecycle**: Automatically launching and closing browser instances (Chromium, Firefox, WebKit).
- **Configuration**: Auto-detecting settings from `montrs.toml` or environment variables (`MONTRS_SITE_URL`, `LEPTOS_SITE_ADDR`).
- **Orchestration**: When run via `montrs e2e`, it manages the full lifecycle of your application server (startup, readiness check, test execution, shutdown).

### Setup

To enable E2E testing in your project, add `montrs-test` with the `e2e` feature to your `Cargo.toml` (usually in a dedicated `e2e` crate or the `[dev-dependencies]` section):

```toml
[dependencies]
montrs-test = { version = "0.1.0", features = ["e2e"] }
tokio = { version = "1", features = ["full"] }
anyhow = "1.0"
```

### Configuration

You can configure E2E settings in your `montrs.toml` file under the `[e2e]` section:

```toml
[e2e]
# browser = "chromium"
# headless = true
# timeout = 30000 # Not yet supported in montrs.toml, use env var or default
base_url = "http://localhost:3000"
```

Alternatively, you can override these at runtime using environment variables:
- `MONTRS_E2E_HEADLESS`: "true" or "false"
- `MONTRS_E2E_BROWSER`: "chromium", "firefox", or "webkit"
- `MONTRS_SITE_URL`: The base URL of the running application.

### Writing E2E Tests

E2E tests use the `MontrsDriver` to interact with your application.

```rust
use montrs_test::e2e::MontrsDriver;

#[tokio::test]
async fn test_home_page_loads() -> anyhow::Result<()> {
    // 1. Initialize the driver (launches browser, connects to context)
    let driver = MontrsDriver::new().await?;

    // 2. Navigate to a route (automatically resolves against base_url)
    driver.goto("/").await?;

    // 3. Perform assertions
    let title = driver.page.title().await?;
    assert!(title.contains("Welcome to MontRS"));

    // 4. Interact with elements
    driver.page.click("text=Get Started").await?;
    assert!(driver.url().contains("/docs"));

    // 5. Cleanup
    driver.close().await?;
    
    Ok(())
}
```

### Advanced: Extending MontrsDriver with Plugins

You can extend the functionality of `MontrsDriver` by implementing the `MontrsPlugin` trait. This is useful for shared logic like authentication, custom logging, or complex setup routines.

```rust
use montrs_test::e2e::{MontrsDriver, MontrsPlugin};

struct AuthPlugin {
    username: String,
}

#[async_trait::async_trait]
impl MontrsPlugin for AuthPlugin {
    async fn on_init(&self, driver: &MontrsDriver) -> anyhow::Result<()> {
        // Automatically log in when the driver starts
        driver.goto("/login").await?;
        driver.page.fill("input[name=username]", &self.username).await?;
        driver.page.click("button[type=submit]").await?;
        Ok(())
    }
}

#[tokio::test]
async fn test_dashboard() -> anyhow::Result<()> {
    let driver = MontrsDriver::new().await?;
    
    // Apply the plugin
    driver.use_plugin(AuthPlugin { username: "admin".into() }).await?;
    
    // Now we are logged in
    driver.goto("/dashboard").await?;
    assert!(driver.url().contains("/dashboard"));
    
    driver.close().await?;
    Ok(())
}
```

### Running E2E Tests

```bash
# Run all E2E tests
montrs e2e

# Run in a specific browser
montrs e2e --browser firefox

# Run in headed mode (shows the browser)
montrs e2e --headless false
```

The `montrs e2e` command automatically:
1. Builds your application.
2. Starts the development server.
3. Runs the Playwright test suite against the live server.
4. Shuts down the server upon completion.

You can also run them as standard Rust tests if you manage the server yourself:

```bash
# Start your server first
cargo run & 
# Run tests
MONTRS_SITE_URL=http://localhost:3000 cargo test --package e2e
```

---

## CI/CD Integration

MontRS testing tools are designed for CI environments.

### GitHub Actions Example

```yaml
name: CI
on: [push, pull_request]

jobs:
  test:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v3
      
      - name: Install Rust
        uses: dtolnay/rust-toolchain@stable
        
      - name: Install Playwright Dependencies
        run: npx playwright install-deps
        
      - name: Run Unit Tests
        run: montrs test --report junit --output unit-results.xml

      - name: Run E2E Tests
        run: montrs e2e --headless
```

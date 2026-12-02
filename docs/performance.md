# Fast, Correct Laravel for Rust Applications

A field guide to the mistakes that make a Laravel for Rust application slow or wrong, how to see each one in the debug bar, and how to fix it. Every API named here comes from the documentation of `laravel-rust` 0.1.

- [Measure first](#measure-first)
- [Never block the thread](#never-block-the-thread)
- [Run independent work concurrently](#run-independent-work-concurrently)
- [Kill N+1 queries](#kill-n1-queries)
- [Load less from the database](#load-less-from-the-database)
- [Keep Inertia payloads small](#keep-inertia-payloads-small)
- [Cache what is expensive](#cache-what-is-expensive)
- [Move work off the request](#move-work-off-the-request)
- [Watch your allocations](#watch-your-allocations)
- [Mistakes that cause bugs, not slowness](#mistakes-that-cause-bugs-not-slowness)
- [Checklist](#checklist)

## Measure first

Rust is fast enough that guessing is usually wrong. Open the page, open the bar, and read three numbers next to the tabs:

| Number | What it tells you |
| --- | --- |
| Duration | How long the visitor waited. |
| CPU | How long your code held a thread. |
| DB | How long the database worked. |

If the duration is high and CPU is low, the request is waiting: look at its queries and outgoing requests. If CPU is high, the request is computing: look at your own code. The rest of this guide follows from that split.

Two rules keep the measurements honest:

- **A debug build runs several times slower than a release build.** The bar marks it. Use debug builds to compare one request with another, and `cargo build --release` to learn real numbers.
- **Compare, don't remember.** In the History tab, pin an entry as the baseline with **Compare**, make your change, load the page again, and open the Compare tab.

## Never block the thread

This is the mistake that has no equivalent in PHP. Your application runs many requests on a few threads, and a request only shares its thread when it reaches an `.await`. Code that computes for 80 ms without awaiting stalls every other request on that thread for 80 ms, and no query log will show it.

**In the bar:** a **Blocking** insight, and a timeline bar that is bright from end to end.

```rust
// Holds the thread while it builds the export.
pub async fn show() -> laravel::Result<String> {
    Ok(build_csv(&Order::query().get().await?))
}
```

```rust
use laravel::task;

// Runs the export on the blocking thread pool.
pub async fn show() -> laravel::Result<String> {
    let orders = Order::query().get().await?;

    Ok(task::spawn_blocking(move || build_csv(&orders)).await?)
}
```

Move to `task::spawn_blocking` anything that is CPU-bound or synchronous: image resizing, large exports, compression, password hashing you do by hand, `std::fs` on big files, `std::thread::sleep`. Database queries and the HTTP client are already async and don't need it.

When the insight only says that the handler blocked, give the bar something to name. Wrap the suspect in a span, and the next insight carries its name and line:

```rust
#[tracing::instrument(skip_all)]
fn build_csv(orders: &[Order]) -> String {
    // ...
}
```

## Run independent work concurrently

Two queries that don't depend on each other should not wait for each other.

**In the bar:** timeline bars that follow one another like stairs, each starting where the last one ended.

```rust
let users = db::table("users").count().await?;
let orders = db::table("orders").count().await?;
```

```rust
use laravel::task;

let (users, orders) = task::try_join!(
    db::table("users").count(),
    db::table("orders").count(),
)?;
```

After the change, the bars overlap and the duration drops to that of the slower one. For a list of items, such as one outgoing request per record, use `task::map` with a limit, so you don't open a hundred connections at once:

```rust
let profiles = task::map(orgs, 5, async |org| fetch_profile(org).await).await?;
```

## Kill N+1 queries

Loading a relationship inside a loop runs one query per row.

**In the bar:** an **N+1 query** insight with the line that builds the query, and the same statement repeated in the Queries tab with "ran 25 times from this place".

```rust
let posts = Post::query().get().await?;

for post in &posts {
    let author = User::find_or_fail(post.user_id).await?; // One query per post.
}
```

```rust
let posts = Post::query().with(Post::user).get().await?; // Two queries in total.
```

When you only need how many, don't load the rows:

```rust
let posts = Post::query().with_count(Post::comments).get().await?;

posts[0].comments.count();
```

## Load less from the database

- **Paginate lists, and always order them.** `paginate` without an `order_by` puts rows on different pages from one request to the next.

  ```rust
  let subscribers = db::table("subscribers").order_by("email").paginate::<Subscriber>(15).await?;
  ```

- **Select the columns you use** with `select(["id", "name"])` when a table has wide columns you don't show.
- **Walk large tables in pages**, not in one `get`. `chunk_by_id` keeps memory flat and stays correct when the loop changes the rows it reads:

  ```rust
  let mut pages = db::table("users").chunk_by_id::<User>(100, "id");

  while let Some(users) = pages.try_next().await? {
      // ...
  }
  ```

- **Fix slow queries at the database.** A **Slow query** insight names the statement and the line. Check its filters against your indexes.
- **Know what your session costs.** With the database session driver, every `web` request reads and writes the session, and you can see both queries at the start and end of the timeline. They are fast, but they are there on every request.

## Keep Inertia payloads small

Every prop is serialized, sent, and parsed, on every visit.

**In the bar:** the Inertia tab lists each prop's size, largest first.

- **Send what the page shows.** A list page rarely needs every column of every model. Map to a smaller struct when a prop is large.
- **Defer what is slow.** `inertia::defer` leaves a prop out of the first response and fetches it right after the page mounts, so the page appears before the expensive query finishes:

  ```rust
  inertia::render("Users/Show", props! {
      user,
      posts => inertia::defer(async move || {
          Post::query().filter(Post::user_id.eq(user_id)).get().await
      }),
  })
  ```

- **Keep shared data lean.** What `HandleInertiaRequests::share` returns travels with every response.
- **Use `inertia::optional`** for props that only a partial reload needs, and `inertia::once` for props that rarely change.

## Cache what is expensive

**In the bar:** the Cache tab shows every read with hit or miss.

```rust
let titles: Vec<String> = cache::remember("posts:titles", 1.hour(), async || {
    // The expensive query...
})
.await?;
```

- With `cache::remember`, the first request after expiry pays for the recomputation. `cache::flexible` serves the stale value at once and refreshes it in the background, which removes that spike.
- A request that reads the same key several times should read through `cache::memo()`, which keeps results in memory for the rest of the request. Repeated reads of one key in the Cache tab are the sign.
- A cache hit that takes as long as the query it replaces is not worth the complexity. Compare the two bars in the timeline.

## Move work off the request

The visitor should not wait for work whose result they don't see.

| Work | Use | Why |
| --- | --- | --- |
| Must succeed, may be retried: charging a card, sending a receipt | A queued job | Jobs are retried and survive a restart. |
| Nice to have, right now: notifying a webhook, warming a cache | `task::background` | Starts at once, but is lost if the process dies. |

**In the bar:** background work appears in the request's timeline after the response, and a job that a worker runs gets an entry of its own in the History tab under **job**.

Inside a transaction, register follow-up work with `db::after_commit`, so a job never runs for data that was rolled back.

## Watch your allocations

Install [`debugbar::Allocator`](../README.md#counting-allocations), and the bar shows each request's allocation count and bytes.

There is no good absolute number. Use it as a comparison: a change that doubles the allocations of a hot endpoint deserves a second look. The usual causes are cloning collections that could be borrowed, building strings piece by piece in a loop, and collecting into a `Vec` only to iterate it once.

## Mistakes that cause bugs, not slowness

- **A bare `tokio::spawn`.** It loses the application context and the request's span, so its errors are not reported and the bar can't attribute its work. Use `task::spawn` when you await the result, and `task::background` when you don't.
- **Secrets in paths, cache keys, and log messages.** Laravel keeps bound query values and Redis arguments out of traces, but it exports a request's path, each cache key, and your own log messages as written. The bar shows them too.
- **Reading the request in background work.** The task may outlive the response. Capture owned values, such as IDs, with `async move`.
- **Blocking inside `task::try_join!`.** The joined operations share one thread, so one that blocks stalls the others.
- **Trusting debug-build timings.** A page that takes 40 ms in a debug build may take 4 ms in release. Decide on release numbers.
- **Leaving the bar on in production.** It exposes queries, headers, and the session. It is off whenever `APP_DEBUG` is.

## Checklist

Before a page ships:

- [ ] No **Blocking** insight.
- [ ] No **N+1 query** insight, and no query repeated without a reason.
- [ ] Independent queries and outgoing requests overlap in the timeline.
- [ ] Lists are paginated and ordered.
- [ ] The largest Inertia prop is one the page needs in full.
- [ ] Work the visitor doesn't wait for runs in a job or in the background.
- [ ] Checked once in a release build.
